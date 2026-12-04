//! pkm-core: 공통 라이브러리 (TaskSource, 설정, 노트 경로 규칙, 저장소).
//! 아직 기능 없음. 뼈대만 존재.

/// 크레이트 이름. 워크스페이스 연결 확인용.
pub const CRATE_NAME: &str = "pkm-core";

pub mod clock;
pub mod store;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name() {
        assert_eq!(super::CRATE_NAME, "pkm-core");
    }
}
