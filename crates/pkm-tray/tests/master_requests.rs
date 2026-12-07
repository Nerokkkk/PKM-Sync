//! 작업 카드 14 Master 요청 테스트 (PR #16 시험판 925c47d 사용 뒤).
//! - A: 확인 팝업 [취소] 버튼 → TimerEvent::Cancel
//! - B: 시작·일시정지·재개·종료 상태 알림 (할 일 제목 포함, 전이마다 하나)
//! - C: 같은 알림은 5초에 한 번만 (주입 시각)

use std::sync::Arc;

use chrono::{DateTime, Duration, TimeZone, Utc};
use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::{ConfirmRequest, PauseReason, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::confirm_state::ConfirmDialog;
use pkm_tray::notice_throttle::{NoticeThrottle, DEFAULT_WINDOW};
use pkm_tray::screen::{to_screen, ScreenCommand};
use tempfile::TempDir;

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + Duration::seconds(sec)
}

fn task(id: &str, title: &str) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

// ---- A: [취소] 버튼 ----

#[test]
fn confirm_cancel_button_sends_cancel() {
    let d = ConfirmDialog::new(ConfirmRequest {
        task: task("A", "보고서"),
        active_seconds: 1500,
        minutes: 25,
        is_recurring: false,
        next: None,
    });
    assert_eq!(d.cancel(), TimerEvent::Cancel);
}

// ---- B: 상태 알림 ----

struct Svc {
    _dir: TempDir,
    svc: TimerService,
    clock: Arc<FakeClock>,
}

fn svc() -> Svc {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (svc, _) = TimerService::open(
        Store::open(&dir.path().join("pkm.db")).unwrap(),
        clock.clone(),
    )
    .unwrap();
    Svc {
        _dir: dir,
        svc,
        clock,
    }
}

/// 전이 하나의 UI 요청을 화면 명령으로 바꿔 알림 문구만 모은다.
fn toasts(ui: Vec<UiRequest>) -> Vec<(String, bool)> {
    ui.into_iter()
        .flat_map(to_screen)
        .filter_map(|c| match c {
            ScreenCommand::Toast { text, persistent } => Some((text, persistent)),
            _ => None,
        })
        .collect()
}

fn one_toast(ui: Vec<UiRequest>, what: &str) -> String {
    let ts = toasts(ui);
    assert_eq!(ts.len(), 1, "{what}: 알림이 하나가 아님: {ts:?}");
    ts.into_iter().next().unwrap().0
}

#[test]
fn start_shows_one_notice_with_title() {
    let mut s = svc();
    let text = one_toast(
        s.svc.handle(TimerEvent::Start(task("A", "보고서 쓰기"))),
        "시작",
    );
    assert!(text.contains("보고서 쓰기"), "{text}");
    assert!(text.contains("시작"), "{text}");
}

#[test]
fn pause_notice_shows_title_and_work_minutes() {
    let mut s = svc();
    s.svc.handle(TimerEvent::Start(task("A", "보고서 쓰기")));
    s.clock.set(t(600));
    let text = one_toast(s.svc.handle(TimerEvent::Pause), "일시정지");
    assert!(text.contains("보고서 쓰기"), "{text}");
    assert!(text.contains("일시정지"), "{text}");
    assert!(text.contains("10분"), "작업 분이 없음: {text}");
}

#[test]
fn resume_shows_one_notice_with_title() {
    let mut s = svc();
    s.svc.handle(TimerEvent::Start(task("A", "보고서 쓰기")));
    s.clock.set(t(600));
    s.svc.handle(TimerEvent::Pause);
    s.clock.set(t(700));
    let text = one_toast(s.svc.handle(TimerEvent::Resume), "재개");
    assert!(text.contains("보고서 쓰기"), "{text}");
    assert!(text.contains("재개"), "{text}");
}

#[test]
fn stop_shows_one_notice_asking_to_check_record() {
    let mut s = svc();
    s.svc.handle(TimerEvent::Start(task("A", "보고서 쓰기")));
    s.clock.set(t(1500));
    let ui = s.svc.handle(TimerEvent::Stop);
    assert!(
        ui.iter()
            .any(|r| matches!(r, UiRequest::OpenConfirmDialog(_))),
        "확인 팝업도 떠야 함"
    );
    let text = one_toast(ui, "종료");
    assert!(text.contains("보고서 쓰기"), "{text}");
    assert!(text.contains("종료"), "{text}");
    assert!(text.contains("확인"), "{text}");
}

#[test]
fn auto_pause_keeps_single_persistent_notice() {
    let mut s = svc();
    s.svc.handle(TimerEvent::Start(task("A", "보고서 쓰기")));
    s.clock.set(t(300));
    let ts = toasts(s.svc.handle(TimerEvent::AutoPause {
        reason: PauseReason::Lock,
        at: t(290),
    }));
    assert_eq!(ts.len(), 1, "자동 일시정지 알림이 겹침: {ts:?}");
    assert!(ts[0].1, "자동 일시정지는 지속 알림");
    assert!(ts[0].0.contains("보고서 쓰기"));
}

// ---- C: 같은 알림 5초에 한 번 ----

#[test]
fn default_window_is_five_seconds() {
    assert_eq!(DEFAULT_WINDOW, Duration::seconds(5));
}

#[test]
fn same_notice_only_once_per_window() {
    let mut th = NoticeThrottle::new(DEFAULT_WINDOW);
    let text = "진행 중인 작업 없음";
    assert!(th.allow(text, t(0)));
    assert!(!th.allow(text, t(2)));
    assert!(!th.allow(text, t(4)));
    assert!(th.allow(text, t(6)), "5초가 지나면 다시 띄워야 함");
}

#[test]
fn window_counts_from_last_shown_not_last_request() {
    let mut th = NoticeThrottle::new(DEFAULT_WINDOW);
    let text = "진행 중인 작업 없음";
    assert!(th.allow(text, t(0)));
    assert!(!th.allow(text, t(4)));
    assert!(th.allow(text, t(8)), "막힌 요청이 창을 늘리면 안 됨");
}

#[test]
fn different_notices_are_not_blocked() {
    let mut th = NoticeThrottle::new(DEFAULT_WINDOW);
    assert!(th.allow("진행 중인 작업 없음", t(0)));
    assert!(th.allow("보고서 쓰기 시작", t(1)));
    assert!(th.allow("보고서 쓰기 일시정지 (작업 1분)", t(2)));
    assert!(!th.allow("진행 중인 작업 없음", t(3)));
}
