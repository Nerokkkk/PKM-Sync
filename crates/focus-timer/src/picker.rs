//! 할 일 선택 팝업 목록: 정렬·구분선·중복 제거·검색. 순수 함수. (작업 카드 10, PRD 5-2, SDD 8장, TRD 5장)

use std::collections::HashSet;

use chrono::{FixedOffset, NaiveDate, NaiveTime};
use pkm_core::source::{DueTime, Priority, Task};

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
///
/// 오늘 목록 → (기한 지난 항목이 남으면) 구분선 → 기한 지난 목록 순이다.
/// 같은 id가 두 목록에 있으면 오늘 목록에만 남긴다. 정렬은 안정적이라 키가 모두 같으면 입력 순서를 지킨다.
pub fn build_list(
    today: &[Task],
    overdue: &[Task],
    show_overdue: bool,
    query: &str,
    local: FixedOffset,
) -> Vec<PickerRow> {
    let query = query.trim().to_lowercase();
    let matches = |t: &&Task| query.is_empty() || t.title.to_lowercase().contains(&query);

    let mut shown_today: Vec<&Task> = today.iter().filter(matches).collect();
    shown_today.sort_by_cached_key(|t| today_key(t, local));
    let mut rows: Vec<PickerRow> = shown_today
        .into_iter()
        .map(|t| PickerRow::Task(t.clone()))
        .collect();

    if show_overdue {
        let today_ids: HashSet<&str> = today.iter().map(|t| t.id.as_str()).collect();
        let mut shown: Vec<&Task> = overdue
            .iter()
            .filter(|t| !today_ids.contains(t.id.as_str()))
            .filter(matches)
            .collect();
        shown.sort_by_cached_key(|t| overdue_key(t, local));
        if !shown.is_empty() {
            rows.push(PickerRow::Divider);
            rows.extend(shown.into_iter().map(|t| PickerRow::Task(t.clone())));
        }
    }
    rows
}

/// 중요도 순서: P1이 가장 앞.
fn priority_rank(priority: Priority) -> u8 {
    match priority {
        Priority::P1 => 1,
        Priority::P2 => 2,
        Priority::P3 => 3,
        Priority::P4 => 4,
    }
}

/// 예정 시각의 로컬 값. 떠 있는 시각은 그대로, 고정 시각은 `local`로 바꾼다. 시각이 없으면 `None`.
fn local_time(task: &Task, local: FixedOffset) -> Option<(NaiveDate, NaiveTime)> {
    let at = match task.due.as_ref()?.time? {
        DueTime::Floating(at) => at,
        DueTime::Fixed(at) => at.with_timezone(&local).naive_local(),
    };
    Some((at.date(), at.time()))
}

/// 시각이 없는 할 일은 같은 순위 안에서 시각 있는 할 일 뒤에 두고, 제목(대소문자 무시)으로 가른다.
type TimeKey = (bool, Option<NaiveTime>, String);

fn time_key(task: &Task, local: FixedOffset) -> TimeKey {
    let time = local_time(task, local).map(|(_, time)| time);
    (time.is_none(), time, task.title.to_lowercase())
}

/// 오늘 목록: 중요도 → 예정 시각(없으면 뒤) → 제목.
fn today_key(task: &Task, local: FixedOffset) -> (u8, TimeKey) {
    (priority_rank(task.priority), time_key(task, local))
}

/// 기한 지난 목록: 중요도 → 날짜(오래된 것 먼저) → 예정 시각(같은 날짜 안에서 없으면 뒤) → 제목.
/// 날짜는 시각이 있으면 로컬로 바꾼 날짜, 없으면 `due.date`. 예정 자체가 없으면 맨 뒤다.
fn overdue_key(task: &Task, local: FixedOffset) -> (u8, bool, Option<NaiveDate>, TimeKey) {
    let date = local_time(task, local)
        .map(|(date, _)| date)
        .or_else(|| task.due.as_ref().map(|d| d.date));
    (
        priority_rank(task.priority),
        date.is_none(),
        date,
        time_key(task, local),
    )
}
