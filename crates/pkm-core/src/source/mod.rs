//! 할 일 출처 추상화와 공통 타입. (작업 카드 3, SDD 6장)

use std::fmt;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};

pub mod todoist;

/// 할 일 출처 오류. 호출자가 종류로 처리 방식을 고른다 (SDD 10장).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    /// 401: 토큰 재입력 필요.
    Auth,
    /// 404: 할 일 등이 없음.
    NotFound,
    /// 429·5xx·연결 실패: 나중에 다시 시도할 수 있음. 재시도는 호출자 몫.
    Retryable(String),
    /// 그 밖의 오류 (응답 해석 실패, 다른 상태 코드 등).
    Other(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auth => write!(f, "인증 실패 (401): 토큰을 다시 입력해야 합니다"),
            Self::NotFound => write!(f, "찾을 수 없음 (404)"),
            Self::Retryable(msg) => write!(f, "일시적 오류, 다시 시도할 수 있음: {msg}"),
            Self::Other(msg) => write!(f, "오류: {msg}"),
        }
    }
}

impl std::error::Error for SourceError {}

pub type Result<T> = std::result::Result<T, SourceError>;

/// 중요도. API 값 4 = P1(가장 높음) … 1 = P4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    P1,
    P2,
    P3,
    P4,
}

/// 예정 시각. Todoist v1은 시각을 `due.date` 한 필드에 담는다:
/// `YYYY-MM-DDTHH:MM:SS`(떠 있는 시각, 시간대 없음) 또는 `...Z`(고정 시간대, UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueTime {
    /// 시간대 없는 시각 (사용자 로컬 시각으로 해석).
    Floating(NaiveDateTime),
    /// 고정 시간대 시각 (UTC로 보관).
    Fixed(DateTime<Utc>),
}

/// 할 일 예정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    /// 예정일 (회차). 시각이 있으면 그 날짜 부분.
    pub date: NaiveDate,
    /// 예정 시각. 날짜만 있으면 `None`.
    pub time: Option<DueTime>,
    pub is_recurring: bool,
}

/// 할 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// 이번 카드는 프로젝트 이름 대신 id만 담는다.
    pub project_id: String,
    pub priority: Priority,
    pub due: Option<Due>,
    pub planned_minutes: Option<u32>,
}

/// 할 일 댓글.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub content: String,
    /// 작성 시각. API가 null을 줄 수 있다.
    pub posted_at: Option<DateTime<Utc>>,
}

/// 할 일 출처.
pub trait TaskSource: Send + Sync {
    fn today(&self) -> Result<Vec<Task>>;
    fn overdue(&self) -> Result<Vec<Task>>;
    /// request_id: 재시도 때 같은 값. `X-Request-Id` 헤더로 보낸다.
    fn add_comment(&self, task_id: &str, content: &str, request_id: &str) -> Result<()>;
    fn comments(&self, task_id: &str) -> Result<Vec<Comment>>;
    fn close_task(&self, task_id: &str) -> Result<()>;
}
