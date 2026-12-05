//! 전송 대기열(outbox): 실제 작업시간 댓글과 완료 처리를 유실·중복 없이 보낸다.
//! (작업 카드 4, SDD 5장·7-3·10장, TRD 5장)
//! 시각은 RFC 3339(UTC) 문자열로 저장한다.

use chrono::{DateTime, Utc};

use crate::clock::Clock;
use crate::source::TaskSource;
use crate::store::Store;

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

/// 세션 확정 시 한 트랜잭션으로 `comment` 행(과 `complete`면 `close_task` 행)을 넣는다.
/// `created_at`과 `next_try_at`은 `clock.now()`.
pub fn enqueue(
    _store: &mut Store,
    _clock: &dyn Clock,
    _session_id: i64,
    _task_id: &str,
    _minutes: u32,
    _complete: bool,
) -> rusqlite::Result<()> {
    todo!("구현: 개발자")
}

/// `next_try_at <= now`인 행을 보낸다. 성공한 행은 지운다.
pub fn process_due(
    _store: &mut Store,
    _source: &dyn TaskSource,
    _now: DateTime<Utc>,
) -> rusqlite::Result<ProcessReport> {
    todo!("구현: 개발자")
}

/// 남은 행 수 (트레이 "미전송 N건").
pub fn pending_count(_store: &Store) -> rusqlite::Result<i64> {
    todo!("구현: 개발자")
}
