//! 작업 카드 14 Master 요청: 일시정지/재개 단축키 잠금 (PauseHotkeyGate).
//! 일시정지/재개를 보낸 순간 잠기고, 그 알림의 닫힘 신호가 오면 풀린다. 신호가 없으면 최대 10초 뒤 저절로 풀린다.

use chrono::{DateTime, Duration, TimeZone, Utc};
use pkm_tray::hotkey::HotkeyAction;
use pkm_tray::pause_gate::{PauseHotkeyGate, MAX_LOCK};

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + Duration::seconds(sec)
}

const PR: HotkeyAction = HotkeyAction::PauseResume;

#[test]
fn max_lock_is_ten_seconds() {
    assert_eq!(MAX_LOCK, Duration::seconds(10));
}

#[test]
fn first_press_passes_and_locks() {
    let mut g = PauseHotkeyGate::new();
    assert!(!g.is_locked(t(0)));
    assert!(g.try_pass(PR, t(0)));
    assert!(g.is_locked(t(0)));
}

#[test]
fn presses_while_locked_are_ignored() {
    // 14-43 증상: 1초 간격 4번 누름 → 일시정지 한 번만
    let mut g = PauseHotkeyGate::new();
    assert!(g.try_pass(PR, t(0)));
    for s in [1, 2, 3] {
        assert!(!g.try_pass(PR, t(s)), "{s}초 누름이 통과함");
    }
}

#[test]
fn notice_closed_unlocks() {
    let mut g = PauseHotkeyGate::new();
    assert!(g.try_pass(PR, t(0)));
    assert!(!g.try_pass(PR, t(1)));
    g.notice_closed();
    assert!(!g.is_locked(t(2)));
    assert!(g.try_pass(PR, t(2)), "알림을 닫은 뒤 누름(재개)이 막힘");
    assert!(g.is_locked(t(2)), "다시 잠겨야 함");
}

#[test]
fn unlocks_by_itself_after_ten_seconds_without_signal() {
    let mut g = PauseHotkeyGate::new();
    assert!(g.try_pass(PR, t(0)));
    assert!(!g.try_pass(PR, t(9)));
    assert!(g.try_pass(PR, t(11)), "닫힘 신호 없이 10초가 지났는데 막힘");
}

#[test]
fn ignored_presses_do_not_extend_the_lock() {
    // 잠금 시간은 통과한 누름부터 잰다. 무시된 9초 누름이 10초를 다시 세게 하면 안 된다.
    let mut g = PauseHotkeyGate::new();
    assert!(g.try_pass(PR, t(0)));
    assert!(!g.try_pass(PR, t(9)));
    assert!(g.try_pass(PR, t(11)));
    assert!(!g.try_pass(PR, t(12)), "새 잠금은 11초부터");
}

#[test]
fn start_and_stop_hotkeys_are_not_affected() {
    let mut g = PauseHotkeyGate::new();
    assert!(g.try_pass(PR, t(0)));
    // 잠긴 동안에도 시작·종료는 통과하고 잠금을 풀거나 늘리지 않는다.
    assert!(g.try_pass(HotkeyAction::Start, t(1)));
    assert!(g.try_pass(HotkeyAction::Stop, t(2)));
    assert!(g.try_pass(HotkeyAction::Start, t(2)));
    assert!(!g.try_pass(PR, t(3)), "다른 단축키가 잠금을 풂");
    assert!(g.try_pass(PR, t(11)), "다른 단축키가 잠금을 늘림");
}

#[test]
fn other_hotkeys_do_not_lock() {
    let mut g = PauseHotkeyGate::new();
    for s in 0..5 {
        assert!(g.try_pass(HotkeyAction::Start, t(s)));
        assert!(g.try_pass(HotkeyAction::Stop, t(s)));
    }
    assert!(!g.is_locked(t(5)));
    assert!(g.try_pass(PR, t(5)));
}

#[test]
fn notice_closed_when_not_locked_is_harmless() {
    let mut g = PauseHotkeyGate::new();
    g.notice_closed();
    assert!(!g.is_locked(t(0)));
    assert!(g.try_pass(PR, t(0)));
}
