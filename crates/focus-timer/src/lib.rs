//! focus-timer: 집중 타이머 상태 기계·세션 기록.
//! 아직 기능 없음. 뼈대만 존재.

/// 크레이트 이름. 워크스페이스 연결 확인용.
pub const CRATE_NAME: &str = "focus-timer";

pub mod duration_calc;
pub mod state_machine;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_and_core_link() {
        assert_eq!(super::CRATE_NAME, "focus-timer");
        assert_eq!(pkm_core::CRATE_NAME, "pkm-core");
    }
}
