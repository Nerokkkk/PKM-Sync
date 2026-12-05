//! 작업 카드 10 테스트: 할 일 선택 목록 정렬·구분선·중복 제거·검색 (기준 1~7).
//! 순수 함수만 부른다. 로컬 시간대는 인자로 준다.

use chrono::{FixedOffset, NaiveDate, TimeZone, Utc};
use focus_timer::picker::{build_list, PickerRow};
use pkm_core::source::{Due, DueTime, Priority, Task};

fn kst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}

fn est() -> FixedOffset {
    FixedOffset::west_opt(5 * 3600).unwrap()
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn base(id: &str, title: &str, p: Priority) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        project_id: "p".into(),
        priority: p,
        due: None,
        planned_minutes: None,
    }
}

/// 날짜만 있는 할 일.
fn dated(id: &str, title: &str, p: Priority, d: u32) -> Task {
    Task {
        due: Some(Due {
            date: day(d),
            time: None,
            is_recurring: false,
        }),
        ..base(id, title, p)
    }
}

/// 떠 있는 시각 (시간대 없음).
fn floating(id: &str, title: &str, p: Priority, d: u32, h: u32, m: u32) -> Task {
    Task {
        due: Some(Due {
            date: day(d),
            time: Some(DueTime::Floating(day(d).and_hms_opt(h, m, 0).unwrap())),
            is_recurring: false,
        }),
        ..base(id, title, p)
    }
}

/// 고정 시각 (UTC). Due.date는 카드 3 규칙대로 로컬 날짜지만 여기서는 비교에 쓰지 않는다.
fn fixed_utc(id: &str, title: &str, p: Priority, d: u32, h: u32, m: u32) -> Task {
    Task {
        due: Some(Due {
            date: day(d),
            time: Some(DueTime::Fixed(
                Utc.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap(),
            )),
            is_recurring: false,
        }),
        ..base(id, title, p)
    }
}

/// 목록을 id와 구분선("--")으로 바꿔 비교하기 쉽게 한다.
fn ids(rows: &[PickerRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            PickerRow::Task(t) => t.id.clone(),
            PickerRow::Divider => "--".into(),
        })
        .collect()
}

fn today_only(today: &[Task]) -> Vec<String> {
    ids(&build_list(today, &[], false, "", kst()))
}

// ---- 기준 1: 오늘 목록 정렬 ----

#[test]
fn today_sorted_by_priority_first() {
    let list = [
        floating("p4", "가", Priority::P4, 5, 9, 0),
        floating("p2", "가", Priority::P2, 5, 9, 0),
        floating("p1", "가", Priority::P1, 5, 9, 0),
        floating("p3", "가", Priority::P3, 5, 9, 0),
    ];
    assert_eq!(today_only(&list), vec!["p1", "p2", "p3", "p4"]);
}

#[test]
fn same_priority_sorted_by_time_then_untimed_last() {
    let list = [
        dated("none-b", "나", Priority::P2, 5),
        floating("t15", "다", Priority::P2, 5, 15, 0),
        dated("none-a", "가", Priority::P2, 5),
        floating("t09", "라", Priority::P2, 5, 9, 30),
        base("nodue", "가나", Priority::P2),
    ];
    // 시각 있는 것 이른 순 → 시각 없는 것(날짜만·예정 없음) 가나다순
    assert_eq!(
        today_only(&list),
        vec!["t09", "t15", "none-a", "nodue", "none-b"]
    );
}

#[test]
fn untimed_higher_priority_still_before_timed_lower_priority() {
    let list = [
        floating("p2-timed", "가", Priority::P2, 5, 8, 0),
        dated("p1-untimed", "하", Priority::P1, 5),
    ];
    assert_eq!(today_only(&list), vec!["p1-untimed", "p2-timed"]);
}

#[test]
fn same_time_sorted_by_title_case_insensitive() {
    let list = [
        floating("banana", "Banana", Priority::P1, 5, 10, 0),
        floating("나", "나무", Priority::P1, 5, 10, 0),
        floating("apple", "apple", Priority::P1, 5, 10, 0),
        floating("가", "가방", Priority::P1, 5, 10, 0),
    ];
    // 대소문자 무시: apple < Banana. 한글 음절은 유니코드 순 = 가나다순
    assert_eq!(today_only(&list), vec!["apple", "banana", "가", "나"]);
}

