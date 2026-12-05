//! 작업 카드 11 기준 7 (윈도우 전용 통합 테스트): 이미 실행 중이면 두 번째 실행은 바로 끝난다.
//! 실제 트레이 아이콘이 뜨므로 수동으로 돌린다: cargo test -p pkm-tray --test single_run -- --ignored

#[cfg(windows)]
#[test]
#[ignore = "실제 트레이 프로그램을 띄운다. 윈도우에서 수동 실행"]
fn second_instance_exits_quickly() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    let exe = env!("CARGO_BIN_EXE_pkm-tray");
    let mut first = Command::new(exe).spawn().expect("첫 번째 실행");
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        first.try_wait().unwrap().is_none(),
        "첫 번째 프로그램이 바로 끝남"
    );

    let mut second = Command::new(exe).spawn().expect("두 번째 실행");
    let started = Instant::now();
    let ended = loop {
        if let Some(status) = second.try_wait().unwrap() {
            break Some(status);
        }
        if started.elapsed() > Duration::from_secs(5) {
            break None;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let still_running = first.try_wait().unwrap().is_none();
    // 정리: 남은 프로그램을 끈다.
    let _ = second.kill();
    let _ = first.kill();
    let _ = first.wait();

    assert!(ended.is_some(), "두 번째 프로그램이 5초 안에 끝나지 않음");
    assert!(still_running, "두 번째 실행 때문에 첫 번째 프로그램이 끝남");
}
