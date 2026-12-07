//! 전송 대기열(outbox): 실제 작업시간 댓글과 완료 처리를 유실·중복 없이 보낸다.
//! (작업 카드 4, SDD 5장·7-3·10장, TRD 5장)
//! 시각은 RFC 3339(UTC, 초 단위, `Z`) 문자열로 저장한다. 형식이 하나라서 SQL 문자열 비교가 시각 비교와 같다.

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::clock::Clock;
use crate::source::{SourceError, TaskSource};
use crate::store::Store;

/// 재시도 때 같은 내용 댓글을 찾는 범위. 행 생성 시각보다 이만큼 이전까지 본다.
/// PC 시계와 Todoist 서버 시계의 차이를 흡수한다.
const DUPLICATE_WINDOW: Duration = Duration::minutes(5);

/// 재시도 간격 상한.
const MAX_BACKOFF_MINUTES: i64 = 30;

/// `process_due` 한 회차의 결과.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProcessReport {
    /// 성공해 지운 행 수 (중복 확인으로 성공 처리한 행 포함).
    pub sent: usize,
    /// 404로 포기해 행을 모두 지운 세션 id.
    pub gave_up_sessions: Vec<i64>,
    /// 401로 회차를 멈췄으면 true ("인증 필요").
    pub auth_required: bool,
    /// 실패해 다음 시도로 미룬 행 수.
    pub retry_later: usize,
}

/// `outbox.payload`(JSON). 행만으로 보낼 수 있게 할 일 id와 댓글 내용을 담는다.
#[derive(Serialize, Deserialize)]
struct Payload {
    task_id: String,
    #[serde(default)]
    content: String,
}

fn time_text(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn payload_json(task_id: &str, content: &str) -> String {
    serde_json::to_string(&Payload {
        task_id: task_id.into(),
        content: content.into(),
    })
    // 문자열 두 개짜리 구조체의 직렬화는 실패하지 않는다.
    .unwrap_or_else(|_| String::from("{}"))
}

/// 세션 확정 시 한 트랜잭션으로 `comment` 행(과 `complete`면 `close_task` 행)을 넣는다.
/// `created_at`과 `next_try_at`은 `clock.now()`.
pub fn enqueue(
    store: &mut Store,
    clock: &dyn Clock,
    session_id: i64,
    task_id: &str,
    minutes: u32,
    complete: bool,
) -> rusqlite::Result<()> {
    let now = clock.now();
    let tx = store.conn_mut().transaction()?;
    insert_comment(
        &tx,
        now,
        session_id,
        task_id,
        &format!("실제 작업시간: {minutes}분"),
    )?;
    if complete {
        insert_close_task(&tx, now, session_id, task_id)?;
    }
    tx.commit()
}

/// `comment` 행을 넣는다. 호출자의 트랜잭션 안에서 쓸 수 있다 (세션 기록 저장 등).
/// `created_at`과 `next_try_at`은 `now`, `request_id`는 새 UUID.
pub fn insert_comment(
    conn: &rusqlite::Connection,
    now: DateTime<Utc>,
    session_id: i64,
    task_id: &str,
    content: &str,
) -> rusqlite::Result<()> {
    insert_row(
        conn,
        now,
        session_id,
        "comment",
        &payload_json(task_id, content),
    )
}

/// `close_task` 행을 넣는다. `comment`보다 나중에 넣어야 한다 (전송은 id 순).
pub fn insert_close_task(
    conn: &rusqlite::Connection,
    now: DateTime<Utc>,
    session_id: i64,
    task_id: &str,
) -> rusqlite::Result<()> {
    insert_row(
        conn,
        now,
        session_id,
        "close_task",
        &payload_json(task_id, ""),
    )
}

fn insert_row(
    conn: &rusqlite::Connection,
    now: DateTime<Utc>,
    session_id: i64,
    kind: &str,
    payload: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO outbox (session_id, kind, request_id, payload, created_at,
             attempts, next_try_at, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?5, NULL)",
        params![
            session_id,
            kind,
            uuid::Uuid::new_v4().to_string(),
            payload,
            time_text(now)
        ],
    )
    .map(drop)
}

