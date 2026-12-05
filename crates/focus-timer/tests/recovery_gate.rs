//! 작업 카드 8 기준 5 테스트: 처리 안 된 복구 세션이 있으면 새 시작을 거부한다.
//! 설계자 권장안이며 Master 확인 중이다. 결정이 바뀌면 이 파일만 바꾼다.

mod common;

use common::db::*;
use common::t;
use focus_timer::persist::heartbeat;
use focus_timer::recovery::{
    confirm_recovered, discard_recovered, recover_on_startup, start_gate, StartGate,
};
use focus_timer::state_machine::TimerEvent;
use pkm_core::store::Store;

fn two_pending() -> (Db, Store, Vec<i64>) {
    let mut d = db();
    steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Shutdown { at: t(600) }, 600),
        ],
    );
    steps(&mut d, vec![(TimerEvent::Start(stored_task("B")), 1000)]);
    heartbeat(&mut d.store, t(2000)).unwrap();
    let mut store = Store::open(&d.path).unwrap();
    let report = recover_on_startup(&mut store).unwrap();
    let ids = report.pending.iter().map(|s| s.session_id).collect();
    (d, store, ids)
}

#[test]
fn start_is_blocked_with_pending_count() {
    let (_d, store, ids) = two_pending();
    assert_eq!(ids.len(), 2);
    assert_eq!(
        start_gate(&store).unwrap(),
        StartGate::Blocked { pending: 2 }
    );
}

#[test]
fn start_stays_blocked_until_every_pending_session_is_handled() {
    let (_d, mut store, ids) = two_pending();
    confirm_recovered(&mut store, ids[0], 10, false, t(5000)).unwrap();
    assert_eq!(
        start_gate(&store).unwrap(),
        StartGate::Blocked { pending: 1 }
    );
    discard_recovered(&mut store, ids[1]).unwrap();
    assert_eq!(start_gate(&store).unwrap(), StartGate::Allowed);
}

#[test]
fn start_allowed_on_clean_db() {
    let d = db();
    assert_eq!(start_gate(&d.store).unwrap(), StartGate::Allowed);
}

#[test]
fn start_allowed_when_only_short_sessions_were_discarded() {
    let mut d = db();
    steps(&mut d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    heartbeat(&mut d.store, t(30)).unwrap();
    let mut store = Store::open(&d.path).unwrap();
    let report = recover_on_startup(&mut store).unwrap();
    assert_eq!(report.discarded.len(), 1);
    assert_eq!(start_gate(&store).unwrap(), StartGate::Allowed);
}
