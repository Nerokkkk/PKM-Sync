//! 비정상 종료 복구: 시작 점검에서 끝나지 않은 세션을 마감하고, 처리 안 된 세션을 확인 대상으로 돌려준다.
//! (작업 카드 8, SDD 7-4·4장·11장, TRD 7장, PRD FR-RC-1~3)
//! 시계를 직접 읽지 않는다. 필요한 시각은 인자로 받는다.

use chrono::{DateTime, Utc};
use pkm_core::store::Store;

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
pub fn recover_on_startup(_store: &mut Store) -> rusqlite::Result<StartupReport> {
    todo!("구현: 개발자")
}

/// 지금 남아 있는 확인 대상 복구 세션 (id 오름차순). DB를 바꾸지 않는다.
pub fn pending_recovered(_store: &Store) -> rusqlite::Result<Vec<RecoveredSession>> {
    todo!("구현: 개발자")
}

/// 지정한 복구 세션을 확정한다: `confirmed`와 대기열 행(댓글, `complete`면 완료 처리)을 한 트랜잭션에.
/// `now`는 대기열 행의 생성 시각. 확인 대상이 아닌 세션이면 오류이고 아무것도 바꾸지 않는다.
pub fn confirm_recovered(
    _store: &mut Store,
    _session_id: i64,
    _minutes: u32,
    _complete: bool,
    _now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    todo!("구현: 개발자")
}

/// 지정한 복구 세션을 버린다: `discarded`만 기록한다. 확인 대상이 아닌 세션이면 오류.
pub fn discard_recovered(_store: &mut Store, _session_id: i64) -> rusqlite::Result<()> {
    todo!("구현: 개발자")
}

/// 새 세션을 시작해도 되는지. 처리 안 된 복구 세션이 있으면 거부한다.
pub fn start_gate(_store: &Store) -> rusqlite::Result<StartGate> {
    todo!("구현: 개발자")
}
