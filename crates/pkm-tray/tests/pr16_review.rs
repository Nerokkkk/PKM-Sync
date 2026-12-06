//! 작업 카드 14 회귀 테스트 (PR #16 리뷰 지적). 임시 DB와 FakeClock을 쓴다.
//!
//! - 지적 1 (치명): 워커가 Quit을 받으면 먼저 service.shutdown(지금)으로 마감을 기록한 뒤 끝난다.
//! - 지적 1-추가: 진행 중 세션이 있을 때 일정 간격마다 하트비트를 기록해, 강제 종료 뒤에도 마지막 하트비트로 마감된다.
//! - 지적 2: [기록] 클릭은 Enter와 같은 경로 (수정 중이면 입력한 분).
//! - 지적 3: 확인 팝업은 상태가 Confirming을 벗어날 때 닫고, 기록 실패면 남긴다.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone, Utc};
use focus_timer::recovery::RecoveredSession;
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::{ConfirmRequest, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::confirm_state::{ConfirmDialog, MinutesError};
use pkm_tray::screen::{to_screen, ScreenCommand};
use pkm_tray::timer_worker::{TimerWorker, WorkerRequest};
use pkm_tray::ui_state::{UiCommand, UiState};
use tempfile::TempDir;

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

fn db_path(dir: &TempDir) -> std::path::PathBuf {
    dir.path().join("pkm.db")
}

fn open_service(dir: &TempDir, clock: Arc<FakeClock>) -> (TimerService, Vec<UiRequest>) {
    TimerService::open(Store::open(&db_path(dir)).unwrap(), clock).unwrap()
}

/// 상태 갱신이 올 때까지 UI 요청을 받는다.
fn wait_status(w: &TimerWorker) -> TimerStatus {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if let Some(UiRequest::UpdateStatus(s)) = w.recv_timeout(WAIT) {
            return s;
        }
    }
    panic!("상태 갱신이 오지 않음");
}

fn send(w: &TimerWorker, e: TimerEvent) {
    w.sender().send(WorkerRequest::Event(e)).unwrap();
}

/// 다음 실행: 새 서비스를 열어 복구 확인 목록을 돌려준다.
fn reopen_review(dir: &TempDir) -> Vec<RecoveredSession> {
    let (_, ui) = open_service(dir, Arc::new(FakeClock::new(t(99_999))));
    ui.into_iter()
        .find_map(|r| match r {
            UiRequest::ReviewRecovered(v) => Some(v),
            _ => None,
        })
        .unwrap_or_default()
}

// ---- 1) 치명: Quit 때 마감 기록 ----

#[test]
fn quit_while_running_records_close_at_now() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock.clone());
    let w = TimerWorker::spawn(svc);
    send(&w, TimerEvent::Start(task("A")));
    wait_status(&w);
    clock.set(t(1200)); // 20분 진행
    w.quit();

    let review = reopen_review(&dir);
    assert_eq!(review.len(), 1, "세션이 복구 대상에 없음 (0초로 버려짐?)");
    assert_eq!(review[0].active_seconds, 1200);
    assert_eq!(review[0].minutes, 20);
    assert_eq!(review[0].ended_at, t(1200));
}

#[test]
fn quit_while_paused_records_close_at_pause_start() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock.clone());
    let w = TimerWorker::spawn(svc);
    send(&w, TimerEvent::Start(task("A")));
    wait_status(&w);
    clock.set(t(600));
    send(&w, TimerEvent::Pause);
    assert!(matches!(wait_status(&w), TimerStatus::Paused { .. }));
    clock.set(t(3000));
    w.quit();

    let review = reopen_review(&dir);
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].ended_at, t(600));
    assert_eq!(review[0].active_seconds, 600);
}

#[test]
fn quit_while_idle_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock);
    let w = TimerWorker::spawn(svc);
    w.quit();
    let store = Store::open(&db_path(&dir)).unwrap();
    let n: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

// ---- 1-추가) 하트비트 ----

fn last_heartbeat(dir: &TempDir) -> Option<DateTime<Utc>> {
    let store = Store::open(&db_path(dir)).unwrap();
    store
        .conn()
        .query_row("SELECT last_heartbeat FROM active_session", [], |r| {
            r.get::<_, String>(0)
        })
        .ok()
        .map(|s| {
            DateTime::parse_from_rfc3339(&s)
                .unwrap()
                .with_timezone(&Utc)
        })
}

fn wait_heartbeat(dir: &TempDir, at: DateTime<Utc>) {
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if last_heartbeat(dir) == Some(at) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "하트비트가 {at}로 기록되지 않음 (마지막: {:?})",
        last_heartbeat(dir)
    );
}

