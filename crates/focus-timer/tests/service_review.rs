//! 작업 카드 12 회귀 테스트 (PR #14 리뷰 지적). 임시 DB와 FakeClock을 쓴다.
//! 1·2) 열 때와 복구 처리 뒤에는 복구 대상(confirming·auto_closed) 세션을 현재 상태로 올리지 않고 Idle로 둔다.
//!      State::Confirming은 이번 실행에서 Stop으로 연 확인 팝업에만 쓴다.
//! 3) DB 쓰기가 없는 전이는 쓰기 트랜잭션을 열지 않는다 (다른 연결이 쓰기 잠금을 잡고 있어도 바로 응답).

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::db::*;
use common::t;
use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::{Notice, State, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::store::Store;
use rusqlite::Connection;

fn open_at(d: &Db, at: i64) -> (TimerService, Vec<UiRequest>, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t(at)));
    let store = Store::open(&d.path).unwrap();
    let (svc, ui) = TimerService::open(store, clock.clone()).unwrap();
    (svc, ui, clock)
}

fn review(ui: &[UiRequest]) -> Vec<i64> {
    ui.iter()
        .find_map(|r| match r {
            UiRequest::ReviewRecovered(v) => Some(v.iter().map(|s| s.session_id).collect()),
            _ => None,
        })
        .unwrap_or_default()
}

