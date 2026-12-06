//! 작업 카드 12 테스트 1: 타이머 서비스 열기·이벤트 처리·시작 거부·복구 처리 (기준 1·2·3·5).
//! 임시 DB와 FakeClock을 쓴다. 비정상 종료 상황은 카드 7 persist로 만든다.

mod common;

use std::sync::Arc;

use chrono::Duration;
use common::db::*;
use common::t;
use focus_timer::persist::heartbeat;
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::{State, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::store::Store;

/// `at`초의 FakeClock으로 서비스를 연다 (새 Store = 다음 실행).
fn open_at(d: &Db, at: i64) -> (TimerService, Vec<UiRequest>, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t(at)));
    let store = Store::open(&d.path).unwrap();
    let (svc, ui) = TimerService::open(store, clock.clone()).unwrap();
    (svc, ui, clock)
}

fn advance_to(clock: &FakeClock, at: i64) {
    clock.set(t(at));
}

/// DB 전체를 문자열로 떠서 바뀌었는지 비교한다.
fn dump(store: &Store) -> Vec<String> {
    let mut out = Vec::new();
    for table in ["sessions", "pauses", "active_session", "outbox"] {
        let mut stmt = store
            .conn()
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
            .unwrap();
        let n = stmt.column_count();
        let rows = stmt
            .query_map([], |r| {
                let cols: Vec<String> = (0..n)
                    .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                    .collect();
                Ok(format!("{table}: {}", cols.join(" | ")))
            })
            .unwrap();
        out.extend(rows.map(Result::unwrap));
    }
    out
}

/// 강제 종료로 남은 세션 두 건: A(600초, 기록 대상), B(30초, 버림 대상).
fn crashed_two(d: &mut Db) {
    steps(
        d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Shutdown { at: t(600) }, 600),
        ],
    );
    steps(d, vec![(TimerEvent::Start(stored_task("B")), 1000)]);
    heartbeat(&mut d.store, t(1030)).unwrap();
}

// ---- 기준 1: 열 때 시작 점검을 한 번 돌리고 결과를 UI 요청으로, 상태는 DB에서 ----

#[test]
fn open_clean_db_is_idle_without_recovery_requests() {
    let d = db();
    let (svc, ui, _) = open_at(&d, 5000);
    assert_eq!(svc.state(), &State::Idle);
    assert!(
        !ui.iter().any(|r| matches!(
            r,
            UiRequest::ReviewRecovered(_) | UiRequest::ShortSessionsDiscarded(_)
        )),
        "{ui:?}"
    );
}

#[test]
fn open_runs_startup_recovery_and_reports_it() {
    let mut d = db();
    crashed_two(&mut d);
    let (svc, ui, _) = open_at(&d, 5000);
    let all = sessions(svc.store());
    assert_eq!(all[0].status, "auto_closed");
    assert_eq!(all[1].status, "discarded");
    let discarded = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::ShortSessionsDiscarded(v) => Some(v.clone()),
            _ => None,
        })
        .expect("짧은 세션 버림 알림");
    assert_eq!(discarded.len(), 1);
    assert_eq!(discarded[0].session_id, all[1].id);
    let review = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::ReviewRecovered(v) => Some(v.clone()),
            _ => None,
        })
        .expect("복구 세션 확인 요청");
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].session_id, all[0].id);
    assert_eq!(review[0].minutes, 10);
    assert!(!matches!(svc.state(), State::Running(_) | State::Paused(_)));
}

#[test]
fn open_twice_does_not_report_already_discarded_sessions_again() {
    let mut d = db();
    crashed_two(&mut d);
    drop(open_at(&d, 5000));
    let (_, ui, _) = open_at(&d, 6000);
    assert!(
        !ui.iter()
            .any(|r| matches!(r, UiRequest::ShortSessionsDiscarded(v) if !v.is_empty())),
        "{ui:?}"
    );
}

// ---- 기준 2: DB 반영 뒤에만 메모리 상태를 바꾸고, 실패하면 그대로 + 기록 실패 알림 ----

#[test]
fn handle_start_records_and_changes_state() {
    let d = db();
    let (mut svc, _, _) = open_at(&d, 5000);
    let ui = svc.handle(TimerEvent::Start(stored_task("A")));
    assert!(
        matches!(svc.state(), State::Running(s) if s.task.id == "A" && s.started_at == t(5000))
    );
    let row = only_session(svc.store());
    assert_eq!(row.status, "running");
    assert_eq!(time(&row.started_at), t(5000));
    assert!(!ui
        .iter()
        .any(|r| matches!(r, UiRequest::RecordFailed { .. })));
}

