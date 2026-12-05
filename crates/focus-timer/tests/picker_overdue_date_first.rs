//! 작업 카드 10 설계 결정: 기한 지난 목록은 중요도 다음에 날짜를 먼저 비교한다 (SDD 8장).
//! "시각 없는 것은 뒤" 규칙은 같은 날짜 안에서만 적용한다.

use chrono::{FixedOffset, NaiveDate};
use focus_timer::picker::{build_list, PickerRow};
use pkm_core::source::{Due, DueTime, Priority, Task};

fn kst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn task(id: &str, due: Due) -> Task {
    Task {
        id: id.into(),
        title: "가".into(),
        project_id: "p".into(),
        priority: Priority::P1,
        due: Some(due),
        planned_minutes: None,
    }
}

#[test]
fn overdue_older_date_first_even_when_untimed() {
    // 같은 중요도: P1 12-01(시각 없음)이 P1 12-03 10:00보다 먼저다.
    let untimed_old = task(
        "d1-untimed",
        Due {
            date: day(1),
            time: None,
            is_recurring: false,
        },
    );
    let timed_new = task(
        "d3-10",
        Due {
            date: day(3),
            time: Some(DueTime::Floating(day(3).and_hms_opt(10, 0, 0).unwrap())),
            is_recurring: false,
        },
    );
    let rows = build_list(&[], &[timed_new, untimed_old], true, "", kst());
    let ids: Vec<&str> = rows
        .iter()
        .filter_map(|r| match r {
            PickerRow::Task(t) => Some(t.id.as_str()),
            PickerRow::Divider => None,
        })
        .collect();
    assert_eq!(ids, vec!["d1-untimed", "d3-10"]);
}