// ---- 기준 2: 기한 지난 목록은 날짜까지 포함해 비교 ----

fn overdue_only(overdue: &[Task]) -> Vec<String> {
    let rows = build_list(&[], overdue, true, "", kst());
    ids(&rows).into_iter().filter(|s| s != "--").collect()
}

#[test]
fn overdue_timed_compares_date_and_time_oldest_first() {
    let list = [
        floating("d3-08", "가", Priority::P2, 3, 8, 0),
        floating("d1-20", "가", Priority::P2, 1, 20, 0),
        floating("d3-07", "가", Priority::P2, 3, 7, 0),
    ];
    assert_eq!(overdue_only(&list), vec!["d1-20", "d3-07", "d3-08"]);
}

#[test]
fn overdue_dated_compares_date_oldest_first() {
    let list = [
        dated("d4", "가", Priority::P1, 4),
        dated("d2", "나", Priority::P1, 2),
        dated("d3", "가", Priority::P1, 3),
    ];
    assert_eq!(overdue_only(&list), vec!["d2", "d3", "d4"]);
}

#[test]
fn overdue_same_date_timed_before_untimed_and_priority_first() {
    let list = [
        dated("p2-d3-none", "가", Priority::P2, 3),
        floating("p2-d3-10", "나", Priority::P2, 3, 10, 0),
        floating("p1-d4-10", "다", Priority::P1, 4, 10, 0),
    ];
    assert_eq!(
        overdue_only(&list),
        vec!["p1-d4-10", "p2-d3-10", "p2-d3-none"]
    );
}

// ---- 기준 3: 체크박스와 구분선 ----

#[test]
fn overdue_hidden_when_unchecked() {
    let today = [floating("t", "가", Priority::P1, 5, 9, 0)];
    let overdue = [dated("o", "나", Priority::P1, 3)];
    assert_eq!(
        ids(&build_list(&today, &overdue, false, "", kst())),
        vec!["t"]
    );
}

#[test]
fn checked_shows_today_divider_overdue() {
    let today = [
        floating("t2", "나", Priority::P2, 5, 9, 0),
        floating("t1", "가", Priority::P1, 5, 9, 0),
    ];
    let overdue = [
        dated("o2", "나", Priority::P1, 4),
        dated("o1", "가", Priority::P1, 2),
    ];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "", kst())),
        vec!["t1", "t2", "--", "o1", "o2"]
    );
}

#[test]
fn no_divider_when_no_overdue() {
    let today = [floating("t", "가", Priority::P1, 5, 9, 0)];
    assert_eq!(ids(&build_list(&today, &[], true, "", kst())), vec!["t"]);
}

#[test]
fn divider_first_when_today_empty_but_overdue_present() {
    let overdue = [dated("o", "가", Priority::P1, 2)];
    assert_eq!(
        ids(&build_list(&[], &overdue, true, "", kst())),
        vec!["--", "o"]
    );
}

// ---- 기준 4: 같은 id는 오늘 목록에만 ----

#[test]
fn picker_dedup_today_overdue() {
    let today = [floating("same", "가", Priority::P1, 5, 9, 0)];
    let overdue = [
        dated("same", "가", Priority::P1, 3),
        dated("other", "나", Priority::P1, 3),
    ];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "", kst())),
        vec!["same", "--", "other"]
    );
}

#[test]
fn dedup_drops_divider_when_only_duplicates_were_overdue() {
    let today = [floating("same", "가", Priority::P1, 5, 9, 0)];
    let overdue = [dated("same", "가", Priority::P1, 3)];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "", kst())),
        vec!["same"]
    );
}

// ---- 기준 5: 검색 ----

#[test]
fn search_filters_visible_titles_case_and_space_insensitive() {
    let today = [
        floating("a", "Weekly Report 작성", Priority::P1, 5, 9, 0),
        floating("b", "장보기", Priority::P1, 5, 10, 0),
    ];
    let overdue = [dated("c", "월간 REPORT 정리", Priority::P1, 3)];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "  report ", kst())),
        vec!["a", "--", "c"]
    );
    assert_eq!(
        ids(&build_list(&today, &overdue, false, "REPORT", kst())),
        vec!["a"]
    );
}