/// 이번 실행에서 A를 시작해 1500초에 Stop(확인 팝업)한 뒤, 답하지 않고 서비스를 버린다.
fn quit_during_confirm(d: &Db) {
    let (mut svc, _, clock) = open_at(d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    assert!(matches!(svc.state(), State::Confirming(_)));
    svc.shutdown(t(1600)).unwrap();
    drop(svc);
}

// ---- 1) 확인 팝업 중 종료 → 재시작: Idle, 확인 요청, 시작 거부 ----

#[test]
fn reopen_after_quitting_during_confirm_is_idle_and_refuses_start() {
    let d = db();
    quit_during_confirm(&d);
    let (mut svc, ui, _) = open_at(&d, 5000);
    let id = only_session(svc.store()).id;
    assert_eq!(review(&ui), vec![id], "복구 확인 요청 없음: {ui:?}");
    assert_eq!(
        svc.state(),
        &State::Idle,
        "확인 대기 세션을 현재 상태로 올림"
    );
    assert_eq!(
        svc.handle(TimerEvent::Start(stored_task("B"))),
        vec![UiRequest::RecoveryFirst { pending: 1 }]
    );
    assert_eq!(sessions(svc.store()).len(), 1);
}

// ---- 2) 그 세션을 처리하면 시작이 허용된다 ----

#[test]
fn confirming_recovered_session_then_start_runs() {
    let d = db();
    quit_during_confirm(&d);
    let (mut svc, _, clock) = open_at(&d, 5000);
    let id = only_session(svc.store()).id;
    svc.confirm_recovered(id, 25, false).unwrap();
    assert_eq!(svc.state(), &State::Idle);
    clock.set(t(5100));
    svc.handle(TimerEvent::Start(stored_task("B")));
    assert!(
        matches!(svc.state(), State::Running(s) if s.task.id == "B"),
        "처리 뒤에도 시작이 안 됨: {:?}",
        svc.state()
    );
    assert_eq!(sessions(svc.store())[0].status, "confirmed");
}

#[test]
fn discarding_recovered_session_then_start_runs() {
    let d = db();
    quit_during_confirm(&d);
    let (mut svc, _, _) = open_at(&d, 5000);
    let id = only_session(svc.store()).id;
    svc.discard_recovered(id).unwrap();
    assert_eq!(svc.state(), &State::Idle);
    svc.handle(TimerEvent::Start(stored_task("B")));
    assert!(matches!(svc.state(), State::Running(s) if s.task.id == "B"));
}

// ---- 3) auto_closed와 confirming이 섞여 남은 경우 ----

#[test]
fn mixed_auto_closed_and_confirming_sessions_behave_the_same() {
    let d = db();
    // A: 윈도우 종료로 auto_closed (0~600초)
    {
        let (mut svc, _, _) = open_at(&d, 0);
        svc.handle(TimerEvent::Start(stored_task("A")));
        svc.shutdown(t(600)).unwrap();
    }
    // B: 확인 팝업 중에 끝낸 confirming 세션. A가 남아 있으면 B를 시작할 수 없으므로
    //    A를 잠시 버려 B를 만든 뒤, A를 auto_closed로 되돌려 둘을 섞는다.
    let (mut svc, _, clock) = open_at(&d, 1000);
    let a = sessions(svc.store())[0].id;
    svc.discard_recovered(a).unwrap();
    clock.set(t(1000));
    svc.handle(TimerEvent::Start(stored_task("B")));
    clock.set(t(2500));
    svc.handle(TimerEvent::Stop); // B confirming
    drop(svc);
    // A를 auto_closed로 되돌린다 → auto_closed(A)와 confirming(B)가 함께 남음
    let raw = Connection::open(&d.path).unwrap();
    raw.execute(
        "UPDATE sessions SET status = 'auto_closed' WHERE id = ?1",
        [a],
    )
    .unwrap();
    drop(raw);

    let (mut svc, ui, clock) = open_at(&d, 9000);
    let ids: Vec<i64> = sessions(svc.store()).iter().map(|s| s.id).collect();
    assert_eq!(
        review(&ui),
        ids,
        "두 세션 모두 확인 요청에 있어야 함: {ui:?}"
    );
    assert_eq!(svc.state(), &State::Idle);
    assert_eq!(
        svc.handle(TimerEvent::Start(stored_task("C"))),
        vec![UiRequest::RecoveryFirst { pending: 2 }]
    );
    svc.confirm_recovered(ids[1], 25, false).unwrap(); // B
    assert_eq!(svc.state(), &State::Idle);
    assert_eq!(
        svc.handle(TimerEvent::Start(stored_task("C"))),
        vec![UiRequest::RecoveryFirst { pending: 1 }]
    );
    svc.discard_recovered(ids[0]).unwrap(); // A
    clock.set(t(9100));
    svc.handle(TimerEvent::Start(stored_task("C")));
    assert!(matches!(svc.state(), State::Running(s) if s.task.id == "C"));
}

// ---- 이번 실행의 확인 팝업은 그대로 Confirming (회귀 방지) ----

#[test]
fn confirm_opened_in_this_run_stays_confirming_and_focuses_on_start() {
    let d = db();
    let (mut svc, _, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    assert!(matches!(svc.state(), State::Confirming(_)));
    // SDD 4장: Confirming 중 Start는 무시하고 팝업을 앞으로 (복구 대상이 아님)
    assert_eq!(
        svc.handle(TimerEvent::Start(stored_task("B"))),
        vec![UiRequest::FocusConfirmDialog]
    );
    svc.handle(TimerEvent::Confirm {
        minutes: 25,
        complete: false,
    });
    assert_eq!(svc.state(), &State::Idle);
}

// ---- 문제 3: DB 쓰기 없는 전이는 쓰기 잠금과 무관하게 바로 응답 ----

/// 다른 연결이 쓰기 잠금을 잡은 채로 `f`를 돌린다.
fn with_write_lock<T>(d: &Db, f: impl FnOnce() -> T) -> T {
    let other = Connection::open(&d.path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let out = f();
    other.execute_batch("ROLLBACK;").unwrap();
    out
}

fn assert_quick(started: Instant, what: &str) {
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{what}: 잠금을 기다림 ({:?})",
        started.elapsed()
    );
}

#[test]
fn idle_hotkeys_do_not_need_write_lock() {
    let d = db();
    let (mut svc, _, _) = open_at(&d, 0);
    with_write_lock(&d, || {
        for e in [TimerEvent::Pause, TimerEvent::Resume, TimerEvent::Stop] {
            let started = Instant::now();
            let ui = svc.handle(e.clone());
            assert_quick(started, &format!("{e:?}"));
            assert_eq!(
                ui,
                vec![UiRequest::ShowNotice {
                    notice: Notice::NoActiveSession,
                    persistent: false
                }],
                "{e:?}"
            );
        }
    });
}

#[test]
fn confirming_hotkeys_do_not_need_write_lock() {
    let d = db();
    let (mut svc, _, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    with_write_lock(&d, || {
        for e in [TimerEvent::Pause, TimerEvent::Resume, TimerEvent::Stop] {
            let started = Instant::now();
            let ui = svc.handle(e.clone());
            assert_quick(started, &format!("{e:?}"));
            assert_eq!(ui, vec![UiRequest::FocusConfirmDialog], "{e:?}");
        }
    });
}

#[test]
fn ask_and_paused_reminder_do_not_need_write_lock() {
    let d = db();
    let (mut svc, _, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    with_write_lock(&d, || {
        let started = Instant::now();
        let ui = svc.handle(TimerEvent::Start(stored_task("B")));
        assert_quick(started, "AskStopAndStart");
        assert_eq!(ui, vec![UiRequest::AskStopAndStart(stored_task("B"))]);
    });
    clock.set(t(300));
    svc.handle(TimerEvent::Pause);
    with_write_lock(&d, || {
        let started = Instant::now();
        let ui = svc.handle(TimerEvent::Unlocked);
        assert_quick(started, "Unlocked");
        assert_eq!(
            ui,
            vec![UiRequest::ShowNotice {
                notice: Notice::StillPaused {
                    task_title: "할 일 A".into()
                },
                persistent: true
            }]
        );
    });
}
