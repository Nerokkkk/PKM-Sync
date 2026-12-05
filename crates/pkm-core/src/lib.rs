//! pkm-core: 공통 라이브러리 (시계, SQLite 저장소. 이후 TaskSource, 설정, 노트 경로 규칙).

/// 크레이트 이름. 워크스페이스 연결 확인용.
pub const CRATE_NAME: &str = "pkm-core";

pub mod clock;
pub mod config;
pub mod outbox;
pub mod source;
pub mod store;
pub mod token;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name() {
        assert_eq!(super::CRATE_NAME, "pkm-core");
    }
}
