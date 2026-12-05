//! PR #13 리뷰 수정의 회귀 테스트. (작업 카드 11)
//! 화면에 창이 실제로 사라지는지는 자동으로 확인할 수 없어 수동 점검표와 직접 실행으로 본다.
//! 여기서는 순서와 입력 검사처럼 코드로 확인할 수 있는 부분만 다룬다.

use std::sync::mpsc::channel;

use pkm_tray::ui_state::{Applied, UiCommand, UiState, CLEANUP_FRAMES};

fn fallback(title: &str) -> UiCommand {
    UiCommand::Fallback {
        title: title.to_string(),
        text: "본문".to_string(),
    }
}

// 리뷰 3: UI 스레드가 준비되기 전에 쌓인 명령이 준비된 뒤 도착 순서대로 모두 처리된다.
#[test]
fn commands_queued_before_ui_ready_are_all_applied_in_order() {
    let (tx, rx) = channel();
    tx.send(fallback("먼저")).unwrap();
    tx.send(UiCommand::OpenPicker).unwrap();
    tx.send(UiCommand::Quit).unwrap();

    let mut state = UiState::default();
    let applied = state.apply_pending(&rx);

    assert_eq!(
        applied,
        vec![
            Applied::FallbackOpened("먼저".to_string()),
            Applied::PickerOpened,
            Applied::QuitRequested,
        ]
    );
    assert_eq!(state.fallbacks.len(), 1);
    assert!(state.picker_open);
    assert!(state.quit_requested, "종료 요청이 빠짐");
    // 처리하고 나면 큐는 비어 있다.
    assert!(state.apply_pending(&rx).is_empty());
}

#[test]
fn quit_alone_before_ready_is_applied() {
    let (tx, rx) = channel();
    tx.send(UiCommand::Quit).unwrap();
    let mut state = UiState::default();
    assert_eq!(state.apply_pending(&rx), vec![Applied::QuitRequested]);
    assert!(state.quit_requested);
}

#[test]
fn opening_picker_twice_asks_to_focus_it() {
    let mut state = UiState::default();
    assert_eq!(state.apply(UiCommand::OpenPicker), Applied::PickerOpened);
    assert!(!state.focus_picker);
    assert_eq!(state.apply(UiCommand::OpenPicker), Applied::PickerFocused);
    assert!(state.focus_picker);
}

#[test]
fn fallback_windows_get_distinct_ids_and_close_individually() {
    let mut state = UiState::default();
    state.apply(fallback("가"));
    state.apply(fallback("나"));
    let ids: Vec<u64> = state.fallbacks.iter().map(|w| w.id).collect();
    assert_ne!(ids[0], ids[1]);
    state.close_fallbacks(&ids[..1]);
    assert_eq!(state.fallbacks.len(), 1);
    assert_eq!(state.fallbacks[0].title, "나");
}

// 리뷰 1: 마지막 창을 닫은 뒤에도 정리가 끝날 때까지 그리기가 이어지고, 그 뒤에는 멈춘다.
#[test]
fn painting_continues_for_cleanup_after_last_window_closes() {
    let mut state = UiState::default();
    assert!(!state.keep_painting(), "창이 없으면 그릴 필요 없음");

    state.apply(UiCommand::OpenPicker);
    assert!(state.keep_painting());
    state.close_picker();

    for frame in 0..CLEANUP_FRAMES {
        assert!(state.keep_painting(), "정리 프레임 {frame}번이 빠짐");
    }
    assert!(!state.keep_painting(), "정리가 끝나면 멈춰야 함");
}

#[test]
fn closing_one_of_two_windows_keeps_painting_without_cleanup_countdown() {
    let mut state = UiState::default();
    state.apply(UiCommand::OpenPicker);
    state.apply(fallback("알림"));
    assert!(state.keep_painting());
    state.close_picker();
    // 대체 창이 남아 있으므로 정리 횟수를 쓰지 않고 계속 그린다.
    for _ in 0..(CLEANUP_FRAMES as usize * 3) {
        assert!(state.keep_painting());
    }
    assert_eq!(state.fallbacks.len(), 1);
}

#[cfg(windows)]
mod windows_only {
    use std::path::Path;

    use pkm_tray::log::redact_path;
    use pkm_tray::shortcut::validate_name;
    use pkm_tray::single_instance::acquire_single_instance;

    // 리뷰 4: 바로가기 이름에 경로 구분자와 '..'이 있으면 거부한다.
    #[test]
    fn shortcut_name_rejects_paths() {
        for bad in [
            "",
            "   ",
            "..",
            "..\\밖",
            "a/b",
            "a\\b",
            "C:이름",
            "../x",
            "x..y",
            "이름?",
            "a|b",
            "줄\n바꿈",
        ] {
            assert!(validate_name(bad).is_err(), "받아들이면 안 됨: {bad:?}");
        }
    }

    #[test]
    fn shortcut_name_accepts_plain_names() {
        for good in ["PKM Sync 포커스 타이머 (시험)", "PKM Sync", "a.b", "이름-1"] {
            assert!(validate_name(good).is_ok(), "거부하면 안 됨: {good:?}");
        }
    }

    // 리뷰 2: 이미 있는 뮤텍스는 이름이 달라도 매번 빠짐없이 감지된다(마지막 오류를 호출 직후 읽는다).
    #[test]
    fn mutex_already_exists_is_detected_every_time() {
        let pid = std::process::id();
        for i in 0..200 {
            let name = format!("PKM-Sync-test-review-{pid}-{i}-{}", "가".repeat(i % 7));
            let first = acquire_single_instance(&name);
            assert!(first.is_some(), "처음 잡기 실패: {name}");
            assert!(
                acquire_single_instance(&name).is_none(),
                "이미 있는 뮤텍스를 놓침: {name}"
            );
            drop(first);
            assert!(
                acquire_single_instance(&name).is_some(),
                "놓은 뒤 다시 못 잡음: {name}"
            );
        }
    }

    // 리뷰 5: 로그에 계정 이름이 든 절대 경로가 남지 않는다.
    #[test]
    fn redact_path_replaces_known_roots() {
        let local = Path::new(r"C:\Users\someone\AppData\Local");
        let roaming = Path::new(r"C:\Users\someone\AppData\Roaming");
        let roots = [("%LOCALAPPDATA%", local), ("%APPDATA%", roaming)];

        let text = redact_path(
            Path::new(r"C:\Users\someone\AppData\Local\PKM Sync\logs\pkm-tray.log"),
            &roots,
        );
        assert_eq!(text, r"%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log");
        assert!(!text.contains("someone"));

        let text = redact_path(
            Path::new(r"C:\Users\someone\AppData\Roaming\Microsoft\a.lnk"),
            &roots,
        );
        assert_eq!(text, r"%APPDATA%\Microsoft\a.lnk");
    }

    #[test]
    fn redact_path_without_known_root_keeps_only_file_name() {
        let local = Path::new(r"C:\Users\someone\AppData\Local");
        let text = redact_path(
            Path::new(r"D:\다른\someone\폴더\pkm-tray.log"),
            &[("%LOCALAPPDATA%", local)],
        );
        assert_eq!(text, "pkm-tray.log");
    }
}
