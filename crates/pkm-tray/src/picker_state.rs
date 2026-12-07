//! 선택 팝업 상태: 목록(정렬·구분선은 `picker::build_list`), 체크박스, 검색, 키보드 이동. 순수 로직. (작업 카드 14 기준 1·2·7)

use chrono::FixedOffset;
use focus_timer::picker::{build_list, PickerRow};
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
    today: Vec<Task>,
    overdue: Vec<Task>,
    show_overdue: bool,
    query: String,
    loading: bool,
    local: FixedOffset,
    rows: Vec<PickerRow>,
    /// 지금 고른 할 일의 id.
    selected: Option<String>,
}

impl PickerState {
    /// 캐시의 목록으로 만든다. `loading`이면 "불러오는 중"을 함께 보여 준다.
    pub fn new(
        today: Vec<Task>,
        overdue: Vec<Task>,
        show_overdue: bool,
        loading: bool,
        local: FixedOffset,
    ) -> Self {
        let mut state = Self {
            today,
            overdue,
            show_overdue,
            query: String::new(),
            loading,
            local,
            rows: Vec::new(),
            selected: None,
        };
        state.rebuild();
        state
    }

    /// 뒤에서 새로 받은 목록으로 바꾼다. 고른 할 일이 남아 있으면 그대로 고른 상태를 유지한다.
    pub fn set_lists(&mut self, today: Vec<Task>, overdue: Vec<Task>) {
        self.today = today;
        self.overdue = overdue;
        self.loading = false;
        self.rebuild();
    }

    /// "기한 지난 할 일 표시" 체크박스.
    pub fn set_show_overdue(&mut self, on: bool) {
        self.show_overdue = on;
        self.rebuild();
    }

    pub fn show_overdue(&self) -> bool {
        self.show_overdue
    }

    /// 검색어.
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.rebuild();
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    /// 화면에 그릴 줄 (할 일과 구분선).
    pub fn rows(&self) -> &[PickerRow] {
        &self.rows
    }

    /// 지금 고른 할 일.
    pub fn selected(&self) -> Option<&Task> {
        let id = self.selected.as_deref()?;
        self.tasks().find(|t| t.id == id)
    }

    /// 마우스로 고른 할 일을 선택한다. 목록에 없는 id면 아무것도 바꾸지 않는다.
    pub fn select(&mut self, id: &str) {
        if self.tasks().any(|t| t.id == id) {
            self.selected = Some(id.to_string());
        }
    }

    /// ↑↓로 이동(구분선은 건너뜀, 끝에서 멈춤), Enter로 시작, Esc로 닫기.
    pub fn key(&mut self, key: PickerKey) -> PickerAction {
        match key {
            PickerKey::Up => self.step(-1),
            PickerKey::Down => self.step(1),
            PickerKey::Enter => {
                return match self.selected() {
                    Some(task) => PickerAction::Start(task.clone()),
                    None => PickerAction::None,
                }
            }
            PickerKey::Esc => return PickerAction::Close,
        }
        PickerAction::None
    }

    fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.rows.iter().filter_map(|row| match row {
            PickerRow::Task(task) => Some(task),
            PickerRow::Divider => None,
        })
    }

    fn step(&mut self, delta: isize) {
        let next = {
            let ids: Vec<&str> = self.tasks().map(|t| t.id.as_str()).collect();
            let Some(current) = ids
                .iter()
                .position(|id| Some(*id) == self.selected.as_deref())
            else {
                return;
            };
            let last = ids.len().saturating_sub(1);
            ids[current.saturating_add_signed(delta).min(last)].to_string()
        };
        self.selected = Some(next);
    }

    /// 줄을 다시 만들고, 고른 할 일이 사라졌으면 첫 할 일로 옮긴다.
    fn rebuild(&mut self) {
        self.rows = build_list(
            &self.today,
            &self.overdue,
            self.show_overdue,
            &self.query,
            self.local,
        );
        let still_there = self
            .selected
            .as_deref()
            .is_some_and(|id| self.tasks().any(|t| t.id == id));
        if !still_there {
            let first = self.tasks().next().map(|t| t.id.clone());
            self.selected = first;
        }
    }
}
