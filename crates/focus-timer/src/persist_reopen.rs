//! 종료 취소(`Effect::SessionReopened`)의 DB 반영: 마감한 세션을 진행 중 상태로 되돌린다.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, Transaction};

use crate::persist::set_status;

/// 확인 대기(`confirming`) 세션을 진행 중(`running`) 또는 일시정지(`paused`)로 되돌린다.
/// `ended_at`을 지우고 계산값을 0으로 되돌리며, `active_session`을 다시 세운다.
/// 일시정지로 돌아가면 마지막 `pauses` 행을 다시 연다 (종료가 그 구간을 닫았기 때문이다).
pub(crate) fn reopen_session(
    tx: &Transaction,
    sid: i64,
    paused: bool,
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE sessions SET ended_at = NULL, computed_seconds = 0 WHERE id = ?1",
        [sid],
    )?;
    if paused {
        tx.execute(
            "UPDATE pauses SET ended_at = NULL
             WHERE id = (SELECT MAX(id) FROM pauses WHERE session_id = ?1)",
            [sid],
        )?;
    }
    set_status(tx, sid, if paused { "paused" } else { "running" })?;
    tx.execute(
        "INSERT INTO active_session (singleton, session_id, last_heartbeat) VALUES (1, ?1, ?2)
         ON CONFLICT(singleton) DO UPDATE SET session_id = ?1, last_heartbeat = ?2",
        params![sid, now.to_rfc3339_opts(SecondsFormat::Secs, true)],
    )
    .map(drop)
}
