//! 세션 기록 저장: 상태 기계 효과를 SQLite에 한 트랜잭션으로 반영하고, DB에서 상태를 다시 읽는다.
//! (작업 카드 7, SDD 4장·5장·7-1~7-3·10장, TRD 6장)
//! 시각은 RFC 3339 UTC(Z) 문자열로 저장한다.

use std::error::Error;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use pkm_core::outbox::{insert_close_task, insert_comment};
use pkm_core::source::{Due, Priority, Task};
use pkm_core::store::Store;
use rusqlite::types::Type;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::duration_calc::{to_minutes, Pause};
use crate::persist_reopen::reopen_session;
use crate::state_machine::{Effect, OutboxItem, PauseReason, Pending, Session, State};

fn time_text(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn reason_text(reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::Manual => "manual",
        PauseReason::Lock => "lock",
        PauseReason::ScreenSaver => "screensaver",
        PauseReason::Sleep => "sleep",
        PauseReason::Idle => "idle",
    }
}

/// 한 번의 전이가 낸 효과 목록을 한 트랜잭션으로 반영한다. 중간에 실패하면 아무것도 남기지 않고 오류를 돌려준다.
/// `now`는 전이 시각 (전송 대기열 행의 생성 시각 등).
/// 알림·팝업 같은 DB와 무관한 효과는 건너뛰고, DB에 쓰는 효과(`Effect::writes_db`)가 하나도 없으면 쓰기 트랜잭션을 열지 않는다.
pub fn apply(store: &mut Store, effects: &[Effect], now: DateTime<Utc>) -> rusqlite::Result<()> {
    if !effects.iter().any(Effect::writes_db) {
        return Ok(());
    }
    let tx = store
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut targets = Targets::default();
    for effect in effects {
        apply_effect(&tx, &mut targets, effect, now)?;
    }
    tx.commit()
}

/// 효과가 가리키는 세션. 종류별로 한 번의 `apply` 안에서 처음 필요할 때 한 번만 정한다.
/// 효과마다 다시 찾으면 앞선 효과가 바꾼 상태(`active_session` 제거, 상태 변경)에 따라 대상이 달라진다.
#[derive(Default)]
struct Targets {
    /// 진행 중 효과(일시정지, 마감, 자동 버림)의 대상: `active_session`의 세션. `SessionStarted`가 새 세션으로 바꾼다.
    running: Option<i64>,
    /// 확인 효과(확정, 버림, 대기열)의 대상: `status = 'confirming'`인 가장 최근 세션.
    confirming: Option<i64>,
}

impl Targets {
    fn running(&mut self, tx: &Transaction) -> rusqlite::Result<i64> {
        Self::resolve(
            &mut self.running,
            tx,
            "SELECT session_id FROM active_session",
            "진행 중인 세션이 없음",
        )
    }

    fn confirming(&mut self, tx: &Transaction) -> rusqlite::Result<i64> {
        Self::resolve(
            &mut self.confirming,
            tx,
            "SELECT MAX(id) FROM sessions WHERE status = 'confirming'",
            "확인 대기 중인 세션이 없음",
        )
    }

    fn resolve(
        slot: &mut Option<i64>,
        tx: &Transaction,
        sql: &str,
        missing: &str,
    ) -> rusqlite::Result<i64> {
        if let Some(id) = *slot {
            return Ok(id);
        }
        let found: Option<i64> = tx.query_row(sql, [], |r| r.get(0)).optional()?.flatten();
        let id = found.ok_or_else(|| target_error(&format!("효과의 대상 세션 없음: {missing}")))?;
        *slot = Some(id);
        Ok(id)
    }
}

fn target_error(message: &str) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
        Some(message.to_string()),
    )
}