#[test]
fn heartbeat_is_written_periodically_while_running() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock.clone());
    let w = TimerWorker::spawn_with_heartbeat(svc, Duration::from_millis(50));
    send(&w, TimerEvent::Start(task("A")));
    wait_status(&w);
    clock.set(t(300));
    wait_heartbeat(&dir, t(300));
    clock.set(t(600));
    wait_heartbeat(&dir, t(600));
    w.quit();
}

#[test]
fn crash_after_heartbeats_recovers_at_last_heartbeat() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock.clone());
    let w = TimerWorker::spawn_with_heartbeat(svc, Duration::from_millis(50));
    send(&w, TimerEvent::Start(task("A")));
    wait_status(&w);
    clock.set(t(900));
    wait_heartbeat(&dir, t(900));
    // 강제 종료 흉내: Quit도 마감도 없이 워커를 버린다 (스레드는 테스트 끝까지 남음).
    std::mem::forget(w);

    let review = reopen_review(&dir);
    assert_eq!(review.len(), 1, "강제 종료 뒤 세션이 사라짐");
    assert_eq!(review[0].ended_at, t(900));
    assert_eq!(review[0].active_seconds, 900);
}

#[test]
fn no_heartbeat_while_idle() {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = open_service(&dir, clock.clone());
    let w = TimerWorker::spawn_with_heartbeat(svc, Duration::from_millis(30));
    clock.set(t(500));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(last_heartbeat(&dir), None);
    let store = Store::open(&db_path(&dir)).unwrap();
    let n: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0, "대기 상태인데 무언가 씀");
    w.quit();
}

#[test]
fn default_heartbeat_interval_is_30_seconds() {
    assert_eq!(
        pkm_tray::timer_worker::HEARTBEAT_INTERVAL,
        Duration::from_secs(30)
    );
}

// ---- 2) [기록] 클릭 = Enter 경로 ----

fn request(minutes: u32) -> ConfirmRequest {
    ConfirmRequest {
        task: task("A"),
        active_seconds: i64::from(minutes) * 60,
        minutes,
        is_recurring: false,
        next: None,
    }
}

#[test]
fn record_button_uses_edited_minutes() {
    let mut d = ConfirmDialog::new(request(25));
    d.start_edit();
    d.edit = Some("40".into());
    d.complete = true;
    assert_eq!(
        d.record_button(),
        Ok(TimerEvent::Confirm {
            minutes: 40,
            complete: true
        }),
        "수정한 분 대신 계산값으로 확정됨"
    );
    assert_eq!(d.record_button(), d.enter(), "[기록]과 Enter가 다름");
}

#[test]
fn record_button_without_edit_uses_computed_minutes() {
    let d = ConfirmDialog::new(request(25));
    assert_eq!(
        d.record_button(),
        Ok(TimerEvent::Confirm {
            minutes: 25,
            complete: false
        })
    );
}

#[test]
fn record_button_with_invalid_edit_returns_error() {
    let mut d = ConfirmDialog::new(request(25));
    d.start_edit();
    for (text, err) in [
        ("abc", MinutesError::NotNumber),
        ("0", MinutesError::OutOfRange),
        ("", MinutesError::Empty),
    ] {
        d.edit = Some(text.into());
        assert_eq!(d.record_button(), Err(err), "{text:?}");
    }
}

// ---- 3) 확인 팝업은 Confirming을 벗어날 때 닫고, 실패면 남긴다 ----

fn confirming_ui() -> UiState {
    let mut ui = UiState::default();
    ui.apply(UiCommand::OpenConfirm(ConfirmDialog::new(request(25))));
    assert!(ui.confirm.is_some());
    ui
}

#[test]
fn record_failure_keeps_confirm_popup() {
    let mut ui = confirming_ui();
    // 기록 실패는 알림만 되고, 상태 갱신이 없으므로 팝업에 영향이 없다.
    let cmds = to_screen(UiRequest::RecordFailed {
        message: "database is locked".into(),
    });
    assert!(
        cmds.iter()
            .all(|c| matches!(c, ScreenCommand::Toast { .. })),
        "{cmds:?}"
    );
    // 상태가 여전히 Confirming이면 팝업은 남는다.
    ui.apply(UiCommand::Status(TimerStatus::Confirming {
        task_title: "할 일 A".into(),
    }));
    assert!(ui.confirm.is_some(), "실패했는데 팝업이 닫힘");
}

#[test]
fn leaving_confirming_closes_popup() {
    for status in [
        TimerStatus::Idle,
        TimerStatus::Running {
            task_title: "다음 할 일".into(),
        },
    ] {
        let mut ui = confirming_ui();
        ui.apply(UiCommand::Status(status.clone()));
        assert!(ui.confirm.is_none(), "{status:?}인데 팝업이 남음");
    }
}

#[test]
fn status_without_popup_is_harmless() {
    let mut ui = UiState::default();
    ui.apply(UiCommand::Status(TimerStatus::Idle));
    assert!(ui.confirm.is_none());
    assert!(!ui.quit_requested);
}
