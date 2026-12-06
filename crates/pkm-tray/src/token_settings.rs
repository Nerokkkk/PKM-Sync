//! Todoist 토큰 설정: 입력 저장과 연결 확인 문구. 윈도우와 무관한 순수 로직. (작업 카드 13 기준 5·6)
//! 입력 창(가린 입력, 버튼)은 윈도우 쪽 UI가 맡고, 여기서는 저장 경로와 문구만 다룬다.
//! 토큰 값은 오류·문구 어디에도 싣지 않는다.

use std::fmt;

use pkm_core::source::{SourceError, TaskSource};
use pkm_core::token::{TokenError, TokenStore};

/// 자격 증명 관리자에 토큰을 저장하는 항목 이름 (윈도우 자격 증명 관리자에 "PKM Sync"로 보인다).
pub const TOKEN_SERVICE: &str = "PKM Sync";
pub const TOKEN_ACCOUNT: &str = "todoist";

/// 토큰 저장소: 윈도우 자격 증명 관리자.
#[cfg(windows)]
pub fn credential_store() -> pkm_core::token::CredentialTokenStore {
    pkm_core::token::CredentialTokenStore::new(TOKEN_SERVICE, TOKEN_ACCOUNT)
}

/// 토큰 저장 오류. 입력한 값을 담지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenSaveError {
    /// 빈 입력 (공백만 포함).
    Empty,
    /// 토큰으로 쓸 수 없는 값 (가운데 공백 등).
    Invalid,
    /// 자격 증명 관리자 저장 실패.
    Store(String),
}

impl fmt::Display for TokenSaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("토큰을 입력해 주세요."),
            Self::Invalid => f.write_str("토큰에 공백이 들어 있습니다. 다시 붙여 넣어 주세요."),
            Self::Store(reason) => write!(f, "토큰을 저장하지 못했습니다: {reason}"),
        }
    }
}

impl std::error::Error for TokenSaveError {}

impl From<TokenError> for TokenSaveError {
    fn from(e: TokenError) -> Self {
        match e {
            TokenError::Invalid => Self::Invalid,
            TokenError::Backend(reason) => Self::Store(reason),
        }
    }
}

/// [저장]: 앞뒤 공백(붙여 넣을 때 딸려 오는 줄바꿈 포함)을 지우고 토큰 저장소에 저장한다.
/// 실패하면 저장소의 기존 토큰은 그대로다.
pub fn save_token(store: &dyn TokenStore, input: &str) -> Result<(), TokenSaveError> {
    let token = input.trim();
    if token.is_empty() {
        return Err(TokenSaveError::Empty);
    }
    store.set(token)?;
    Ok(())
}

/// [연결 확인] 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionCheck {
    /// 저장된 토큰이 없음.
    NoToken,
    /// 오늘 목록을 받았음 (할 일 수).
    Connected(usize),
    /// 실패.
    Failed(SourceError),
}

impl ConnectionCheck {
    /// 저장된 토큰으로 만든 소스에서 오늘 목록을 한 번 불러온 결과.
    pub fn from_today(result: Result<Vec<pkm_core::source::Task>, SourceError>) -> Self {
        match result {
            Ok(tasks) => Self::Connected(tasks.len()),
            Err(e) => Self::Failed(e),
        }
    }

    /// 화면에 보여 줄 문구.
    /// - 연결됨: "연결됨: 오늘 할 일 N개"
    /// - 토큰 오류(401): 토큰을 다시 입력하라는 안내
    /// - 재시도 가능(네트워크 등): 네트워크 오류 안내
    /// - 토큰 없음: 토큰을 먼저 저장하라는 안내
    ///
    /// 서버가 돌려준 오류 문구는 싣지 않는다(종류별 고정 문구만).
    pub fn message(&self) -> String {
        match self {
            Self::NoToken => "토큰이 없습니다. 토큰을 먼저 저장해 주세요.".into(),
            Self::Connected(n) => format!("연결됨: 오늘 할 일 {n}개"),
            Self::Failed(SourceError::Auth) => {
                "토큰 오류: 토큰이 올바르지 않거나 만료되었습니다. 토큰을 다시 입력해 주세요."
                    .into()
            }
            Self::Failed(SourceError::Retryable(_)) => {
                "네트워크 오류: Todoist에 연결하지 못했습니다. 잠시 뒤 다시 확인해 주세요.".into()
            }
            Self::Failed(_) => "연결 실패: 예상하지 못한 오류입니다. 로그를 확인해 주세요.".into(),
        }
    }
}

