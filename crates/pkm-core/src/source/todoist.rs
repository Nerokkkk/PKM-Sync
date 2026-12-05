//! Todoist API v1 클라이언트. (작업 카드 3, TRD 5장)
//! 공식 문서: https://developer.todoist.com/api/v1/
//! 재시도·백오프는 하지 않는다. 오류 종류만 구별해 호출자(outbox 등)에게 돌려준다.

use std::fmt;
use std::time::Duration;

use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveDateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Deserialize;

use super::{Comment, Due, DueTime, Priority, Result, SourceError, Task, TaskSource};

/// 요청 하나의 전체 제한 시간. 응답이 없을 때 호출자가 영원히 멈추지 않게 한다.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// 쪽을 잘못 돌려주는 서버에 갇히지 않도록 하는 쪽 수 상한.
const MAX_PAGES: usize = 1000;

/// Todoist 클라이언트. 토큰은 오류·`Debug`·로그에 나오지 않아야 한다.
pub struct TodoistClient {
    token: String,
    base_url: String,
    agent: ureq::Agent,
    /// 고정 시각 할 일의 날짜를 정할 로컬 시간대. `None`이면 시스템 로컬 시간대(`chrono::Local`).
    local_offset: Option<FixedOffset>,
}

impl TodoistClient {
    /// 기본 주소.
    pub const DEFAULT_BASE_URL: &'static str = "https://api.todoist.com";

    /// 기본 주소로 만든다.
    pub fn new(token: impl Into<String>) -> Self {
        Self::with_base_url(token, Self::DEFAULT_BASE_URL)
    }

    /// 주소를 바꿔 만든다 (테스트의 가짜 서버 등). 끝의 `/` 없이 준다.
    pub fn with_base_url(token: impl Into<String>, base_url: impl Into<String>) -> Self {
        // 4xx·5xx도 응답으로 받아 상태 코드를 직접 분류한다.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build()
            .into();
        Self {
            token: token.into(),
            base_url: base_url.into(),
            agent,
            local_offset: None,
        }
    }

    /// 고정 시각 할 일의 `Due.date`를 정할 로컬 시간대를 주입한다 (테스트 등).
    /// 주입하지 않으면 시스템 로컬 시간대(`chrono::Local`)를 쓴다.
    /// `DueTime::Fixed` 값(UTC 순간) 자체는 바뀌지 않고 날짜만 이 시간대 기준이 된다.
    pub fn with_local_offset(mut self, offset: FixedOffset) -> Self {
        self.local_offset = Some(offset);
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// 쪽 단위 목록(`results`, `next_cursor`)을 끝까지 받아 합친다.
    fn get_all<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<T>> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut req = self
                .agent
                .get(self.url(path))
                .header("Authorization", self.bearer());
            for (key, value) in query {
                req = req.query(*key, *value);
            }
            if let Some(c) = &cursor {
                req = req.query("cursor", c);
            }
            let mut resp = check_status(req.call().map_err(transport_error)?)?;
            // 본문 읽기 중의 연결 끊김·시간 초과는 다시 시도할 수 있으므로 해석과 분리해서 읽는다.
            let bytes = resp.body_mut().read_to_vec().map_err(transport_error)?;
            let page: Page<T> = serde_json::from_slice(&bytes)
                .map_err(|e| SourceError::Other(format!("응답 해석 실패: {e}")))?;
            all.extend(page.results);
            // 문서는 마지막 쪽을 null로 표시한다. 키가 없거나 빈 문자열도 끝으로 본다.
            match page.next_cursor.filter(|c| !c.is_empty()) {
                Some(next) => cursor = Some(next),
                None => return Ok(all),
            }
        }
        Err(SourceError::Other("쪽 수가 너무 많아 중단".into()))
    }

    fn tasks(&self, filter: &str) -> Result<Vec<Task>> {
        self.get_all::<ApiTask>("/api/v1/tasks/filter", &[("query", filter)])?
            .into_iter()
            .map(|t| t.into_task(self.local_offset))
            .collect()
    }
}

impl fmt::Debug for TodoistClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 토큰은 찍지 않는다.
        f.debug_struct("TodoistClient")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl TaskSource for TodoistClient {
    fn today(&self) -> Result<Vec<Task>> {
        self.tasks("today")
    }

    fn overdue(&self) -> Result<Vec<Task>> {
        self.tasks("overdue")
    }

    fn add_comment(&self, task_id: &str, content: &str, request_id: &str) -> Result<()> {
        // 공식 문서는 X-Request-Id를 규정하지 않고 서버는 무시한다. 중복 방지는 outbox 몫이다.
        let resp = self
            .agent
            .post(self.url("/api/v1/comments"))
            .header("Authorization", self.bearer())
            .header("X-Request-Id", request_id)
            .send_json(serde_json::json!({ "task_id": task_id, "content": content }))
            .map_err(transport_error)?;
        check_status(resp).map(drop)
    }

    fn comments(&self, task_id: &str) -> Result<Vec<Comment>> {
        self.get_all::<ApiComment>("/api/v1/comments", &[("task_id", task_id)])?
            .into_iter()
            .map(Comment::try_from)
            .collect()
    }

    fn close_task(&self, task_id: &str) -> Result<()> {
        // 경로에 들어가므로 id가 경로를 바꾸지 못하게 막는다.
        if task_id.is_empty()
            || !task_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(SourceError::Other("잘못된 할 일 id".into()));
        }
        let resp = self
            .agent
            .post(self.url(&format!("/api/v1/tasks/{task_id}/close")))
            .header("Authorization", self.bearer())
            .send_empty()
            .map_err(transport_error)?;
        check_status(resp).map(drop)
    }
}

