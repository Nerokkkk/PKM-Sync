//! 작업 카드 14 구현 보강 테스트: 마우스 선택, 워커 알림·경과 시간, 확인 팝업·질문 창 명령. 기존 테스트는 바꾸지 않았다.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::{ConfirmRequest, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::confirm_state::ConfirmDialog;
use pkm_tray::picker_state::PickerState;
use pkm_tray::screen::SwitchQuestion;
use pkm_tray::timer_worker::{TimerWorker, WorkerRequest};
use pkm_tray::ui_state::{Applied, UiCommand, UiState};

const WAIT: Duration = Duration::from_secs(5);

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + chrono::Duration::seconds(sec)
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("할 일 {id}"),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

fn kst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

// ---- 마우스로 고르기 ----

#[test]
fn select_moves_selection_and_ignores_unknown_ids() {
    let mut s = PickerState::new(vec![task("A"), task("B")], vec![], false, false, kst());
    assert_eq!(s.selected().map(|t| t.id.as_str()), Some("A"));
    s.select("B");
    assert_eq!(s.selected().map(|t| t.id.as_str()), Some("B"));
    s.select("없는 id");
    assert_eq!(s.selected().map(|t| t.id.as_str()), Some("B"));
}

// ---- 워커: 알림과 경과 시간 ----

fn worker_with_notify(
    counter: Arc<AtomicUsize>,
) -> (tempfile::TempDir, Arc<FakeClock>, TimerWorker) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("pkm.db")).unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (service, _) = TimerService::open(store, clock.clone()).unwrap();
    assert_eq!(service.status(), TimerStatus::Idle);
    let worker = TimerWorker::spawn_with_notify(service, move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    (dir, clock, worker)
}

#[test]
fn notify_is_called_when_ui_requests_are_sent() {
    let counter = Arc::new(AtomicUsize::new(0));
    let (_dir, _clock, worker) = worker_with_notify(counter.clone());
    worker
        .sender()
        .send(WorkerRequest::Event(TimerEvent::Start(task("A"))))
        .unwrap();
    while !matches!(worker.recv_timeout(WAIT), Some(UiRequest::UpdateStatus(_))) {}
    assert!(counter.load(Ordering::SeqCst) >= 1);
    worker.quit();
}

#[test]
fn elapsed_seconds_follow_the_clock_and_skip_pauses() {
    let (_dir, clock, worker) = worker_with_notify(Arc::new(AtomicUsize::new(0)));
    assert_eq!(worker.elapsed_seconds(), 0);
    let tx = worker.sender();
    tx.send(WorkerRequest::Event(TimerEvent::Start(task("A"))))
        .unwrap();
    while !matches!(worker.recv_timeout(WAIT), Some(UiRequest::UpdateStatus(_))) {}
    clock.set(t(120));
    tx.send(WorkerRequest::Event(TimerEvent::Pause)).unwrap();
    while !matches!(worker.recv_timeout(WAIT), Some(UiRequest::UpdateStatus(_))) {}
    assert_eq!(worker.elapsed_seconds(), 120);
    // 일시정지 중에는 시계가 가도 늘지 않는다 (워커가 주기적으로 다시 계산한다).
    clock.set(t(300));
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(worker.elapsed_seconds(), 120);
    worker.quit();
}

// ---- 확인 팝업·질문 창 명령 ----

fn confirm_request() -> ConfirmRequest {
    ConfirmRequest {
        task: task("A"),
        active_seconds: 1500,
        minutes: 25,
        is_recurring: false,
        next: None,
    }
}

#[test]
fn open_confirm_and_switch_commands_keep_windows_alive_until_closed() {
    let mut state = UiState::default();
    assert_eq!(
        state.apply(UiCommand::OpenConfirm(
            ConfirmDialog::new(confirm_request())
        )),
        Applied::ConfirmOpened
    );
    assert!(state.confirm.is_some() && state.focus_confirm && state.has_windows());
    state.focus_confirm = false;
    assert_eq!(
        state.apply(UiCommand::FocusConfirm),
        Applied::ConfirmFocused
    );
    assert!(state.focus_confirm, "떠 있으면 앞으로 가져옴");
    assert_eq!(
        state.apply(UiCommand::AskSwitch(SwitchQuestion { next: task("B") })),
        Applied::SwitchAsked
    );
    assert!(state.switch.is_some());
    state.close_confirm();
    assert!(state.has_windows(), "질문 창이 아직 남음");
    state.close_switch();
    assert!(!state.has_windows());
}

#[test]
fn focus_confirm_without_dialog_does_nothing() {
    let mut state = UiState::default();
    state.apply(UiCommand::FocusConfirm);
    assert!(!state.focus_confirm);
}

// ---- 시작 실패 안내 문구 ----

#[test]
fn startup_error_message_names_reason_and_log_location() {
    let text = pkm_tray::startup_error::message(
        "기록 DB 열기 실패: unable to open database file",
        Some(r"%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log"),
    );
    assert!(text.contains("기록 DB 열기 실패"), "{text}");
    assert!(text.contains("%LOCALAPPDATA%"), "{text}");
    assert!(!pkm_tray::startup_error::TITLE.trim().is_empty());
    let none = pkm_tray::startup_error::message("원인", None);
    assert!(none.contains("원인"), "{none}");
}