/// 확인 효과(확정, 버림, 대기열)를 지정한 세션에만 한 트랜잭션으로 반영한다.
/// 대상은 확인을 기다리는 세션(`confirming`, `auto_closed`)이어야 하고, 아니면 오류이며 아무것도 바꾸지 않는다.
/// `now`는 전송 대기열 행의 생성 시각.
pub fn apply_to_pending(
    store: &mut Store,
    session_id: i64,
    effects: &[Effect],
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    let tx = store
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let status: Option<String> = tx
        .query_row(
            "SELECT status FROM sessions WHERE id = ?1",
            [session_id],
            |r| r.get(0),
        )
        .optional()?;
    match status.as_deref() {
        Some("confirming" | "auto_closed") => {}
        Some(other) => {
            return Err(target_error(&format!(
                "확인 대상이 아닌 세션 {session_id}: {other}"
            )))
        }
        None => return Err(target_error(&format!("없는 세션 {session_id}"))),
    }
    for effect in effects {
        apply_confirmation(&tx, session_id, effect, now)?;
    }
    tx.commit()
}

fn apply_effect(
    tx: &Transaction,
    targets: &mut Targets,
    effect: &Effect,
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    match effect {
        Effect::SessionStarted { task, started_at } => {
            targets.running = Some(insert_session(tx, task, *started_at)?);
            Ok(())
        }
        Effect::PauseStarted { .. } | Effect::PauseEnded { .. } => {
            apply_pause(tx, targets.running(tx)?, effect)
        }
        Effect::SessionEnded { .. } | Effect::AutoClosed { .. } | Effect::AutoDiscarded { .. } => {
            apply_end(tx, targets.running(tx)?, effect)
        }
        Effect::SessionReopened { paused } => {
            let sid = targets.confirming(tx)?;
            targets.running = Some(sid);
            reopen_session(tx, sid, *paused, now)
        }
        Effect::Confirmed { .. } | Effect::Discarded | Effect::EnqueueOutbox(_) => {
            apply_confirmation(tx, targets.confirming(tx)?, effect, now)
        }
        // 알림·팝업·질문은 DB와 무관하다.
        Effect::Notify { .. }
        | Effect::OpenConfirmDialog(_)
        | Effect::FocusConfirmDialog
        | Effect::AskStopAndStart(_) => Ok(()),
    }
}

fn apply_pause(tx: &Transaction, sid: i64, effect: &Effect) -> rusqlite::Result<()> {
    match effect {
        Effect::PauseStarted { at, reason } => {
            tx.execute(
                "INSERT INTO pauses (session_id, started_at, ended_at, reason) VALUES (?1, ?2, NULL, ?3)",
                params![sid, time_text(*at), reason_text(*reason)],
            )?;
            set_status(tx, sid, "paused")
        }
        Effect::PauseEnded { at } => {
            tx.execute(
                "UPDATE pauses SET ended_at = ?1 WHERE session_id = ?2 AND ended_at IS NULL",
                params![time_text(*at), sid],
            )?;
            set_status(tx, sid, "running")
        }
        _ => Ok(()),
    }
}

fn apply_end(tx: &Transaction, sid: i64, effect: &Effect) -> rusqlite::Result<()> {
    match effect {
        Effect::SessionEnded {
            ended_at,
            active_seconds,
            ..
        } => {
            close_open_pauses(tx, sid, *ended_at)?;
            end_session(tx, sid, "confirming", *ended_at, Some(*active_seconds))
        }
        Effect::AutoClosed { ended_at, .. } => {
            close_open_pauses(tx, sid, *ended_at)?;
            end_session(tx, sid, "auto_closed", *ended_at, None)
        }
        Effect::AutoDiscarded { .. } => set_status(tx, sid, "discarded"),
        _ => Ok(()),
    }
}

fn apply_confirmation(
    tx: &Transaction,
    sid: i64,
    effect: &Effect,
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    match effect {
        Effect::Confirmed { minutes, complete } => tx
            .execute(
                "UPDATE sessions SET status = 'confirmed', confirmed_minutes = ?1, completed_task = ?2
                 WHERE id = ?3",
                params![minutes, complete, sid],
            )
            .map(drop),
        Effect::Discarded => set_status(tx, sid, "discarded"),
        Effect::EnqueueOutbox(OutboxItem::Comment { task_id, content }) => {
            insert_comment(tx, now, sid, task_id, content)
        }
        Effect::EnqueueOutbox(OutboxItem::CloseTask { task_id }) => {
            insert_close_task(tx, now, sid, task_id)
        }
        _ => Ok(()),
    }
}

