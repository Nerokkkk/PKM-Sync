//! pkm-tray 실행 파일. 윈도우에서만 동작한다. (작업 카드 11)
//! 숨김 창, 전역 단축키, 트레이, egui 창, 지속 알림을 한 프로그램에서 띄운다.
//! 시험 구현이라 디버그 빌드는 콘솔을 함께 띄워 로그를 보여 준다. 릴리스 빌드는 콘솔 없이 뜬다.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(pkm_tray::app::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("pkm-tray는 윈도우에서만 동작합니다.");
    std::process::exit(1);
}
