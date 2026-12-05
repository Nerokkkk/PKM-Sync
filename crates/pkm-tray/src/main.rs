//! pkm-tray 실행 파일. 윈도우에서만 동작한다. (작업 카드 11)
//! 숨김 창, 전역 단축키, 트레이, egui 창, 지속 알림을 한 프로그램에서 띄운다. 구현: 개발자.

#[cfg(windows)]
fn main() {
    todo!("구현: 개발자")
}

#[cfg(not(windows))]
fn main() {
    eprintln!("pkm-tray는 윈도우에서만 동작합니다.");
    std::process::exit(1);
}
