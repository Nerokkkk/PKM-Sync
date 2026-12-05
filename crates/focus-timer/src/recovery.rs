//! 비정상 종료 복구: 시작 점검에서 끝나지 않은 세션을 마감하고, 처리 안 된 세션을 확인 대상으로 돌려준다.
//! (작업 카드 8, SDD 7-4·4장·11장, TRD 7장, PRD FR-RC-1~3)
//! 시계를 직접 읽지 않는다. 필요한 시각은 인자로 받는다.

use chrono::{DateTime, Utc};
use pkm_core::store::Store;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

use crate::duration_calc::{
    active_seconds, close_session, is_auto_discard, to_minutes, CloseReason,
};
use crate::persist::{
    apply_to_pending, close_open_pauses, end_session, load_pauses, parse_time, set_status,
};
use crate::state_machine::{confirm_effects_for, Effect};

/// 확인을 기다리는 상태: 정상 종료 뒤 팝업 대기(`confirming`)와 종료·복구로 마감(`auto_closed`).
const UNRESOLVED: &str = "('confirming', 'auto_closed')";

/// 확인을 기다리는 복구 세션 (오래된 순서).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredSession {
    pub session_id: i64,
    pub task_title: String,
    /// 일시정지를 뺀 실제 시간(초).
    pub active_seconds: i64,
    /// 계산된 분 (팝업 기본값).
    pub minutes: u32,
    pub is_recurring: bool,
    pub ended_at: DateTime<Utc>,
}

/// 60초 미만이라 자동으로 버린 세션 (짧은 알림 대상).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscardedSession {
    pub session_id: i64,
    pub task_title: String,
    pub active_seconds: i64,
}

/// 시작 점검 결과.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartupReport {
    pub discarded: Vec<DiscardedSession>,
    /// 남은 `auto_closed`·`confirming` 세션, id 오름차순.
    pub pending: Vec<RecoveredSession>,
}

/// 새 세션 시작 가능 여부 (기준 5, 설계자 권장안).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartGate {
    Allowed,
    /// 처리 안 된 복구 세션이 `pending`건 남아 있어 시작을 거부한다.
    Blocked {
        pending: usize,
    },
}

/// 시작 점검. 한 트랜잭션이고, 실패하면 DB는 그대로다. 여러 번 돌려도 결과가 같다.
/// 1) 끝나지 않은 세션(`running`, `paused`)을 마지막 하트비트(일시정지 중이면 열린 구간의 시작)로 `auto_closed` 마감한다.
/// 2) 확인을 기다리는 세션의 실제 시간을 `computed_seconds`에 기록한다(원래 계산값 보존, 확정 때 분을 고쳐도 그대로).
/// 3) 그중 60초 미만인 것은 `discarded`로 바꾼다. 계산값은 버리는 세션에도 남긴다.
///
/// 실제 시간은 저장된 `computed_seconds`가 아니라 `ended_at`과 `pauses`로 다시 계산한다.
pub fn recover_on_startup(store: &mut Store) -> rusqlite::Result<StartupReport> {
    let tx = store
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    close_unfinished(&tx)?;
    let unresolved = load_unresolved(&tx)?;
    for s in &unresolved {
        tx.execute(
            "UPDATE sessions SET computed_seconds = ?1 WHERE id = ?2",
            params![s.active_seconds, s.session_id],
        )?;
    }
    let (short, pending): (Vec<_>, Vec<_>) = unresolved
        .into_iter()
        .partition(|s| is_auto_discard(s.active_seconds));
    let mut discarded = Vec::with_capacity(short.len());
    for s in short {
        set_status(&tx, s.session_id, "discarded")?;
        discarded.push(DiscardedSession {
            session_id: s.session_id,
            task_title: s.task_title,
            active_seconds: s.active_seconds,
        });
    }
    tx.commit()?;
    Ok(StartupReport { discarded, pending })
}

/// 지금 남아 있는 확인 대상 복구 세션 (id 오름차순). DB를 바꾸지 않는다.
pub fn pending_recovered(store: &Store) -> rusqlite::Result<Vec<RecoveredSession>> {
    load_unresolved(store.conn())
}

