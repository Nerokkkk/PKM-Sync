//! focus-timer: 집중 타이머의 순수 로직.
//! `duration_calc`(실제 작업시간 계산)와 `state_machine`(상태 전이와 효과). 세션 기록 서비스는 이후 카드.

/// 크레이트 이름. 워크스페이스 연결 확인용.
pub const CRATE_NAME: &str = "focus-timer";

pub mod duration_calc;
pub mod persist;
mod persist_reopen;
pub mod picker;
pub mod recovery;
pub mod service;
pub mod state_machine;
pub mod task_cache;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_and_core_link() {
        assert_eq!(super::CRATE_NAME, "focus-timer");
        assert_eq!(pkm_core::CRATE_NAME, "pkm-core");
    }
}