fn insert_session(
    tx: &Transaction,
    task: &Task,
    started_at: DateTime<Utc>,
) -> rusqlite::Result<i64> {
    let due_date = task
        .due
        .as_ref()
        .map(|d| d.date.format("%Y-%m-%d").to_string());
    let is_recurring = task.due.as_ref().is_some_and(|d| d.is_recurring);
    // 프로젝트 이름 대신 id를 저장한다 (이름 조회는 범위 밖).
    tx.execute(
        "INSERT INTO sessions (source, task_id, task_title, project_name, planned_minutes,
             due_date, is_recurring, started_at, ended_at, status,
             computed_seconds, confirmed_minutes, completed_task)
         VALUES ('todoist', ?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, 'running', 0, 0, 0)",
        params![
            task.id,
            task.title,
            task.project_id,
            task.planned_minutes,
            due_date,
            is_recurring,
            time_text(started_at)
        ],
    )?;
    let sid = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO active_session (singleton, session_id, last_heartbeat) VALUES (1, ?1, ?2)
         ON CONFLICT(singleton) DO UPDATE SET session_id = ?1, last_heartbeat = ?2",
        params![sid, time_text(started_at)],
    )?;
    Ok(sid)
}

pub(crate) fn set_status(tx: &Transaction, sid: i64, status: &str) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE sessions SET status = ?1 WHERE id = ?2",
        params![status, sid],
    )
    .map(drop)
}

/// 그 세션의 열린 `pauses` 행(`ended_at IS NULL`)을 마감 시각으로 닫는다. 끝 = max(마감 시각, 구간 시작).
/// 행은 id로 찾고, 시작 시각 문자열의 일치나 형식에 기대지 않는다.
pub(crate) fn close_open_pauses(
    tx: &Transaction,
    sid: i64,
    ended_at: DateTime<Utc>,
) -> rusqlite::Result<()> {
    let open: Vec<(i64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, started_at FROM pauses WHERE session_id = ?1 AND ended_at IS NULL",
        )?;
        let rows = stmt.query_map([sid], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (id, started_at) in open {
        let end = ended_at.max(parse_time(1, &started_at)?);
        tx.execute(
            "UPDATE pauses SET ended_at = ?1 WHERE id = ?2",
            params![time_text(end), id],
        )?;
    }
    Ok(())
}

/// 세션을 마감하고 진행 중 표시(`active_session`)에서 뺀다.
pub(crate) fn end_session(
    tx: &Transaction,
    sid: i64,
    status: &str,
    ended_at: DateTime<Utc>,
    computed_seconds: Option<i64>,
) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE sessions SET status = ?1, ended_at = ?2, computed_seconds = COALESCE(?3, computed_seconds)
         WHERE id = ?4",
        params![status, time_text(ended_at), computed_seconds, sid],
    )?;
    tx.execute("DELETE FROM active_session WHERE session_id = ?1", [sid])
        .map(drop)
}

/// 진행 중 세션이 있을 때만 `active_session.last_heartbeat`를 갱신한다.
pub fn heartbeat(store: &mut Store, now: DateTime<Utc>) -> rusqlite::Result<()> {
    store
        .conn()
        .execute(
            "UPDATE active_session SET last_heartbeat = ?1",
            [time_text(now)],
        )
        .map(drop)
}

