//! 작업 카드 8 테스트: 비정상 종료 복구 (기준 1·2·3·4·6·7). 기준 5는 recovery_gate.rs에 따로 둔다.
//! 임시 DB에 카드 7 persist로 상황(강제 종료 직전 상태)을 만든 뒤 시작 점검을 돌린다.

mod common;

use common::db::*;
use common::t;
use focus_timer::persist::heartbeat;
use focus_timer::recovery::{
    confirm_recovered, discard_recovered, pending_recovered, recover_on_startup, RecoveredSession,
};
use focus_timer::state_machine::TimerEvent;
use pkm_core::store::Store;

/// `start`초에 시작, 마지막 하트비트 `hb`초에서 프로세스가 죽은 running 세션.
fn crash_running(d: &mut Db, id: &str, start: i64, hb: i64) {
    steps(d, vec![(TimerEvent::Start(stored_task(id)), start)]);
    heartbeat(&mut d.store, t(hb)).unwrap();
}

/// `start`초 시작, `pause_at`초 일시정지, 하트비트 `hb`초에서 죽은 paused 세션.
fn crash_paused(d: &mut Db, id: &str, start: i64, pause_at: i64, hb: i64) {
    steps(
        d,
        vec![
            (TimerEvent::Start(stored_task(id)), start),
            (TimerEvent::Pause, pause_at),
        ],
    );
    heartbeat(&mut d.store, t(hb)).unwrap();
}

/// 윈도우 종료로 이미 auto_closed가 된 세션.
fn shutdown_session(d: &mut Db, id: &str, start: i64, at: i64) {
    steps(
        d,
        vec![
            (TimerEvent::Start(stored_task(id)), start),
            (TimerEvent::Shutdown { at: t(at) }, at),
        ],
    );
}

/// 확인 팝업에서 답하기 전에 죽은 confirming 세션.
fn confirming_session(d: &mut Db, id: &str, start: i64, stop: i64) {
    steps(
        d,
        vec![
            (TimerEvent::Start(stored_task(id)), start),
            (TimerEvent::Stop, stop),
        ],
    );
}

fn reopen(d: &Db) -> Store {
    Store::open(&d.path).unwrap()
}

// ---- 기준 1: running → 마지막 하트비트, paused → 일시정지 시작, auto_closed ----

#[test]
fn recovery_uses_heartbeat() {
    let mut d = db();
    crash_running(&mut d, "A", 0, 1200);
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    let row = only_session(&store);
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1200)));
    assert_eq!(active(&store), None);
    assert_eq!(report.pending.len(), 1);
    assert_eq!(report.pending[0].ended_at, t(1200));
    assert_eq!(report.pending[0].active_seconds, 1200);
}

#[test]
fn recovery_when_paused() {
    let mut d = db();
    // 0초 시작, 100~160초 일시정지, 700초 다시 일시정지, 하트비트 900초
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
    let report = recover_on_startup(&mut store).unwrap();
    let row = only_session(&store);
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(700)));
    let p = pauses(&store);
    assert!(p.iter().all(|r| r.ended_at.is_some()), "{p:?}");
    assert_eq!(p[1].ended_at, Some(t(700)));
    assert_eq!(active(&store), None);
    assert_eq!(report.pending[0].active_seconds, 700 - 60);
}

#[test]
fn heartbeat_before_start_closes_at_start() {
    let mut d = db();
    crash_running(&mut d, "A", 1000, 1000);
    // 하트비트가 시작보다 앞선 비정상 값
    d.store
        .conn()
        .execute(
            "UPDATE active_session SET last_heartbeat = ?1",
            [t(500).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
        )
        .unwrap();
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let row = only_session(&store);
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1000)));
    // 0초짜리라 버려진다 (기준 2)
    assert_eq!(row.status, "discarded");
}

#[test]
fn running_session_without_heartbeat_row_closes_at_start() {
    let mut d = db();
    crash_running(&mut d, "A", 1000, 1300);
    d.store
        .conn()
        .execute("DELETE FROM active_session", [])
        .unwrap();
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let row = only_session(&store);
    assert_ne!(row.status, "running", "진행 중으로 남음");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1000)));
}

