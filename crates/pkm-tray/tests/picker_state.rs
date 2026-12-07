//! 작업 카드 14 테스트 3: 선택 팝업 상태 (기준 1·2·7). 정렬·구분선은 카드 10 picker::build_list가 맡는다.

use chrono::{FixedOffset, NaiveDate};
use focus_timer::picker::PickerRow;
use pkm_core::source::{Due, Priority, Task};
use pkm_tray::picker_state::{PickerAction, PickerKey, PickerState};

fn kst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

fn task(id: &str, title: &str, p: Priority) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        project_id: "p".into(),
        priority: p,
        due: Some(Due {
            date: NaiveDate::from_ymd_opt(2031, 3, 9).unwrap(),
            time: None,
            is_recurring: false,
        }),
        planned_minutes: None,
    }
}

fn overdue(id: &str, title: &str) -> Task {
    Task {
        due: Some(Due {
            date: NaiveDate::from_ymd_opt(2031, 3, 1).unwrap(),
            time: None,
            is_recurring: false,
        }),
        ..task(id, title, Priority::P1)
    }
}

/// 오늘: A(P1) B(P2) C(P3), 기한 지난: O
fn sample(show_overdue: bool) -> PickerState {
    PickerState::new(
        vec![
            task("C", "다", Priority::P3),
            task("A", "가", Priority::P1),
            task("B", "나", Priority::P2),
        ],
        vec![overdue("O", "지난 일")],
        show_overdue,
        false,
        kst(),
    )
}

fn row_ids(s: &PickerState) -> Vec<String> {
    s.rows()
        .iter()
        .map(|r| match r {
            PickerRow::Task(t) => t.id.clone(),
            PickerRow::Divider => "--".into(),
        })
        .collect()
}

fn selected(s: &PickerState) -> Option<String> {
    s.selected().map(|t| t.id.clone())
}

// ---- 기준 1: 캐시 목록으로 바로, build_list 정렬·구분선, 체크박스·검색 ----

#[test]
fn rows_use_build_list_order_and_divider() {
    assert_eq!(row_ids(&sample(false)), vec!["A", "B", "C"]);
    assert_eq!(row_ids(&sample(true)), vec!["A", "B", "C", "--", "O"]);
}

#[test]
fn checkbox_toggles_overdue_section() {
    let mut s = sample(false);
    assert!(!s.show_overdue());
    s.set_show_overdue(true);
    assert!(s.show_overdue());
    assert_eq!(row_ids(&s), vec!["A", "B", "C", "--", "O"]);
    s.set_show_overdue(false);
    assert_eq!(row_ids(&s), vec!["A", "B", "C"]);
}

#[test]
fn search_filters_rows() {
    let mut s = sample(true);
    s.set_query("지난");
    assert_eq!(row_ids(&s), vec!["--", "O"]);
    s.set_query("  ");
    assert_eq!(row_ids(&s), vec!["A", "B", "C", "--", "O"]);
}

#[test]
fn empty_cache_shows_loading_then_refreshed_lists() {
    let mut s = PickerState::new(vec![], vec![], false, true, kst());
    assert!(s.loading());
    assert!(s.rows().is_empty());
    assert_eq!(
        s.key(PickerKey::Enter),
        PickerAction::None,
        "빈 목록에서 Enter는 아무 일 없음"
    );
    s.set_lists(vec![task("A", "가", Priority::P1)], vec![]);
    assert!(!s.loading());
    assert_eq!(row_ids(&s), vec!["A"]);
    assert_eq!(selected(&s).as_deref(), Some("A"));
}

#[test]
fn refresh_keeps_selected_task_when_still_present() {
    let mut s = sample(false);
    s.key(PickerKey::Down); // B
    assert_eq!(selected(&s).as_deref(), Some("B"));
    // 새 목록: 앞에 P1 할 일이 하나 더 생겨도 B를 계속 고른 상태
    s.set_lists(
        vec![
            task("Z", "가가", Priority::P1),
            task("A", "가", Priority::P1),
            task("B", "나", Priority::P2),
        ],
        vec![],
    );
    assert_eq!(selected(&s).as_deref(), Some("B"));
    // B가 사라지면 첫 할 일
    s.set_lists(vec![task("A", "가", Priority::P1)], vec![]);
    assert_eq!(selected(&s).as_deref(), Some("A"));
}

// ---- 기준 2: ↑↓, Enter, Esc ----

#[test]
fn first_task_selected_initially() {
    assert_eq!(selected(&sample(true)).as_deref(), Some("A"));
}

#[test]
fn arrows_move_and_skip_divider_and_stop_at_ends() {
    let mut s = sample(true);
    assert_eq!(s.key(PickerKey::Up), PickerAction::None);
    assert_eq!(
        selected(&s).as_deref(),
        Some("A"),
        "맨 위에서 위로 가면 그대로"
    );
    s.key(PickerKey::Down);
    s.key(PickerKey::Down);
    assert_eq!(selected(&s).as_deref(), Some("C"));
    s.key(PickerKey::Down);
    assert_eq!(selected(&s).as_deref(), Some("O"), "구분선을 건너뜀");
    s.key(PickerKey::Down);
    assert_eq!(
        selected(&s).as_deref(),
        Some("O"),
        "맨 아래에서 아래로 가면 그대로"
    );
    s.key(PickerKey::Up);
    assert_eq!(selected(&s).as_deref(), Some("C"), "위로도 구분선을 건너뜀");
}

#[test]
fn enter_starts_selected_task() {
    let mut s = sample(false);
    s.key(PickerKey::Down);
    assert_eq!(
        s.key(PickerKey::Enter),
        PickerAction::Start(task("B", "나", Priority::P2))
    );
}

#[test]
fn esc_closes() {
    let mut s = sample(false);
    assert_eq!(s.key(PickerKey::Esc), PickerAction::Close);
}

#[test]
fn selection_follows_search_filter() {
    let mut s = sample(true);
    s.key(PickerKey::Down); // B
    s.set_query("다"); // C만 남음
    assert_eq!(
        selected(&s).as_deref(),
        Some("C"),
        "고른 할 일이 걸러지면 첫 할 일"
    );
    assert_eq!(
        s.key(PickerKey::Enter),
        PickerAction::Start(task("C", "다", Priority::P3))
    );
    s.set_query("없는말");
    assert_eq!(selected(&s), None);
    assert_eq!(s.key(PickerKey::Enter), PickerAction::None);
}
