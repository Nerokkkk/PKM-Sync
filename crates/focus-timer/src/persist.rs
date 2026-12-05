//! 세션 기록 저장: 상태 기계 효과를 SQLite에 한 트랜잭션으로 반영하고, DB에서 상태를 다시 읽는다.
//! (작업 카드 7, SDD 4장·5장·7-1~7-3·10장, TRD 6장)
//! 시각은 RFC 3339 UTC(Z) 문자열로 저장한다.

use chrono::{DateTime, Utc};
use pkm_core::store::Store;

use crate::state_machine::{Effect, State};

/// 한 번의 전이가 낸 효과 목록을 한 트랜잭션으로 반영한다. 중간에 실패하면 아무것도 남기지 않고 오류를 돌려준다.
/// `now`는 전이 시각 (전송 대기열 행의 생성 시각 등).
/// 알림·팝업 같은 DB와 무관한 효과는 건너뛴다.
pub fn apply(_store: &mut Store, _effects: &[Effect], _now: DateTime<Utc>) -> rusqlite::Result<()> {
    todo!("구현: 개발자")
}

/// 진행 중 세션이 있을 때만 `active_session.last_heartbeat`를 갱신한다.
pub fn heartbeat(_store: &mut Store, _now: DateTime<Utc>) -> rusqlite::Result<()> {
    todo!("구현: 개발자")
}

/// DB에서 현재 상태를 다시 만든다.
pub fn load_state(_store: &Store) -> rusqlite::Result<State> {
    todo!("구현: 개발자")
}
