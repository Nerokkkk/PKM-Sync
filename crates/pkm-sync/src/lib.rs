//! pkm-sync: 할 일 분류·Obsidian 노트 초안 작성.
//! 아직 기능 없음. 뼈대만 존재.

/// 크레이트 이름. 워크스페이스 연결 확인용.
pub const CRATE_NAME: &str = "pkm-sync";

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_and_core_link() {
        assert_eq!(super::CRATE_NAME, "pkm-sync");
        assert_eq!(pkm_core::CRATE_NAME, "pkm-core");
    }
}
