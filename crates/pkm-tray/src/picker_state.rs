//! 선택 팝업 상태: 목록(정렬·구분선은 `picker::build_list`), 체크박스, 검색, 키보드 이동. 순수 로직. (작업 카드 14 기준 1·2·7)

use chrono::FixedOffset;
use focus_timer::picker::PickerRow;
use pkm_core::source::Task;

/// 팝업 키 입력.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKey {
    Up,
    Down,
    Enter,
    Esc,
}

/// 키 입력의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerAction {
    /// 화면만 바뀜 (선택 이동 등) 또는 아무 일 없음.
    None,
    /// 고른 할 일로 시작 (서비스에 `Start` 전달).
    Start(Task),
    /// 팝업을 닫는다.
    Close,
}

/// 선택 팝업 하나의 상태.
pub struct PickerState {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    local: FixedOffset,
}

impl PickerState {
    /// 캐시의 목록으로 만든다. `loading`이면 "불러오는 중"을 함께 보여 준다.
    pub fn new(
        _today: Vec<Task>,
        _overdue: Vec<Task>,
        _show_overdue: bool,
        _loading: bool,
        _local: FixedOffset,
    ) -> Self {
        todo!("구현: 개발자")
    }

    /// 뒤에서 새로 받은 목록으로 바꾼다. 고른 할 일이 남아 있으면 그대로 고른 상태를 유지한다.
    pub fn set_lists(&mut self, _today: Vec<Task>, _overdue: Vec<Task>) {
        todo!("구현: 개발자")
    }

    /// "기한 지난 할 일 표시" 체크박스.
    pub fn set_show_overdue(&mut self, _on: bool) {
        todo!("구현: 개발자")
    }

    pub fn show_overdue(&self) -> bool {
        todo!("구현: 개발자")
    }

    /// 검색어.
    pub fn set_query(&mut self, _query: &str) {
        todo!("구현: 개발자")
    }

    pub fn loading(&self) -> bool {
        todo!("구현: 개발자")
    }

    /// 화면에 그릴 줄 (할 일과 구분선).
    pub fn rows(&self) -> &[PickerRow] {
        todo!("구현: 개발자")
    }

    /// 지금 고른 할 일.
    pub fn selected(&self) -> Option<&Task> {
        todo!("구현: 개발자")
    }

    /// ↑↓로 이동(구분선은 건너뜀, 끝에서 멈춤), Enter로 시작, Esc로 닫기.
    pub fn key(&mut self, _key: PickerKey) -> PickerAction {
        todo!("구현: 개발자")
    }
}