/// 연결 실패·본문 읽기 중 끊김·시간 초과 등 전송 오류는 다시 시도할 수 있다.
/// 요청을 만들지 못했거나 본문이 제한 크기를 넘은 경우는 같은 요청을 되풀이해도 소용없다.
fn transport_error(e: ureq::Error) -> SourceError {
    match e {
        ureq::Error::BadUri(_) | ureq::Error::Http(_) | ureq::Error::Json(_) => {
            SourceError::Other(format!("요청 만들기 실패: {e}"))
        }
        ureq::Error::BodyExceedsLimit(_) => SourceError::Other(format!("응답이 너무 큼: {e}")),
        _ => SourceError::Retryable(format!("연결 실패: {e}")),
    }
}

/// 상태 코드를 오류 종류로 나눈다. 본문은 오류 메시지에 넣지 않는다.
fn check_status(
    resp: ureq::http::Response<ureq::Body>,
) -> Result<ureq::http::Response<ureq::Body>> {
    let status = resp.status().as_u16();
    match status {
        200..=299 => Ok(resp),
        401 => Err(SourceError::Auth),
        404 => Err(SourceError::NotFound),
        429 | 500..=599 => Err(SourceError::Retryable(format!("HTTP {status}"))),
        _ => Err(SourceError::Other(format!("HTTP {status}"))),
    }
}

#[derive(Deserialize)]
struct Page<T> {
    results: Vec<T>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct ApiTask {
    id: String,
    content: String,
    project_id: String,
    priority: u8,
    #[serde(default)]
    due: Option<ApiDue>,
    #[serde(default)]
    duration: Option<ApiDuration>,
}

#[derive(Deserialize)]
struct ApiDue {
    /// `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SS`(떠 있는 시각) 또는 `...Z`(고정 시각).
    date: String,
    #[serde(default)]
    is_recurring: bool,
}

#[derive(Deserialize)]
struct ApiDuration {
    amount: u32,
    unit: String,
}

#[derive(Deserialize)]
struct ApiComment {
    content: String,
    #[serde(default)]
    posted_at: Option<String>,
}

fn parse_error(what: &str) -> SourceError {
    SourceError::Other(format!("응답 해석 실패: {what}"))
}

impl ApiTask {
    fn into_task(self, local: Option<FixedOffset>) -> Result<Task> {
        let t = self;
        let priority = match t.priority {
            4 => Priority::P1,
            3 => Priority::P2,
            2 => Priority::P3,
            1 => Priority::P4,
            _ => return Err(parse_error("priority 범위")),
        };
        // 분은 그대로, 일은 ×1440. 알 수 없는 단위는 계획 시간 없음으로 둔다.
        let planned_minutes = t.duration.and_then(|d| match d.unit.as_str() {
            "minute" => Some(d.amount),
            "day" => d.amount.checked_mul(1440),
            _ => None,
        });
        Ok(Task {
            id: t.id,
            title: t.content,
            project_id: t.project_id,
            priority,
            due: t.due.map(|d| d.into_due(local)).transpose()?,
            planned_minutes,
        })
    }
}

impl ApiDue {
    /// 고정 시각이면 `date`를 `local`(없으면 시스템 로컬) 시간대의 날짜로 바꾼다.
    fn into_due(self, local: Option<FixedOffset>) -> Result<Due> {
        let d = self;
        let bad = || parse_error("due.date 형식");
        let (date, time) = if let Some((day, _)) = d.date.split_once(['T', 't']) {
            let mut date = NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| bad())?;
            // 오프셋(Z, z, +09:00 등)이 붙은 RFC 3339면 고정 시각, 아니면 떠 있는 시각이다.
            let time = match DateTime::parse_from_rfc3339(&d.date) {
                Ok(fixed) => {
                    let instant = fixed.with_timezone(&Utc);
                    date = match local {
                        Some(offset) => instant.with_timezone(&offset).date_naive(),
                        None => instant.with_timezone(&Local).date_naive(),
                    };
                    DueTime::Fixed(instant)
                }
                Err(_) => {
                    let naive = NaiveDateTime::parse_from_str(&d.date, "%Y-%m-%dT%H:%M:%S%.f")
                        .map_err(|_| bad())?;
                    DueTime::Floating(naive)
                }
            };
            (date, Some(time))
        } else {
            let date = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").map_err(|_| bad())?;
            (date, None)
        };
        Ok(Due {
            date,
            time,
            is_recurring: d.is_recurring,
        })
    }
}

impl TryFrom<ApiComment> for Comment {
    type Error = SourceError;

    fn try_from(c: ApiComment) -> Result<Self> {
        let posted_at = c
            .posted_at
            .map(|s| {
                DateTime::parse_from_rfc3339(&s)
                    .map(|t| t.with_timezone(&Utc))
                    .map_err(|_| parse_error("posted_at 형식"))
            })
            .transpose()?;
        Ok(Comment {
            content: c.content,
            posted_at,
        })
    }
}