/// 남은 행 수 (트레이 "미전송 N건").
pub fn pending_count(store: &Store) -> rusqlite::Result<i64> {
    store
        .conn()
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
}

/// 세션의 할 일 제목 (404로 포기한 기록을 알릴 때 쓴다).
pub fn session_title(store: &Store, session_id: i64) -> rusqlite::Result<String> {
    store.conn().query_row(
        "SELECT task_title FROM sessions WHERE id = ?1",
        [session_id],
        |r| r.get(0),
    )
}

struct Row {
    id: i64,
    session_id: i64,
    kind: String,
    request_id: String,
    payload: String,
    created_at: String,
    attempts: i64,
}

/// 한 행을 보내 본 결과.
enum Step {
    /// 보냈거나 이미 서버에 있어서 행을 지운다.
    Done,
    /// 404: 할 일이 없으므로 그 세션의 행을 모두 지운다.
    GiveUp,
    /// 401: 회차를 멈춘다. 행은 그대로.
    Auth,
    /// 실패: 횟수를 늘리고 다음 시도를 미룬다. 토큰이 없는 오류 문구를 담는다.
    Fail(String),
    /// 아직 보낼 때가 아님 (같은 세션의 `comment` 행이 남아 있음).
    Skip,
}

/// `next_try_at <= now`인 행을 보낸다. 성공한 행은 지운다.
/// 전송은 DB 트랜잭션 밖에서 하고, 행마다 결과를 바로 기록해 중간에 멈춰도 보낸 것은 남지 않는다.
pub fn process_due(
    store: &mut Store,
    source: &dyn TaskSource,
    now: DateTime<Utc>,
) -> rusqlite::Result<ProcessReport> {
    let mut report = ProcessReport::default();
    for row in due_rows(store, now)? {
        if report.gave_up_sessions.contains(&row.session_id) {
            continue;
        }
        match attempt(store, source, &row)? {
            Step::Done => {
                delete_row(store, row.id)?;
                report.sent += 1;
            }
            Step::GiveUp => {
                delete_session_rows(store, row.session_id)?;
                report.gave_up_sessions.push(row.session_id);
            }
            Step::Auth => {
                // 보내기 직전에 올려 둔 attempts를 원래 값으로 되돌린다. 401은 시도로 세지 않는다.
                if row.kind == "comment" && row.attempts == 0 {
                    set_attempts(store, row.id, 0)?;
                }
                report.auth_required = true;
                break;
            }
            Step::Fail(text) => {
                record_failure(store, &row, now, &text)?;
                report.retry_later += 1;
            }
            Step::Skip => {}
        }
    }
    Ok(report)
}

