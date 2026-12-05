//! Todoist API 토큰 저장소. (작업 카드 9, TRD 9장: 설정 파일에 쓰지 않고 자격 증명 관리자에 저장)
//! 토큰은 `Debug` 출력과 오류 메시지에 나오지 않는다.

use std::fmt;

/// API 토큰. `Debug`는 값을 가린다.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiToken(String);

impl ApiToken {
    pub fn new(_token: impl Into<String>) -> Self {
        todo!("구현: 개발자")
    }

    /// 실제 값 (HTTP 헤더 등에만 쓴다).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiToken {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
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
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

impl std::error::Error for TokenError {}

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
    #[allow(dead_code)] // 구현 시 이 줄 제거
    slot: std::sync::Mutex<Option<String>>,
}

impl fmt::Debug for MemoryTokenStore {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

impl TokenStore for MemoryTokenStore {
    fn get(&self) -> Result<Option<ApiToken>, TokenError> {
        todo!("구현: 개발자")
    }
    fn set(&self, _token: &str) -> Result<(), TokenError> {
        todo!("구현: 개발자")
    }
    fn delete(&self) -> Result<(), TokenError> {
        todo!("구현: 개발자")
    }
}

/// 윈도우 자격 증명 관리자 구현.
#[cfg(windows)]
pub struct CredentialTokenStore {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    service: String,
    #[allow(dead_code)] // 구현 시 이 줄 제거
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
}

#[cfg(windows)]
impl fmt::Debug for CredentialTokenStore {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

#[cfg(windows)]
impl TokenStore for CredentialTokenStore {
    fn get(&self) -> Result<Option<ApiToken>, TokenError> {
        todo!("구현: 개발자")
    }
    fn set(&self, _token: &str) -> Result<(), TokenError> {
        todo!("구현: 개발자")
    }
    fn delete(&self) -> Result<(), TokenError> {
        todo!("구현: 개발자")
    }
}
