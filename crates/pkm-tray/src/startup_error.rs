//! 시작 실패 안내 문구. 윈도우와 무관한 순수 로직이라 테스트할 수 있다. (작업 카드 14 PR #16 리뷰)
//! 기록 DB를 열지 못하는 등 시작에 실패하면 아무 안내 없이 사라지지 않고, 원인과 로그 위치를 메시지 상자로 알린다.

/// 메시지 상자 제목.
pub const TITLE: &str = "PKM Sync를 시작하지 못했습니다";

/// 메시지 상자 본문: 원인과 로그 위치. `log_location`은 사용자 이름이 든 경로 대신 `%LOCALAPPDATA%` 표기를 쓴다.
pub fn message(reason: &str, log_location: Option<&str>) -> String {
    let log = match log_location {
        Some(path) => format!("자세한 내용은 로그를 확인해 주세요.\n로그 위치: {path}"),
        None => "로그 위치를 정할 수 없습니다.".to_string(),
    };
    format!("원인: {reason}\n\n{log}")
}