/// 지정한 복구 세션을 확정한다: `confirmed`와 대기열 행(댓글, `complete`면 완료 처리)을 한 트랜잭션에.
/// `now`는 대기열 행의 생성 시각. 확인 대상이 아닌 세션이면 오류이고 아무것도 바꾸지 않는다.
pub fn confirm_recovered(
    store: &mut Store,
    session_id: i64,
    minutes: u32,
    complete: bool,
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    let task_id: String = store.conn().query_row(
        "SELECT task_id FROM sessions WHERE id = ?1",
        [session_id],
        |r| r.get(0),
    )?;
    let effects = confirm_effects_for(task_id, minutes, complete);
    apply_to_pending(store, session_id, &effects, now)
}

/// 지정한 복구 세션을 버린다: `discarded`만 기록한다. 확인 대상이 아닌 세션이면 오류.
pub fn discard_recovered(store: &mut Store, session_id: i64) -> rusqlite::Result<()> {
    // 버림은 대기열 행을 만들지 않아 시각을 쓰지 않는다.
    apply_to_pending(
        store,
        session_id,
        &[Effect::Discarded],
        DateTime::<Utc>::UNIX_EPOCH,
    )
}

/// 새 세션을 시작해도 되는지. 처리 안 된 복구 세션이 있으면 거부한다.
pub fn start_gate(store: &Store) -> rusqlite::Result<StartGate> {
    let pending: i64 = store.conn().query_row(
        &format!("SELECT COUNT(*) FROM sessions WHERE status IN {UNRESOLVED}"),
        [],
        |r| r.get(0),
    )?;
    Ok(match usize::try_from(pending) {
        Ok(0) | Err(_) => StartGate::Allowed,
        Ok(pending) => StartGate::Blocked { pending },
    })
}

/// 끝나지 않은 세션(`running`, `paused`)을 `auto_closed`로 마감한다.
/// 마감 시각은 `duration_calc::close_session`이 정한다. 하트비트가 없거나 시작보다 앞서면 시작 시각이다.
fn close_unfinished(tx: &Transaction) -> rusqlite::Result<()> {
    let mut stmt = tx.prepare(
        "SELECT s.id, s.started_at, a.last_heartbeat
         FROM sessions s LEFT JOIN active_session a ON a.session_id = s.id
         WHERE s.status IN ('running', 'paused') ORDER BY s.id",
    )?;
    let rows: Vec<(i64, String, Option<String>)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (sid, started_at, heartbeat) in rows {
        let start = parse_time(1, &started_at)?;
        let last_heartbeat = match heartbeat {
            Some(text) => parse_time(2, &text)?.max(start),
            None => start,
        };
        let pauses = load_pauses(tx, sid)?;
        let closed = close_session(start, &pauses, CloseReason::Recovery { last_heartbeat });
        close_open_pauses(tx, sid, closed.end)?;
        end_session(
            tx,
            sid,
            "auto_closed",
            closed.end,
            Some(closed.active_seconds),
        )?;
    }
    Ok(())
}

/// 확인을 기다리는 세션 전부(id 오름차순). 실제 시간은 `ended_at`과 `pauses`로 다시 계산한다.
fn load_unresolved(conn: &Connection) -> rusqlite::Result<Vec<RecoveredSession>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, task_title, is_recurring, started_at, ended_at
         FROM sessions WHERE status IN {UNRESOLVED} ORDER BY id"
    ))?;
    let rows: Vec<(i64, String, i64, String, Option<String>)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(
            |(session_id, task_title, recurring, started_at, ended_at)| {
                let start = parse_time(3, &started_at)?;
                // 마감 시각이 없는 비정상 행은 시작 시각으로 본다 (0초라 버려진다).
                let end = match ended_at {
                    Some(text) => parse_time(4, &text)?,
                    None => start,
                };
                let seconds = active_seconds(start, end, &load_pauses(conn, session_id)?);
                Ok(RecoveredSession {
                    session_id,
                    task_title,
                    active_seconds: seconds,
                    minutes: to_minutes(seconds),
                    is_recurring: recurring != 0,
                    ended_at: end,
                })
            },
        )
        .collect()
}
