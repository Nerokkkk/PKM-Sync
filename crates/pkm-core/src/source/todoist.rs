//! Todoist API v1 클라이언트. (작업 카드 3, TRD 5장)

use std::fmt;

use super::{Comment, Result, Task, TaskSource};

/// Todoist 클라이언트. 토큰은 오류·`Debug`·로그에 나오지 않아야 한다.
pub struct TodoistClient {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    token: String,
    base_url: String,
}

impl TodoistClient {
    /// 기본 주소.
    pub const DEFAULT_BASE_URL: &'static str = "https://api.todoist.com";

    /// 기본 주소로 만든다.
    pub fn new(_token: impl Into<String>) -> Self {
        todo!("구현: 개발자")
    }

    /// 주소를 바꿔 만든다 (테스트의 가짜 서버 등). 끝의 `/` 없이 준다.
    pub fn with_base_url(_token: impl Into<String>, _base_url: impl Into<String>) -> Self {
        todo!("구현: 개발자")
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }
}

impl fmt::Debug for TodoistClient {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

impl TaskSource for TodoistClient {
    fn today(&self) -> Result<Vec<Task>> {
        todo!("구현: 개발자")
    }

    fn overdue(&self) -> Result<Vec<Task>> {
        todo!("구현: 개발자")
    }

    fn add_comment(&self, _task_id: &str, _content: &str, _request_id: &str) -> Result<()> {
        todo!("구현: 개발자")
    }

    fn comments(&self, _task_id: &str) -> Result<Vec<Comment>> {
        todo!("구현: 개발자")
    }

    fn close_task(&self, _task_id: &str) -> Result<()> {
        todo!("구현: 개발자")
    }
}
