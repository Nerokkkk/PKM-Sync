//! 작업 카드 9 테스트 2: API 토큰 저장소 (기준 6, 7의 토큰 부분).
//! 가짜(메모리) 구현으로 확인하고, 실제 자격 증명 관리자 테스트는 윈도우 전용 무시 테스트로 둔다.
//! 테스트 토큰은 가짜 문자열만 쓴다.

use pkm_core::token::{ApiToken, MemoryTokenStore, TokenError, TokenStore};

const FAKE_TOKEN: &str = "fake0token0SECRET0abc123";

// ---- 기준 6: 저장·읽기·삭제 ----

#[test]
fn memory_store_set_get_delete() {
    let store = MemoryTokenStore::default();
    assert_eq!(store.get().unwrap(), None);
    store.set(FAKE_TOKEN).unwrap();
    let got = store.get().unwrap().expect("저장한 토큰");
    assert_eq!(got.expose(), FAKE_TOKEN);
    store.delete().unwrap();
    assert_eq!(store.get().unwrap(), None);
    // 없어도 삭제는 성공
    store.delete().unwrap();
}

#[test]
fn set_overwrites_previous_token() {
    let store = MemoryTokenStore::default();
    store.set("fake0first").unwrap();
    store.set("fake0second").unwrap();
    assert_eq!(store.get().unwrap().unwrap().expose(), "fake0second");
}

#[test]
fn invalid_token_is_rejected_and_previous_kept() {
    let store = MemoryTokenStore::default();
    store.set(FAKE_TOKEN).unwrap();
    for bad in ["", "   ", "fake SECRET with space", "fake\nSECRET"] {
        assert_eq!(store.set(bad), Err(TokenError::Invalid), "{bad:?}");
    }
    assert_eq!(store.get().unwrap().unwrap().expose(), FAKE_TOKEN);
}

#[test]
fn store_is_usable_as_trait_object() {
    let store: Box<dyn TokenStore> = Box::new(MemoryTokenStore::default());
    store.set(FAKE_TOKEN).unwrap();
    assert!(store.get().unwrap().is_some());
}

// ---- 기준 7: Debug·오류 메시지에 토큰 없음 ----

#[test]
fn api_token_debug_hides_value() {
    let t = ApiToken::new(FAKE_TOKEN);
    assert_eq!(t.expose(), FAKE_TOKEN);
    let dbg = format!("{t:?}");
    assert!(!dbg.contains("SECRET"), "Debug에 토큰: {dbg}");
    let wrapped = format!("{:?}", Some(t));
    assert!(!wrapped.contains("SECRET"), "Debug에 토큰: {wrapped}");
}

#[test]
fn memory_store_debug_hides_value() {
    let store = MemoryTokenStore::default();
    store.set(FAKE_TOKEN).unwrap();
    let dbg = format!("{store:?}");
    assert!(!dbg.contains("SECRET"), "Debug에 토큰: {dbg}");
}

#[test]
fn token_errors_do_not_echo_input() {
    let store = MemoryTokenStore::default();
    let err = store.set("fake SECRET with space").unwrap_err();
    let shown = format!("{err} / {err:?}");
    assert!(!shown.contains("SECRET"), "오류에 토큰: {shown}");
    let backend = TokenError::Backend("자격 증명 관리자 오류".into());
    assert!(!format!("{backend}").is_empty());
}

// ---- 기준 6: 윈도우 자격 증명 관리자 (윈도우에서만, 수동 실행) ----

#[cfg(windows)]
#[test]
#[ignore = "실제 윈도우 자격 증명 관리자를 쓴다. cargo test -- --ignored로 수동 실행"]
fn credential_manager_round_trip() {
    use pkm_core::token::CredentialTokenStore;
    // 실행마다 다른 이름을 써서 실제 항목과 겹치지 않게 한다.
    let service = format!("pkm-sync-test-{}", std::process::id());
    let store = CredentialTokenStore::new(&service, "todoist");
    store.delete().unwrap();
    assert_eq!(store.get().unwrap(), None);
    store.set(FAKE_TOKEN).unwrap();
    assert_eq!(store.get().unwrap().unwrap().expose(), FAKE_TOKEN);
    let dbg = format!("{store:?}");
    assert!(!dbg.contains("SECRET"), "Debug에 토큰: {dbg}");
    store.delete().unwrap();
    assert_eq!(store.get().unwrap(), None);
}