#[test]
fn failed_start_keeps_state_and_reports_record_failure() {
    let d = db();
    let (mut svc, _, _) = open_at(&d, 5000);
    svc.store()
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_start BEFORE INSERT ON sessions
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let ui = svc.handle(TimerEvent::Start(stored_task("A")));
    assert_eq!(svc.state(), &State::Idle, "DB 실패인데 상태가 바뀜");
    assert!(sessions(svc.store()).is_empty());
    assert!(
        ui.iter()
            .any(|r| matches!(r, UiRequest::RecordFailed { .. })),
        "{ui:?}"
    );
    assert!(
        !ui.iter()
            .any(|r| matches!(r, UiRequest::UpdateStatus(TimerStatus::Running { .. }))),
        "실패했는데 진행 중으로 표시: {ui:?}"
    );
}

#[test]
fn failed_confirm_keeps_confirming_state() {
    let d = db();
    let (mut svc, _, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    advance_to(&clock, 1500);
    svc.handle(TimerEvent::Stop);
    assert!(matches!(svc.state(), State::Confirming(_)));
    svc.store()
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_outbox BEFORE INSERT ON outbox
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let before = svc.state().clone();
    let ui = svc.handle(TimerEvent::Confirm {
        minutes: 25,
        complete: false,
    });
    assert_eq!(svc.state(), &before);
    assert_eq!(only_session(svc.store()).status, "confirming");
    assert!(ui
        .iter()
        .any(|r| matches!(r, UiRequest::RecordFailed { .. })));
}

// ---- 기준 3: 확인 안 한 복구 세션이 있으면 Start·StopAndStart 거부 ----

#[test]
fn start_is_refused_while_recovered_sessions_remain() {
    let mut d = db();
    crashed_two(&mut d);
    let (mut svc, _, _) = open_at(&d, 5000);
    let state_before = svc.state().clone();
    let db_before = dump(svc.store());
    for e in [
        TimerEvent::Start(stored_task("C")),
        TimerEvent::StopAndStart(stored_task("C")),
    ] {
        let ui = svc.handle(e.clone());
        assert_eq!(ui, vec![UiRequest::RecoveryFirst { pending: 1 }], "{e:?}");
        assert_eq!(svc.state(), &state_before, "{e:?}");
        assert_eq!(dump(svc.store()), db_before, "{e:?}");
    }
}

// ---- 기준 5: 복구 확정·버림을 서비스로, 모두 처리되면 시작 허용 ----

#[test]
fn resolving_all_recovered_sessions_allows_start_again() {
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
    let (mut svc, _, clock) = open_at(&d, 5000);
    let ids: Vec<i64> = sessions(svc.store()).iter().map(|s| s.id).collect();

    svc.confirm_recovered(ids[0], 12, true).unwrap();
    // 하나 남아 있으면 여전히 거부
    assert_eq!(
        svc.handle(TimerEvent::Start(stored_task("C"))),
        vec![UiRequest::RecoveryFirst { pending: 1 }]
    );
    svc.discard_recovered(ids[1]).unwrap();

    let all = sessions(svc.store());
    assert_eq!(all[0].status, "confirmed");
    assert_eq!(all[0].confirmed_minutes, 12);
    assert_eq!(all[1].status, "discarded");
    let ob = outbox(svc.store());
    assert_eq!(ob.len(), 2, "확정 세션의 댓글+완료 처리");
    assert!(ob
        .iter()
        .all(|r| r.session_id == ids[0] && r.created_at == t(5000)));

    assert_eq!(svc.state(), &State::Idle, "모두 처리했으면 Idle");
    advance_to(&clock, 5100);
    svc.handle(TimerEvent::Start(stored_task("C")));
    assert!(
        matches!(svc.state(), State::Running(s) if s.task.id == "C" && s.started_at == t(5100))
    );
    assert_eq!(sessions(svc.store()).len(), 3);
}

#[test]
fn confirm_recovered_of_unknown_session_is_error() {
    let mut d = db();
    crashed_two(&mut d);
    let (mut svc, _, _) = open_at(&d, 5000);
    let before = dump(svc.store());
    assert!(svc.confirm_recovered(9999, 10, false).is_err());
    assert!(svc.discard_recovered(9999).is_err());
    assert_eq!(dump(svc.store()), before);
}

#[test]
fn clock_is_only_time_source() {
    // 모든 시각이 2031년 FakeClock이다. 실제 시계를 읽으면 값이 달라진다.
    let d = db();
    let (mut svc, _, clock) = open_at(&d, 100);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.advance(Duration::seconds(250));
    svc.handle(TimerEvent::Pause);
    let p = pauses(svc.store());
    assert_eq!(p[0].started_at, t(350));
    assert_eq!(time(&only_session(svc.store()).started_at), t(100));
}