/// 저장된 토큰이 있으면 `make_source`로 소스를 만들어 오늘 목록을 한 번 불러온다.
pub fn check_connection<S: TaskSource>(
    store: &dyn TokenStore,
    make_source: impl FnOnce(&str) -> S,
) -> ConnectionCheck {
    match store.get() {
        Ok(Some(token)) => ConnectionCheck::from_today(make_source(token.expose()).today()),
        Ok(None) => ConnectionCheck::NoToken,
        // 저장소 오류 문구는 토큰을 담지 않지만 화면에는 종류만 보인다.
        Err(_) => ConnectionCheck::Failed(SourceError::Other("토큰 저장소 오류".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pkm_core::source::{Comment, Priority, Result as SrcResult, Task};
    use pkm_core::token::MemoryTokenStore;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    const FAKE: &str = "fake0token0SECRET0abc";

    // ---- 기준 5: 저장 경로 ----

    #[test]
    fn save_trims_and_stores_token() {
        let store = MemoryTokenStore::default();
        save_token(&store, &format!("  {FAKE}\r\n")).unwrap();
        assert_eq!(store.get().unwrap().unwrap().expose(), FAKE);
    }

    #[test]
    fn empty_input_is_rejected_and_keeps_existing_token() {
        let store = MemoryTokenStore::default();
        store.set(FAKE).unwrap();
        for input in ["", "   ", "\r\n\t"] {
            assert_eq!(
                save_token(&store, input),
                Err(TokenSaveError::Empty),
                "{input:?}"
            );
        }
        assert_eq!(store.get().unwrap().unwrap().expose(), FAKE);
    }

    #[test]
    fn invalid_input_is_rejected_and_keeps_existing_token() {
        let store = MemoryTokenStore::default();
        store.set(FAKE).unwrap();
        assert_eq!(
            save_token(&store, "fake SECRET with space"),
            Err(TokenSaveError::Invalid)
        );
        assert_eq!(store.get().unwrap().unwrap().expose(), FAKE);
    }

    #[test]
    fn save_errors_never_show_token() {
        let store = MemoryTokenStore::default();
        let err = save_token(&store, "fake SECRET with space").unwrap_err();
        let shown = format!("{err} / {err:?}");
        assert!(!shown.contains("SECRET"), "{shown}");
        for e in [
            TokenSaveError::Empty,
            TokenSaveError::Invalid,
            TokenSaveError::Store("자격 증명 관리자 오류".into()),
        ] {
            assert!(!e.to_string().trim().is_empty(), "{e:?}");
        }
    }

    // ---- 기준 6: 연결 확인 문구 ----

    fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            title: id.into(),
            project_id: "p".into(),
            priority: Priority::P2,
            due: None,
            planned_minutes: None,
        }
    }

    #[test]
    fn connected_message_counts_today_tasks() {
        let c = ConnectionCheck::from_today(Ok(vec![task("a"), task("b"), task("c")]));
        assert_eq!(c, ConnectionCheck::Connected(3));
        assert_eq!(c.message(), "연결됨: 오늘 할 일 3개");
        assert_eq!(
            ConnectionCheck::from_today(Ok(vec![])).message(),
            "연결됨: 오늘 할 일 0개"
        );
    }

    #[test]
    fn failure_messages_name_the_reason() {
        let auth = ConnectionCheck::from_today(Err(SourceError::Auth)).message();
        assert!(auth.contains("토큰"), "{auth}");
        let net =
            ConnectionCheck::from_today(Err(SourceError::Retryable("연결 실패".into()))).message();
        assert!(net.contains("네트워크"), "{net}");
        let other =
            ConnectionCheck::from_today(Err(SourceError::Other("응답 해석 실패".into()))).message();
        assert!(!other.trim().is_empty());
        assert!(!other.starts_with("연결됨"), "{other}");
        let none = ConnectionCheck::NoToken.message();
        assert!(none.contains("토큰"), "{none}");
        assert!(!none.starts_with("연결됨"));
    }

    struct OneShotSource {
        calls: Arc<AtomicUsize>,
        result: SrcResult<Vec<Task>>,
    }

    impl TaskSource for OneShotSource {
        fn today(&self) -> SrcResult<Vec<Task>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.result.clone()
        }
        fn overdue(&self) -> SrcResult<Vec<Task>> {
            unreachable!("연결 확인은 오늘 목록만 부른다")
        }
        fn add_comment(&self, _: &str, _: &str, _: &str) -> SrcResult<()> {
            unreachable!()
        }
        fn comments(&self, _: &str) -> SrcResult<Vec<Comment>> {
            unreachable!()
        }
        fn close_task(&self, _: &str) -> SrcResult<()> {
            unreachable!()
        }
    }

    #[test]
    fn check_connection_uses_stored_token_and_calls_today_once() {
        let store = MemoryTokenStore::default();
        store.set(FAKE).unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut seen = String::new();
        let result = check_connection(&store, |token| {
            seen = token.to_string();
            OneShotSource {
                calls: calls.clone(),
                result: Ok(vec![task("a"), task("b")]),
            }
        });
        assert_eq!(result, ConnectionCheck::Connected(2));
        assert_eq!(seen, FAKE);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn check_connection_without_token_does_not_call_source() {
        let store = MemoryTokenStore::default();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut made = false;
        let result = check_connection(&store, |_| {
            made = true;
            OneShotSource {
                calls: calls.clone(),
                result: Ok(vec![]),
            }
        });
        assert_eq!(result, ConnectionCheck::NoToken);
        assert!(!made);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
