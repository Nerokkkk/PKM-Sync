//! 작업 카드 8 회귀 테스트 (PR #10 리뷰 지적): 복구 때 계산한 실제 시간을 sessions.computed_seconds에 기록한다.
//! TRD 7장 "원래 계산값도 함께 저장". 사용자가 분을 고쳐 확정해도 계산값은 남는다.

mod common;

use common::db::*;
use common::t;
use focus_timer::persist::heartbeat;
use focus_timer::recovery::{confirm_recovered, recover_on_startup};
use focus_timer::state_machine::TimerEvent;
use pkm_core::store::Store;

fn reopen(d: &Db) -> Store {
    Store::open(&d.path).unwrap()
}

// (1) running 세션을 하트비트로 복구하면 일시정지를 뺀 실제 초가 기록된다.
#[test]
fn recovered_running_session_stores_computed_seconds() {
    let mut d = db();
    // 0초 시작, 100~160초 일시정지, 하트비트 1200초 → 1140초
    steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
        ],
    );
    heartbeat(&mut d.store, t(1200)).unwrap();
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    assert_eq!(only_session(&store).computed_seconds, 1140);
}

// (2) paused 세션 복구도 같다 (마감 = 열린 일시정지 시작).
#[test]
fn recovered_paused_session_stores_computed_seconds() {
    let mut d = db();
    // 0초 시작, 100~160초 일시정지, 700초 다시 일시정지, 하트비트 900초 → 700 − 60 = 640초
    steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
            (TimerEvent::Pause, 700),
        ],
    );
    heartbeat(&mut d.store, t(900)).unwrap();
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    assert_eq!(only_session(&store).computed_seconds, 640);
}

// (3) 윈도우 종료로 이미 auto_closed인 세션(computed_seconds 0)도 시작 점검 뒤 실제 초가 기록된다.
#[test]
fn shutdown_auto_closed_session_gets_computed_seconds_on_startup() {
    let mut d = db();
    steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 200),
            (TimerEvent::Resume, 260),
            (TimerEvent::Shutdown { at: t(1000) }, 1000),
        ],
    );
    let before = only_session(&d.store);
    assert_eq!(before.status, "auto_closed");
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    assert_eq!(only_session(&store).computed_seconds, 940);
}

// (4) 복구 확정 뒤에도 계산값이 남고, 분을 고쳐 확정해도 바뀌지 않는다.
#[test]
fn confirm_recovered_keeps_computed_seconds_even_with_edited_minutes() {
    let mut d = db();
    steps(&mut d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    heartbeat(&mut d.store, t(1500)).unwrap();
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    assert_eq!(report.pending[0].minutes, 25);
    // 사용자가 25분을 40분으로 고쳐 확정
    confirm_recovered(&mut store, report.pending[0].session_id, 40, false, t(9000)).unwrap();
    let row = only_session(&store);
    assert_eq!(row.status, "confirmed");
    assert_eq!(row.confirmed_minutes, 40);
    assert_eq!(row.computed_seconds, 1500, "계산값이 사라지거나 바뀜");
}

// (5) 시작 점검을 두 번 돌려도 계산값이 같다.
#[test]
fn computed_seconds_stable_across_repeated_startup_checks() {
    let mut d = db();
    steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Shutdown { at: t(600) }, 600),
        ],
    );
    steps(&mut d, vec![(TimerEvent::Start(stored_task("B")), 1000)]);
    heartbeat(&mut d.store, t(2200)).unwrap();
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let first: Vec<i64> = sessions(&store)
        .iter()
        .map(|s| s.computed_seconds)
        .collect();
    assert_eq!(first, vec![600, 1200]);
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let second: Vec<i64> = sessions(&store)
        .iter()
        .map(|s| s.computed_seconds)
        .collect();
    assert_eq!(first, second);
}