fn due_rows(store: &Store, now: DateTime<Utc>) -> rusqlite::Result<Vec<Row>> {
    let mut stmt = store.conn().prepare(
        "SELECT id, session_id, kind, request_id, payload, created_at, attempts
         FROM outbox WHERE next_try_at <= ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([time_text(now)], |r| {
        Ok(Row {
            id: r.get(0)?,
            session_id: r.get(1)?,
            kind: r.get(2)?,
            request_id: r.get(3)?,
            payload: r.get(4)?,
            created_at: r.get(5)?,
            attempts: r.get(6)?,
        })
    })?;
    rows.collect()
}

fn attempt(store: &Store, source: &dyn TaskSource, row: &Row) -> rusqlite::Result<Step> {
    let payload: Payload = match serde_json::from_str(&row.payload) {
        Ok(p) => p,
        Err(e) => return Ok(Step::Fail(format!("payload 해석 실패: {e}"))),
    };
    let result = match row.kind.as_str() {
        "comment" => {
            // 처음 보내는 행은 보내기 전에 attempts=1을 커밋한다. 서버가 댓글을 만든 직후
            // 프로세스가 죽어도 다음 실행이 이 행을 재시도로 보고 조회를 먼저 해 중복을 막는다.
            // 이번 회차의 조회 생략과 실패 시 백오프는 원래 값(row.attempts) 기준이다.
            if row.attempts == 0 {
                set_attempts(store, row.id, 1)?;
            }
            send_comment(source, row, &payload)
        }
        "close_task" => {
            // 댓글이 먼저 달려야 한다. 같은 세션의 comment 행이 남아 있으면 보내지 않는다.
            if comment_row_exists(store, row.session_id)? {
                return Ok(Step::Skip);
            }
            source.close_task(&payload.task_id)
        }
        other => return Ok(Step::Fail(format!("알 수 없는 종류: {other}"))),
    };
    Ok(match result {
        Ok(()) => Step::Done,
        Err(SourceError::NotFound) => Step::GiveUp,
        Err(SourceError::Auth) => Step::Auth,
        Err(e) => Step::Fail(e.to_string()),
    })
}

/// 재시도(`attempts >= 1`)면 먼저 같은 댓글이 이미 달렸는지 확인한다. 이전 시도의 응답만 유실됐을 수 있다.
fn send_comment(source: &dyn TaskSource, row: &Row, payload: &Payload) -> Result<(), SourceError> {
    if row.attempts >= 1 && already_posted(source, row, payload)? {
        return Ok(());
    }
    source.add_comment(&payload.task_id, &payload.content, &row.request_id)
}

fn already_posted(
    source: &dyn TaskSource,
    row: &Row,
    payload: &Payload,
) -> Result<bool, SourceError> {
    let created = DateTime::parse_from_rfc3339(&row.created_at)
        .map_err(|e| SourceError::Other(format!("created_at 해석 실패: {e}")))?
        .with_timezone(&Utc);
    let since = created - DUPLICATE_WINDOW;
    // 작성 시각이 없는 댓글은 오래된 것인지 알 수 없으므로 비교에서 뺀다.
    Ok(source
        .comments(&payload.task_id)?
        .iter()
        .any(|c| c.content == payload.content && c.posted_at.is_some_and(|posted| posted >= since)))
}

fn comment_row_exists(store: &Store, session_id: i64) -> rusqlite::Result<bool> {
    Ok(store
        .conn()
        .query_row(
            "SELECT 1 FROM outbox WHERE session_id = ?1 AND kind = 'comment' LIMIT 1",
            [session_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn set_attempts(store: &Store, id: i64, attempts: i64) -> rusqlite::Result<()> {
    store
        .conn()
        .execute(
            "UPDATE outbox SET attempts = ?1 WHERE id = ?2",
            params![attempts, id],
        )
        .map(drop)
}

fn delete_row(store: &Store, id: i64) -> rusqlite::Result<()> {
    store
        .conn()
        .execute("DELETE FROM outbox WHERE id = ?1", [id])
        .map(drop)
}

fn delete_session_rows(store: &mut Store, session_id: i64) -> rusqlite::Result<()> {
    let tx = store
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM outbox WHERE session_id = ?1", [session_id])?;
    tx.commit()
}

/// 간격: 1분 × 2^(attempts−1), 최대 30분.
fn backoff(attempts: i64) -> Duration {
    let exponent = (attempts - 1).clamp(0, 10) as u32;
    Duration::minutes((1i64 << exponent).min(MAX_BACKOFF_MINUTES))
}

fn record_failure(
    store: &Store,
    row: &Row,
    now: DateTime<Utc>,
    error: &str,
) -> rusqlite::Result<()> {
    let attempts = row.attempts + 1;
    store
        .conn()
        .execute(
            "UPDATE outbox SET attempts = ?1, next_try_at = ?2, last_error = ?3 WHERE id = ?4",
            params![attempts, time_text(now + backoff(attempts)), error, row.id],
        )
        .map(drop)
}
