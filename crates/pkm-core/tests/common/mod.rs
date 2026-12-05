//! outbox 통합 테스트 공통 준비: 가짜 TaskSource, 임시 DB, 행 읽기. (작업 카드 4)
#![allow(dead_code)] // 테스트 파일마다 쓰는 도우미가 다르다.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Duration, TimeZone, Utc};
use pkm_core::clock::FakeClock;
use pkm_core::outbox::process_due;
use pkm_core::source::{Comment, Result as SrcResult, SourceError, Task, TaskSource};
use pkm_core::store::Store;
use rusqlite::params;
use tempfile::TempDir;

// ---- 가짜 TaskSource ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    AddComment {
        task_id: String,
        content: String,
        request_id: String,
    },
    Comments(String),
    Close(String),
}

/// 호출을 기록하고, 미리 넣어 둔 결과를 차례로 돌려준다. 큐가 비면 성공(댓글 목록은 빈 목록).
#[derive(Default)]
pub struct FakeSource {
    calls: Mutex<Vec<Call>>,
    add: Mutex<VecDeque<SrcResult<()>>>,
    close: Mutex<VecDeque<SrcResult<()>>>,
    comments: Mutex<VecDeque<SrcResult<Vec<Comment>>>>,
}

impl FakeSource {
    pub fn push_add(&self, r: SrcResult<()>) {
        self.add.lock().unwrap().push_back(r);
    }
    pub fn push_close(&self, r: SrcResult<()>) {
        self.close.lock().unwrap().push_back(r);
    }
    pub fn push_comments(&self, r: SrcResult<Vec<Comment>>) {
        self.comments.lock().unwrap().push_back(r);
    }
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
    pub fn add_calls(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| matches!(c, Call::AddComment { .. }))
            .count()
    }
    pub fn close_calls(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| matches!(c, Call::Close(_)))
            .count()
    }
    pub fn comments_calls(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| matches!(c, Call::Comments(_)))
            .count()
    }
}

impl TaskSource for FakeSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        unreachable!("outbox는 목록을 읽지 않는다")
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
        unreachable!("outbox는 목록을 읽지 않는다")
    }
    fn add_comment(&self, task_id: &str, content: &str, request_id: &str) -> SrcResult<()> {
        self.calls.lock().unwrap().push(Call::AddComment {
            task_id: task_id.into(),
            content: content.into(),
            request_id: request_id.into(),
        });
        self.add.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
    fn comments(&self, task_id: &str) -> SrcResult<Vec<Comment>> {
        self.calls
            .lock()
            .unwrap()
            .push(Call::Comments(task_id.into()));
        self.comments
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(vec![]))
    }
    fn close_task(&self, task_id: &str) -> SrcResult<()> {
        self.calls.lock().unwrap().push(Call::Close(task_id.into()));
        self.close.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
}

// ---- 공통 준비 ----

pub fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 10, 0, 0).unwrap()
}

pub fn mins(n: i64) -> Duration {
    Duration::minutes(n)
}

pub struct Fixture {
    pub _dir: TempDir,
    pub store: Store,
    pub clock: FakeClock,
}

pub fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("임시 디렉터리");
    let path: PathBuf = dir.path().join("pkm.db");
    let store = Store::open(&path).unwrap();
    Fixture {
        _dir: dir,
        store,
        clock: FakeClock::new(t0()),
    }
}

/// 확정된 세션 1행을 넣고 id를 돌려준다 (outbox.session_id 외래 키용).
pub fn confirmed_session(store: &Store, task_id: &str) -> i64 {
    store
        .conn()
        .execute(
            "INSERT INTO sessions (source, task_id, task_title, project_name, planned_minutes,
                 due_date, is_recurring, started_at, ended_at, status,
                 computed_seconds, confirmed_minutes, completed_task)
             VALUES ('todoist', ?1, '제목', '프로젝트', NULL, NULL, 0,
                 '2026-12-05T09:00:00Z', '2026-12-05T09:30:00Z', 'confirmed', 1800, 30, 0)",
            params![task_id],
        )
        .unwrap();
    store.conn().last_insert_rowid()
}

#[derive(Debug)]
pub struct Row {
    pub session_id: i64,
    pub kind: String,
    pub request_id: String,
    pub created_at: DateTime<Utc>,
    pub attempts: i64,
    pub next_try_at: DateTime<Utc>,
    pub last_error: Option<String>,
}

pub fn parse_time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .unwrap_or_else(|e| panic!("RFC 3339 시각이 아님: {s} ({e})"))
        .with_timezone(&Utc)
}

pub fn rows(store: &Store) -> Vec<Row> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT session_id, kind, request_id, created_at, attempts, next_try_at, last_error
             FROM outbox ORDER BY id",
        )
        .unwrap();
    let it = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })
        .unwrap();
    it.map(|r| {
        let (session_id, kind, request_id, created_at, attempts, next_try_at, last_error) =
            r.unwrap();
        Row {
            session_id,
            kind,
            request_id,
            created_at: parse_time(&created_at),
            attempts,
            next_try_at: parse_time(&next_try_at),
            last_error,
        }
    })
    .collect()
}

pub fn comment_row(store: &Store) -> Row {
    rows(store)
        .into_iter()
        .find(|r| r.kind == "comment")
        .expect("comment 행")
}

pub fn retryable() -> SourceError {
    SourceError::Retryable("HTTP 503".into())
}

pub fn comment(content: &str, posted_at: Option<DateTime<Utc>>) -> Comment {
    Comment {
        content: content.into(),
        posted_at,
    }
}

/// 첫 시도를 재시도 가능 오류로 실패시켜 attempts=1로 만든 뒤, 재시도 시각을 돌려준다.
pub fn fail_once(f: &mut Fixture, src: &FakeSource) -> DateTime<Utc> {
    src.push_add(Err(retryable()));
    process_due(&mut f.store, src, t0()).unwrap();
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    r.next_try_at
}