#[test]
fn search_removing_all_overdue_removes_divider() {
    let today = [floating("a", "보고서", Priority::P1, 5, 9, 0)];
    let overdue = [dated("c", "장보기", Priority::P1, 3)];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "보고", kst())),
        vec!["a"]
    );
}

#[test]
fn blank_search_does_not_filter() {
    let today = [floating("a", "보고서", Priority::P1, 5, 9, 0)];
    let overdue = [dated("c", "장보기", Priority::P1, 3)];
    assert_eq!(
        ids(&build_list(&today, &overdue, true, "   ", kst())),
        vec!["a", "--", "c"]
    );
}

#[test]
fn search_with_no_match_returns_empty() {
    let today = [floating("a", "보고서", Priority::P1, 5, 9, 0)];
    assert!(build_list(&today, &[], true, "없는말", kst()).is_empty());
}

// ---- 기준 6: 떠 있는 시각은 그대로, 고정 시각은 로컬로 ----

#[test]
fn fixed_time_converted_to_given_local_offset() {
    // 떠 있는 14:00 대 고정 05:30Z
    let list = [
        fixed_utc("fixed", "가", Priority::P1, 5, 5, 30),
        floating("float", "나", Priority::P1, 5, 14, 0),
    ];
    // +09:00: 고정 = 14:30 → 떠 있는 14:00이 먼저
    assert_eq!(
        ids(&build_list(&list, &[], false, "", kst())),
        vec!["float", "fixed"]
    );
    // −05:00: 고정 = 00:30 → 고정이 먼저
    assert_eq!(
        ids(&build_list(&list, &[], false, "", est())),
        vec!["fixed", "float"]
    );
}

#[test]
fn fixed_overdue_compared_with_local_date() {
    // 고정 12-03 23:00Z는 +09:00에서 12-04 08:00 → 떠 있는 12-04 07:00보다 늦다
    let list = [
        fixed_utc("fixed", "가", Priority::P1, 3, 23, 0),
        floating("float", "나", Priority::P1, 4, 7, 0),
    ];
    let rows = build_list(&[], &list, true, "", kst());
    assert_eq!(ids(&rows), vec!["--", "float", "fixed"]);
    // −05:00에서는 12-03 18:00 → 고정이 먼저
    let rows = build_list(&[], &list, true, "", est());
    assert_eq!(ids(&rows), vec!["--", "fixed", "float"]);
}

// ---- 기준 7: 순수·안정 ----

#[test]
fn equal_keys_keep_input_order() {
    // 중요도·시각·제목(대소문자 무시)이 모두 같으면 입력 순서를 지킨다.
    let a = [
        floating("first", "같은 제목", Priority::P1, 5, 9, 0),
        floating("second", "같은 제목", Priority::P1, 5, 9, 0),
        floating("third", "같은 제목", Priority::P1, 5, 9, 0),
    ];
    assert_eq!(today_only(&a), vec!["first", "second", "third"]);
    let b = [
        floating("upper", "Task", Priority::P1, 5, 9, 0),
        floating("lower", "task", Priority::P1, 5, 9, 0),
    ];
    assert_eq!(today_only(&b), vec!["upper", "lower"]);
}

#[test]
fn same_input_same_output() {
    let today = [
        floating("t2", "나", Priority::P2, 5, 9, 0),
        dated("t3", "다", Priority::P2, 5),
        floating("t1", "가", Priority::P1, 5, 9, 0),
    ];
    let overdue = [
        dated("o1", "가", Priority::P3, 2),
        dated("t1", "가", Priority::P1, 2),
    ];
    let a = build_list(&today, &overdue, true, "", kst());
    let b = build_list(&today, &overdue, true, "", kst());
    assert_eq!(a, b);
    assert_eq!(ids(&a), vec!["t1", "t2", "t3", "--", "o1"]);
    // 입력 목록의 Task 값이 그대로 담긴다
    assert_eq!(a[0], PickerRow::Task(today[2].clone()));
}
