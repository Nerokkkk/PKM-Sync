//! 작업 카드 12 테스트 2: UI 요청 변환·하트비트·종료 (기준 4·6·7). 임시 DB와 FakeClock을 쓴다.

mod common;

use std::sync::Arc;

use common::db::*;
use common::t;
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::{Notice, PauseReason, State, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::store::Store;

fn open_at(d: &Db, at: i64) -> (TimerService, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t(at)));
    let store = Store::open(&d.path).unwrap();
    let (svc, _) = TimerService::open(store, clock.clone()).unwrap();
    (svc, clock)
}

fn last_status(ui: &[UiRequest]) -> Option<TimerStatus> {
    ui.iter().rev().find_map(|r| match r {
        UiRequest::UpdateStatus(s) => Some(s.clone()),
        _ => None,
    })
}

// ---- 기준 4: 효과에서 뽑은 UI 요청 ----

#[test]
fn idle_hotkeys_only_show_short_notice() {
    let d = db();
    let (mut svc, _) = open_at(&d, 0);
    for e in [TimerEvent::Pause, TimerEvent::Resume, TimerEvent::Stop] {
        let ui = svc.handle(e.clone());
        assert_eq!(
            ui,
            vec![UiRequest::ShowNotice {
                notice: Notice::NoActiveSession,
                persistent: false
            }],
            "{e:?}"
        );
    }
}

#[test]
fn status_updates_follow_transitions() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    let title = "할 일 A".to_string();
    let ui = svc.handle(TimerEvent::Start(stored_task("A")));
    assert_eq!(
        last_status(&ui),
        Some(TimerStatus::Running {
            task_title: title.clone()
        })
    );
    clock.set(t(100));
    let ui = svc.handle(TimerEvent::Pause);
    assert_eq!(
        last_status(&ui),
        Some(TimerStatus::Paused {
            task_title: title.clone()
        })
    );
    clock.set(t(160));
    let ui = svc.handle(TimerEvent::Resume);
    assert_eq!(
        last_status(&ui),
        Some(TimerStatus::Running {
            task_title: title.clone()
        })
    );
    clock.set(t(1500));
    let ui = svc.handle(TimerEvent::Stop);
    assert_eq!(
        last_status(&ui),
        Some(TimerStatus::Confirming {
            task_title: title.clone()
        })
    );
    clock.set(t(1600));
    let ui = svc.handle(TimerEvent::Confirm {
        minutes: 24,
        complete: false,
    });
    assert_eq!(last_status(&ui), Some(TimerStatus::Idle));
}

#[test]
fn stop_over_60_seconds_opens_confirm_dialog_with_minutes() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    let ui = svc.handle(TimerEvent::Stop);
    let req = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::OpenConfirmDialog(req) => Some(req.clone()),
            _ => None,
        })
        .expect("확인 팝업 열기");
    assert_eq!(req.task.id, "A");
    assert_eq!(req.minutes, 25);
    assert!(req.is_recurring);
}

#[test]
fn short_stop_opens_confirm_dialog_instead_of_discarding() {
    // 작업 카드 20: 60초 미만이면 자동 버림 대신 "1분 미만" 확인 팝업.
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(40));
    let ui = svc.handle(TimerEvent::Stop);
    assert!(!ui.contains(&UiRequest::ShowNotice {
        notice: Notice::ShortSessionDiscarded,
        persistent: false
    }));
    let req = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::OpenConfirmDialog(req) => Some(req.clone()),
            _ => None,
        })
        .expect("확인 팝업이 없음");
    assert_eq!(req.active_seconds, 40);
    assert!(matches!(svc.state(), State::Confirming(_)));
}

#[test]
fn start_other_while_running_asks_and_confirming_hotkey_focuses_dialog() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    let ui = svc.handle(TimerEvent::Start(stored_task("B")));
    assert_eq!(ui, vec![UiRequest::AskStopAndStart(stored_task("B"))]);
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    let ui = svc.handle(TimerEvent::Pause);
    assert_eq!(ui, vec![UiRequest::FocusConfirmDialog]);
}

#[test]
fn autopause_shows_persistent_notice() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(300));
    let ui = svc.handle(TimerEvent::AutoPause {
        reason: PauseReason::Lock,
        at: t(290),
    });
    assert!(ui.contains(&UiRequest::ShowNotice {
        notice: Notice::AutoPaused {
            reason: PauseReason::Lock,
            task_title: "할 일 A".into()
        },
        persistent: true
    }));
}

// ---- 기준 6: heartbeat ----

#[test]
fn heartbeat_records_only_while_active_and_keeps_state() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    clock.set(t(30));
    svc.heartbeat().unwrap();
    assert_eq!(active(svc.store()), None, "진행 중 세션이 없는데 기록함");

    clock.set(t(100));
    svc.handle(TimerEvent::Start(stored_task("A")));
    let before = svc.state().clone();
    clock.set(t(130));
    svc.heartbeat().unwrap();
    let id = only_session(svc.store()).id;
    assert_eq!(active(svc.store()), Some((id, t(130))));
    assert_eq!(svc.state(), &before, "하트비트가 상태를 바꿈");
}

// ---- 기준 7: shutdown ----

#[test]
fn shutdown_while_running_closes_at_given_time() {
    let d = db();
    let (mut svc, _) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    svc.shutdown(t(1000)).unwrap();
    let row = only_session(svc.store());
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1000)));
    assert_eq!(active(svc.store()), None);
}

#[test]
fn shutdown_while_paused_closes_at_pause_start() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(300));
    svc.handle(TimerEvent::Pause);
    svc.shutdown(t(5000)).unwrap();
    let row = only_session(svc.store());
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(300)));
    assert!(pauses(svc.store()).iter().all(|p| p.ended_at.is_some()));
}

#[test]
fn shutdown_without_active_session_writes_nothing() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    // 확인 대기 상태 (진행 중 아님)
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    let before = only_session(svc.store());
    svc.shutdown(t(2000)).unwrap();
    let after = only_session(svc.store());
    assert_eq!(after.status, before.status);
    assert_eq!(after.ended_at, before.ended_at);
    // 빈 DB에서도 아무것도 쓰지 않는다
    let d2 = db();
    let (mut svc2, _) = open_at(&d2, 0);
    svc2.shutdown(t(10)).unwrap();
    assert!(sessions(svc2.store()).is_empty());
}

#[test]
fn shutdown_then_next_open_reviews_the_session() {
    let d = db();
    {
        let (mut svc, _) = open_at(&d, 0);
        svc.handle(TimerEvent::Start(stored_task("A")));
        svc.shutdown(t(1200)).unwrap();
    }
    let clock = Arc::new(FakeClock::new(t(9000)));
    let (_, ui) = TimerService::open(Store::open(&d.path).unwrap(), clock).unwrap();
    let review = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::ReviewRecovered(v) => Some(v.clone()),
            _ => None,
        })
        .expect("다음 실행에서 확인 요청");
    assert_eq!(review[0].ended_at, t(1200));
    assert_eq!(review[0].minutes, 20);
}
