//! 작업 카드 14 보고된 문제 D(1): 지속 알림의 [재개] 버튼은 일시정지 알림에만 달린다 (다른 알림에서는 누를 수 있는데 아무 일도 없었다).

use focus_timer::service::UiRequest;
use focus_timer::state_machine::{Notice, PauseReason};
use pkm_tray::screen::has_resume_button;

fn notice(notice: Notice, persistent: bool) -> UiRequest {
    UiRequest::ShowNotice { notice, persistent }
}

#[test]
fn pause_notices_that_persist_have_resume_button() {
    let auto = Notice::AutoPaused {
        reason: PauseReason::Lock,
        task_title: "보고서".into(),
    };
    assert!(has_resume_button(&notice(auto, true)));
    let still = Notice::StillPaused {
        task_title: "보고서".into(),
    };
    assert!(has_resume_button(&notice(still, true)));
}

#[test]
fn other_persistent_notices_have_no_resume_button() {
    assert!(!has_resume_button(&UiRequest::RecoveryFirst { pending: 1 }));
    assert!(!has_resume_button(&UiRequest::RecordFailed {
        message: "실패".into()
    }));
    assert!(!has_resume_button(&notice(Notice::NoActiveSession, true)));
}

#[test]
fn plain_notices_have_no_buttons() {
    let paused = Notice::Paused {
        task_title: "보고서".into(),
        minutes: 3,
    };
    assert!(!has_resume_button(&notice(paused, false)));
}
