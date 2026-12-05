//! pkm-tray: 윈도우 트레이 시험 구현 (작업 카드 11).
//! 윈도우와 무관한 순수 로직은 여기(lib)에, 윈도우 전용 코드는 `cfg(windows)` 모듈에만 둔다.

pub mod hotkey;

#[cfg(windows)]
pub mod single_instance;
