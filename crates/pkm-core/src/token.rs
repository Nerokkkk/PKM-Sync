//! Todoist API 토큰 저장소. (작업 카드 9, TRD 9장: 설정 파일에 쓰지 않고 자격 증명 관리자에 저장)
//! 토큰은 `Debug` 출력과 오류 메시지에 나오지 않는다.

use std::fmt;

/// API 토큰. `Debug`는 값을 가린다.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiToken(String);

impl ApiToken {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// 실제 값 (HTTP 헤더 등에만 쓴다).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiToken(***)")
    }
}

/// 토큰 저장소 오류. 토큰 값을 담지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenError {
    /// 빈 값이나 공백이 든 값 등 토큰으로 쓸 수 없음.
    Invalid,
    /// 저장소(자격 증명 관리자 등) 오류.
    Backend(String),
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("토큰으로 쓸 수 없는 값 (비었거나 공백이 들어 있음)"),
            Self::Backend(message) => write!(f, "토큰 저장소 오류: {message}"),
        }
    }
}

impl std::error::Error for TokenError {}

/// 토큰으로 쓸 수 있는 값인지: 비어 있지 않고 공백(줄바꿈 포함)이 없어야 한다. 오류에 입력을 싣지 않는다.
fn validate(token: &str) -> Result<(), TokenError> {
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return Err(TokenError::Invalid);
    }
    Ok(())
}

/// 토큰 저장·읽기·삭제.
pub trait TokenStore {
    fn get(&self) -> Result<Option<ApiToken>, TokenError>;
    fn set(&self, token: &str) -> Result<(), TokenError>;
    /// 없어도 성공.
    fn delete(&self) -> Result<(), TokenError>;
}

/// 메모리 구현 (테스트·가짜용). `Debug`는 값을 가린다.
#[derive(Default)]
pub struct MemoryTokenStore {
    slot: std::sync::Mutex<Option<String>>,
}

impl MemoryTokenStore {
    fn slot(&self) -> Result<std::sync::MutexGuard<'_, Option<String>>, TokenError> {
        self.slot
            .lock()
            .map_err(|_| TokenError::Backend("메모리 저장소 잠금 실패".into()))
    }
}

impl fmt::Debug for MemoryTokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let has_token = self.slot().map(|slot| slot.is_some()).unwrap_or(false);
        f.debug_struct("MemoryTokenStore")
            .field("has_token", &has_token)
            .finish()
    }
}

impl TokenStore for MemoryTokenStore {
    fn get(&self) -> Result<Option<ApiToken>, TokenError> {
        Ok(self.slot()?.clone().map(ApiToken::new))
    }
    fn set(&self, token: &str) -> Result<(), TokenError> {
        validate(token)?;
        *self.slot()? = Some(token.to_string());
        Ok(())
    }
    fn delete(&self) -> Result<(), TokenError> {
        *self.slot()? = None;
        Ok(())
    }
}

/// 윈도우 자격 증명 관리자 구현.
#[cfg(windows)]
pub struct CredentialTokenStore {
    service: String,
    account: String,
}

#[cfg(windows)]
impl CredentialTokenStore {
    pub fn new(service: &str, account: &str) -> Self {
        Self {
            service: service.into(),
            account: account.into(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, TokenError> {
        keyring::Entry::new(&self.service, &self.account).map_err(backend_error)
    }
}

/// 자격 증명 관리자 오류를 토큰 값 없이 옮긴다. 라이브러리 오류의 `Display`만 쓴다(`Debug`는 바이트를 담을 수 있다).
#[cfg(windows)]
fn backend_error(error: keyring::Error) -> TokenError {
    TokenError::Backend(format!("자격 증명 관리자: {error}"))
}

/// 서비스·계정 이름만 보여 준다. 저장된 값은 읽지 않는다.
#[cfg(windows)]
impl fmt::Debug for CredentialTokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialTokenStore")
            .field("service", &self.service)
            .field("account", &self.account)
            .finish()
    }
}

#[cfg(windows)]
impl TokenStore for CredentialTokenStore {
    fn get(&self) -> Result<Option<ApiToken>, TokenError> {
        match self.entry()?.get_password() {
            Ok(token) => Ok(Some(ApiToken::new(token))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(backend_error(e)),
        }
    }
    fn set(&self, token: &str) -> Result<(), TokenError> {
        validate(token)?;
        self.entry()?.set_password(token).map_err(backend_error)
    }
    fn delete(&self) -> Result<(), TokenError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(backend_error(e)),
        }
    }
}