// ---- 기준 2: 60초 미만은 discarded, 대기열 없음, 결과에 담김 ----

#[test]
fn short_sessions_are_discarded_and_reported() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 30); // 30초 auto_closed
    confirming_session(&mut d, "B", 100, 1600); // 1500초 confirming → 남음
    crash_running(&mut d, "C", 2000, 2059); // 59초 → 버림
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    let all = sessions(&store);
    assert_eq!(all[0].status, "discarded");
    assert_eq!(all[1].status, "confirming");
    assert_eq!(all[2].status, "discarded");
    assert!(outbox(&store).is_empty());
    let ids: Vec<i64> = report.discarded.iter().map(|s| s.session_id).collect();
    assert_eq!(ids, vec![all[0].id, all[2].id]);
    assert_eq!(report.discarded[1].active_seconds, 59);
    assert_eq!(report.discarded[1].task_title, "할 일 C");
    assert_eq!(report.pending.len(), 1);
}

#[test]
fn exactly_60_seconds_is_kept() {
    let mut d = db();
    crash_running(&mut d, "A", 0, 60);
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    assert!(report.discarded.is_empty());
    assert_eq!(report.pending[0].minutes, 1);
    assert_eq!(only_session(&store).status, "auto_closed");
}

#[test]
fn short_confirming_session_is_discarded() {
    // 확인 대기인데 시간이 60초 미만인 비정상 행도 버린다.
    let mut d = db();
    confirming_session(&mut d, "A", 0, 1500);
    d.store
        .conn()
        .execute(
            "UPDATE sessions SET ended_at = ?1, computed_seconds = 30",
            [t(30).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
        )
        .unwrap();
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    assert_eq!(only_session(&store).status, "discarded");
    assert_eq!(report.discarded.len(), 1);
    assert!(report.pending.is_empty());
}

// ---- 기준 3: 남은 세션 전부, id 오름차순, 항목 내용 ----

#[test]
fn pending_lists_all_unprocessed_sessions_oldest_first() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 600); // 600초
    confirming_session(&mut d, "B", 1000, 2500); // 1500초
    crash_paused(&mut d, "C", 3000, 3900, 4000); // 900초
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    let ids: Vec<i64> = sessions(&store).iter().map(|s| s.id).collect();
    assert_eq!(
        report.pending,
        vec![
            RecoveredSession {
                session_id: ids[0],
                task_title: "할 일 A".into(),
                active_seconds: 600,
                minutes: 10,
                is_recurring: true,
                ended_at: t(600),
            },
            RecoveredSession {
                session_id: ids[1],
                task_title: "할 일 B".into(),
                active_seconds: 1500,
                minutes: 25,
                is_recurring: true,
                ended_at: t(2500),
            },
            RecoveredSession {
                session_id: ids[2],
                task_title: "할 일 C".into(),
                active_seconds: 900,
                minutes: 15,
                is_recurring: true,
                ended_at: t(3900),
            },
        ]
    );
    assert_eq!(pending_recovered(&store).unwrap(), report.pending);
}

#[test]
fn non_recurring_task_is_reported_as_such() {
    let mut d = db();
    steps(&mut d, vec![(TimerEvent::Start(common::task("N")), 0)]);
    heartbeat(&mut d.store, t(600)).unwrap();
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    assert!(!report.pending[0].is_recurring);
}

// ---- 기준 4: 지정한 세션에만 확정·버림 ----

#[test]
fn confirm_recovered_applies_only_to_target() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 600);
    confirming_session(&mut d, "B", 1000, 2500);
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let ids: Vec<i64> = sessions(&store).iter().map(|s| s.id).collect();
    confirm_recovered(&mut store, ids[1], 24, true, t(9000)).unwrap();
    let all = sessions(&store);
    assert_eq!(all[0].status, "auto_closed", "다른 세션이 바뀜");
    assert_eq!(all[1].status, "confirmed");
    assert_eq!(all[1].confirmed_minutes, 24);
    assert_eq!(all[1].completed_task, 1);
    let ob = outbox(&store);
    let kinds: Vec<&str> = ob.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, vec!["comment", "close_task"]);
    assert!(ob.iter().all(|r| r.session_id == ids[1]));
    assert!(ob.iter().all(|r| r.created_at == t(9000)));
    assert!(
        ob[0].payload.contains("실제 작업시간: 24분"),
        "{}",
        ob[0].payload
    );
    // 남은 확인 대상은 A 하나
    let left: Vec<i64> = pending_recovered(&store)
        .unwrap()
        .iter()
        .map(|s| s.session_id)
        .collect();
    assert_eq!(left, vec![ids[0]]);
}

