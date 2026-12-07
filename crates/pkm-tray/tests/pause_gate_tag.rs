//! 일시정지/재개 단축키 잠금 보강: 그 일시정지·재개 알림의 닫힘만 잠금을 푼다 (설계자 결정, 작업 카드 14).

use std::sync::mpsc::channel;

use chrono::{DateTime, Duration, TimeZone, Utc};
use focus_timer::service::UiRequest;
use focus_timer::state_machine::Notice;
use pkm_tray::pause_gate::TrackedPauseGate;
use pkm_tray::screen::is_pause_resume_notice;
use pkm_tray::ui_state::{UiCommand, UiState};

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + Duration::seconds(sec)
}

#[test]
fn closing_its_own_notice_unlocks() {
    let mut g = TrackedPauseGate::default();
    assert!(g.press(t(0)));
    assert!(!g.press(t(1)));
    g.tag().close();
    assert!(g.press(t(2)));
    assert!(!g.press(t(3)), "다시 잠겨야 함");
}

#[test]
fn closing_an_older_notice_does_not_unlock() {
    let mut g = TrackedPauseGate::default();
    assert!(g.press(t(0)));
    let old = g.tag();
    assert!(g.press(t(11)), "10초 뒤에는 저절로 풀림");
    old.close();
    assert!(!g.press(t(12)), "앞선 알림의 닫힘이 새 잠금을 풂");
}

#[test]
fn closing_the_fallback_window_unlocks() {
    let mut g = TrackedPauseGate::default();
    assert!(g.press(t(0)));
    let (tx, rx) = channel();
    tx.send(UiCommand::Fallback {
        title: "다른 알림".into(),
        text: "x".into(),
    })
    .unwrap();
    tx.send(UiCommand::TrackedFallback {
        title: "일시정지".into(),
        text: "x".into(),
        tag: g.tag(),
    })
    .unwrap();
    let mut state = UiState::default();
    state.apply_pending(&rx);
    let ids: Vec<u64> = state.fallbacks.iter().map(|w| w.id).collect();

    state.close_fallbacks(&ids[..1]);
    assert!(!g.press(t(1)), "다른 창의 닫힘이 잠금을 풂");
    state.close_fallbacks(&ids[1..]);
    assert!(g.press(t(2)));
}

#[test]
fn only_pause_and_resume_notices_are_tracked() {
    let notice = |notice| UiRequest::ShowNotice {
        notice,
        persistent: false,
    };
    let title = || "보고서".to_string();
    assert!(is_pause_resume_notice(&notice(Notice::Paused {
        task_title: title(),
        minutes: 1
    })));
    assert!(is_pause_resume_notice(&notice(Notice::Resumed {
        task_title: title()
    })));
    assert!(!is_pause_resume_notice(&notice(Notice::Started {
        task_title: title()
    })));
    assert!(!is_pause_resume_notice(&notice(Notice::NoActiveSession)));
}
