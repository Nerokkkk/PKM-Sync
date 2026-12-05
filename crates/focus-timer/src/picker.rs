//! 할 일 선택 팝업 목록: 정렬·구분선·중복 제거·검색. 순수 함수. (작업 카드 10, PRD 5-2, SDD 8장, TRD 5장)

use chrono::FixedOffset;
use pkm_core::source::Task;

/// 팝업 목록의 한 줄.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerRow {
    Task(Task),
    /// 오늘 목록과 기한 지난 목록 사이의 구분선.
    Divider,
}

/// 팝업에 보여 줄 목록을 만든다.
/// - `today`, `overdue`: Todoist에서 받은 목록 (순서 무관)
/// - `show_overdue`: "기한 지난 할 일 표시" 체크박스
/// - `query`: 검색어 (빈 문자열이면 거르지 않음)
/// - `local`: 고정 시각을 바꿀 로컬 시간대
pub fn build_list(
    _today: &[Task],
    _overdue: &[Task],
    _show_overdue: bool,
    _query: &str,
    _local: FixedOffset,
) -> Vec<PickerRow> {
    todo!("구현: 개발자")
}
