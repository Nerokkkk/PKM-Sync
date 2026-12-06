//! 작업 카드 13 회귀 테스트 (PR #15 리뷰 지적 3): 연결 확인 중 새 토큰을 저장하면,
//! 늦게 도착한 이전 확인 결과가 "토큰을 저장했습니다" 문구를 덮어쓰지 않는다.
//! 정한 동작: 입력 창 상태(token_form)에 요청 세대 번호를 두어 저장 뒤 도착한 이전 요청 결과는 버린다.

use pkm_core::source::SourceError;
use pkm_core::token::{MemoryTokenStore, TokenStore};
use pkm_tray::token_form::TokenForm;
use pkm_tray::token_settings::ConnectionCheck;

const SAVED: &str = "토큰을 저장했습니다.";

#[test]
fn stale_check_result_after_save_keeps_saved_message() {
    let store = MemoryTokenStore::default();
    store.set("fake0old0token").unwrap();
    let mut form = TokenForm::default();

    // 1) 연결 확인 요청 (이전 토큰으로)
    assert!(form.begin_check());
    // 2) 확인이 끝나기 전에 새 토큰을 저장
    form.input = "fake0new0token".into();
    assert!(form.save(&store));
    assert_eq!(form.result.as_deref(), Some(SAVED));
    // 3) 이전 요청의 결과가 늦게 도착 (이전 토큰이라 401)
    form.finish_check(&ConnectionCheck::Failed(SourceError::Auth));

    assert_eq!(
        form.result.as_deref(),
        Some(SAVED),
        "이전 확인 결과가 저장 문구를 덮어씀"
    );
    assert!(!form.checking, "끝난 요청인데 확인 중으로 남음");
    assert_eq!(store.get().unwrap().unwrap().expose(), "fake0new0token");
}

#[test]
fn stale_success_after_save_is_also_discarded() {
    let store = MemoryTokenStore::default();
    let mut form = TokenForm::default();
    assert!(form.begin_check());
    form.input = "fake0new0token".into();
    assert!(form.save(&store));
    form.finish_check(&ConnectionCheck::Connected(7));
    assert_eq!(form.result.as_deref(), Some(SAVED));
}

#[test]
fn new_check_after_save_shows_its_result() {
    let store = MemoryTokenStore::default();
    let mut form = TokenForm::default();
    assert!(form.begin_check());
    form.input = "fake0new0token".into();
    assert!(form.save(&store));
    // 이전 요청 결과는 버린다.
    form.finish_check(&ConnectionCheck::Failed(SourceError::Auth));
    // 새 토큰으로 다시 확인하면 그 결과는 보인다.
    assert!(form.begin_check());
    form.finish_check(&ConnectionCheck::Connected(2));
    assert_eq!(form.result.as_deref(), Some("연결됨: 오늘 할 일 2개"));
}

#[test]
fn check_without_save_in_between_shows_result() {
    // 회귀 방지: 저장이 끼지 않았으면 결과를 그대로 보여 준다.
    let mut form = TokenForm::default();
    assert!(form.begin_check());
    form.finish_check(&ConnectionCheck::Connected(3));
    assert_eq!(form.result.as_deref(), Some("연결됨: 오늘 할 일 3개"));
    assert!(!form.checking);
}

#[test]
fn failed_save_does_not_discard_running_check() {
    // 저장이 실패하면(빈 입력) 토큰은 바뀌지 않았으므로 진행 중 확인 결과는 유효하다.
    let store = MemoryTokenStore::default();
    let mut form = TokenForm::default();
    assert!(form.begin_check());
    form.input = "   ".into();
    assert!(!form.save(&store));
    form.finish_check(&ConnectionCheck::Connected(4));
    assert_eq!(form.result.as_deref(), Some("연결됨: 오늘 할 일 4개"));
}
