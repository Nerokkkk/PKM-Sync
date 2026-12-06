//! 작업 카드 13 추가 테스트: 토큰 입력 창의 상태(TokenForm)와 창 열기 명령. 가짜 저장소만 쓴다.

use pkm_core::source::SourceError;
use pkm_core::token::{MemoryTokenStore, TokenStore};
use pkm_tray::token_form::TokenForm;
use pkm_tray::token_settings::ConnectionCheck;
use pkm_tray::ui_state::{Applied, UiCommand, UiState};

const FAKE: &str = "fake0token0SECRET0xyz";

#[test]
fn save_success_clears_input_and_stores_trimmed_token() {
    let store = MemoryTokenStore::default();
    let mut form = TokenForm {
        input: format!("  {FAKE}\n"),
        ..Default::default()
    };
    assert!(form.save(&store));
    assert!(
        form.input.is_empty(),
        "저장 뒤 입력란에 토큰이 남지 않아야 함"
    );
    assert_eq!(store.get().unwrap().unwrap().expose(), FAKE);
    let shown = form.result.unwrap();
    assert!(!shown.contains("SECRET"), "{shown}");
}

#[test]
fn save_failure_keeps_input_and_never_shows_token() {
    let store = MemoryTokenStore::default();
    let mut form = TokenForm {
        input: "fake SECRET with space".into(),
        ..Default::default()
    };
    assert!(!form.save(&store));
    assert_eq!(form.input, "fake SECRET with space");
    assert!(store.get().unwrap().is_none());
    let shown = form.result.unwrap();
    assert!(!shown.contains("SECRET"), "{shown}");
}

#[test]
fn empty_input_shows_guidance() {
    let store = MemoryTokenStore::default();
    let mut form = TokenForm::default();
    assert!(!form.save(&store));
    assert!(form.result.unwrap().contains("입력"));
}

#[test]
fn only_one_check_runs_at_a_time() {
    let mut form = TokenForm::default();
    assert!(form.begin_check());
    assert!(form.checking);
    assert!(!form.begin_check(), "확인 중에는 다시 시작하지 않음");
    form.finish_check(&ConnectionCheck::Connected(4));
    assert!(!form.checking);
    assert_eq!(form.result.as_deref(), Some("연결됨: 오늘 할 일 4개"));
    assert!(form.begin_check());
}

#[test]
fn failed_check_shows_reason_and_allows_retry() {
    let mut form = TokenForm::default();
    form.begin_check();
    form.finish_check(&ConnectionCheck::Failed(SourceError::Auth));
    assert!(form.result.clone().unwrap().contains("토큰"));
    assert!(form.begin_check());
}

#[test]
fn token_window_command_opens_then_focuses_and_keeps_root_painting() {
    let mut state = UiState::default();
    assert_eq!(
        state.apply(UiCommand::OpenTokenSettings),
        Applied::TokenSettingsOpened
    );
    assert!(state.token_open && !state.focus_token);
    assert!(state.has_windows());
    assert!(state.keep_painting());
    assert_eq!(
        state.apply(UiCommand::OpenTokenSettings),
        Applied::TokenSettingsFocused
    );
    assert!(state.focus_token);
    state.close_token();
    assert!(!state.token_open && !state.has_windows());
}