#[test]
fn discard_recovered_applies_only_to_target() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 600);
    confirming_session(&mut d, "B", 1000, 2500);
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let ids: Vec<i64> = sessions(&store).iter().map(|s| s.id).collect();
    discard_recovered(&mut store, ids[0]).unwrap();
    let all = sessions(&store);
    assert_eq!(all[0].status, "discarded");
    assert_eq!(all[1].status, "confirming", "다른 세션이 바뀜");
    assert!(outbox(&store).is_empty());
}

#[test]
fn confirm_or_discard_of_non_pending_session_fails_without_change() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 600);
    let mut store = reopen(&d);
    recover_on_startup(&mut store).unwrap();
    let id = only_session(&store).id;
    confirm_recovered(&mut store, id, 10, false, t(9000)).unwrap();
    // 이미 확정된 세션, 없는 세션
    assert!(confirm_recovered(&mut store, id, 99, true, t(9001)).is_err());
    assert!(discard_recovered(&mut store, id).is_err());
    assert!(discard_recovered(&mut store, id + 100).is_err());
    let row = only_session(&store);
    assert_eq!(row.status, "confirmed");
    assert_eq!(row.confirmed_minutes, 10);
    assert_eq!(outbox(&store).len(), 1);
}

// ---- 기준 6: 한 트랜잭션, 두 번 돌려도 같음 ----

#[test]
fn startup_check_is_atomic() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 30); // 버림 대상
    crash_paused(&mut d, "B", 1000, 1700, 1900); // 마감 대상
    let mut store = reopen(&d);
    // discarded로 바꾸는 UPDATE만 실패하게 만든다.
    store
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_discard BEFORE UPDATE ON sessions WHEN NEW.status = 'discarded'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    assert!(recover_on_startup(&mut store).is_err());
    let all = sessions(&store);
    assert_eq!(all[0].status, "auto_closed");
    assert_eq!(all[1].status, "paused", "마감이 남음");
    assert_eq!(all[1].ended_at, None);
    assert!(pauses(&store).iter().any(|p| p.ended_at.is_none()));
    assert_eq!(active(&store).map(|a| a.0), Some(all[1].id));
}

#[test]
fn startup_check_twice_gives_same_result() {
    let mut d = db();
    shutdown_session(&mut d, "A", 0, 600);
    crash_running(&mut d, "B", 1000, 2200);
    let mut store = reopen(&d);
    let first = recover_on_startup(&mut store).unwrap();
    let ended_first: Vec<Option<String>> =
        sessions(&store).into_iter().map(|s| s.ended_at).collect();
    // 다음 실행에서 다시 돈다 (하트비트가 남아 있어도 이미 마감된 세션은 다시 마감하지 않음)
    let mut store = reopen(&d);
    let second = recover_on_startup(&mut store).unwrap();
    let ended_second: Vec<Option<String>> =
        sessions(&store).into_iter().map(|s| s.ended_at).collect();
    assert_eq!(ended_first, ended_second);
    assert_eq!(first.pending, second.pending);
    assert!(second.discarded.is_empty());
}

// ---- 기준 7: 시계를 읽지 않음 ----

#[test]
fn results_depend_only_on_db_and_arguments() {
    // 모든 시각이 2031년이다. 현재 시각을 읽어 마감하거나 기록하면 값이 달라진다.
    let mut d = db();
    crash_running(&mut d, "A", 0, 1200);
    let mut store = reopen(&d);
    let report = recover_on_startup(&mut store).unwrap();
    assert_eq!(report.pending[0].ended_at, t(1200));
    let id = report.pending[0].session_id;
    confirm_recovered(&mut store, id, 20, false, t(7777)).unwrap();
    assert_eq!(outbox(&store)[0].created_at, t(7777));
}
