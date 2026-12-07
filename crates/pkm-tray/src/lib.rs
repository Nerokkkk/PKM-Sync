//! pkm-tray: 윈도우 트레이 시험 구현 (작업 카드 11).
//! 윈도우와 무관한 순수 로직은 여기(lib)에, 윈도우 전용 코드는 `cfg(windows)` 모듈에만 둔다.

pub mod comment_sender;
pub mod confirm_state;
pub mod hotkey;
pub mod notice_throttle;
pub mod pause_gate;
pub mod picker_state;
pub mod screen;
pub mod startup_error;
pub mod timer_worker;
pub mod toast_policy;
pub mod token_form;
pub mod token_settings;
pub mod tooltip;
pub mod ui_state;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod confirm_window;
#[cfg(windows)]
pub mod hotkeys;
#[cfg(windows)]
pub mod log;
#[cfg(windows)]
pub mod notify;
#[cfg(windows)]
pub mod picker_window;
#[cfg(windows)]
pub mod sender_ui;
#[cfg(windows)]
pub mod shortcut;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod timer_ui;
#[cfg(windows)]
pub mod token_window;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod ui;
#[cfg(windows)]
pub mod watcher;
#[cfg(windows)]
pub mod win_events;