/// DB에서 현재 상태를 다시 만든다.
/// 진행 중 세션(`active_session`)이 있으면 Running·Paused, 없으면 마감됐지만 처리되지 않은
/// 가장 최근 세션(확인 대기 `confirming`, 종료로 마감 `auto_closed`)을 Confirming·Closed로, 그것도 없으면 Idle.
/// 확인 팝업 중 보관한 다음 할 일(`next`), 중요도, 예정 시각은 저장하지 않으므로 복원하지 않는다.
pub fn load_state(store: &Store) -> rusqlite::Result<State> {
    let conn = store.conn();
    let active: Option<i64> = conn
        .query_row("SELECT session_id FROM active_session", [], |r| r.get(0))
        .optional()?;
    if let Some(sid) = active {
        let (session, status, _) = load_session(conn, sid)?;
        return Ok(if status == "paused" {
            State::Paused(session)
        } else {
            State::Running(session)
        });
    }
    let unresolved: Option<i64> = conn.query_row(
        "SELECT MAX(id) FROM sessions WHERE status IN ('confirming', 'auto_closed')",
        [],
        |r| r.get(0),
    )?;
    let Some(sid) = unresolved else {
        return Ok(State::Idle);
    };
    let (session, status, closed) = load_session(conn, sid)?;
    let ended_at = closed.ok_or_else(|| conversion_error(0, "ended_at이 없는 마감 세션"))?;
    Ok(if status == "confirming" {
        let active_seconds = session_seconds(conn, sid)?;
        State::Confirming(Pending {
            session,
            ended_at,
            active_seconds,
            minutes: to_minutes(active_seconds),
            next: None,
            // 저장하지 않는다. DB에서 읽은 확인 대기 세션은 [취소] 대상이 아니라 복구 대상이다.
            was_paused: false,
        })
    } else {
        State::Closed { session, ended_at }
    })
}

fn session_seconds(conn: &Connection, sid: i64) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT computed_seconds FROM sessions WHERE id = ?1",
        [sid],
        |r| r.get(0),
    )
}

fn conversion_error(idx: usize, message: &str) -> rusqlite::Error {
    let source: Box<dyn Error + Send + Sync> = message.into();
    rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, source)
}

pub(crate) fn parse_time(idx: usize, text: &str) -> rusqlite::Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|e| conversion_error(idx, &format!("시각 해석 실패: {e}")))
}

/// 세션 행과 일시정지 구간을 읽는다. 돌려주는 값: (세션, 상태, 마감 시각).
fn load_session(
    conn: &Connection,
    sid: i64,
) -> rusqlite::Result<(Session, String, Option<DateTime<Utc>>)> {
    let (task, started_at, ended_at, status) = conn.query_row(
        "SELECT task_id, task_title, project_name, planned_minutes, due_date, is_recurring,
                started_at, ended_at, status
         FROM sessions WHERE id = ?1",
        [sid],
        |r| {
            let due_date: Option<String> = r.get(4)?;
            let due = match due_date {
                Some(text) => Some(Due {
                    date: NaiveDate::parse_from_str(&text, "%Y-%m-%d")
                        .map_err(|e| conversion_error(4, &format!("날짜 해석 실패: {e}")))?,
                    time: None,
                    is_recurring: r.get::<_, i64>(5)? != 0,
                }),
                None => None,
            };
            let task = Task {
                id: r.get(0)?,
                title: r.get(1)?,
                project_id: r.get(2)?,
                // 중요도는 저장하지 않는다. 시작 뒤에는 쓰이지 않으므로 가장 낮은 값으로 둔다.
                priority: Priority::P4,
                due,
                planned_minutes: r.get(3)?,
            };
            Ok((
                task,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get(8)?,
            ))
        },
    )?;
    let pauses = load_pauses(conn, sid)?;
    // 직전 재개 시각 = 마지막으로 닫힌 구간의 끝.
    let last_resume = pauses.iter().rev().find_map(|p| p.end);
    let session = Session {
        task,
        started_at: parse_time(6, &started_at)?,
        pauses,
        last_resume,
    };
    let ended_at = ended_at.map(|t| parse_time(7, &t)).transpose()?;
    Ok((session, status, ended_at))
}

pub(crate) fn load_pauses(conn: &Connection, sid: i64) -> rusqlite::Result<Vec<Pause>> {
    let mut stmt =
        conn.prepare("SELECT started_at, ended_at FROM pauses WHERE session_id = ?1 ORDER BY id")?;
    let rows = stmt.query_map([sid], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    rows.map(|row| {
        let (start, end) = row?;
        Ok(Pause {
            start: parse_time(0, &start)?,
            end: end.map(|t| parse_time(1, &t)).transpose()?,
        })
    })
    .collect()
}
