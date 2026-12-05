//! 상태 기계 테스트 공통 준비: 할 일, 시각, 이벤트 연쇄 실행, 효과 찾기. (작업 카드 6)
#![allow(dead_code)] // 테스트 파일마다 쓰는 도우미가 다르다.

pub mod db;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use focus_timer::state_machine::{transition, Effect, State, TimerEvent};
use pkm_core::source::{Due, Priority, Task};

/// 기준 시각. 실제 현재 시각과 멀리 떨어뜨려 시계를 읽으면 드러나게 한다.
pub fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + Duration::seconds(sec)
}

pub fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("할 일 {id}"),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

pub fn recurring_task(id: &str) -> Task {
    Task {
        due: Some(Due {
            date: NaiveDate::from_ymd_opt(2031, 3, 9).unwrap(),
            time: None,
            is_recurring: true,
        }),
        ..task(id)
    }
}

/// (이벤트, 시각) 연쇄를 Idle부터 적용한 최종 상태.
pub fn run(steps: Vec<(TimerEvent, i64)>) -> State {
    steps
        .into_iter()
        .fold(State::Idle, |s, (e, at)| transition(&s, e, t(at)).0)
}

/// 0초에 할 일 A를 시작한 Running 상태.
pub fn running() -> State {
    run(vec![(TimerEvent::Start(task("A")), 0)])
}

/// 0초 시작, `pause_at`초에 수동 일시정지한 Paused 상태.
pub fn paused_at(pause_at: i64) -> State {
    run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Pause, pause_at),
    ])
}

/// 0초 시작, `stop_at`초에 Stop해 Confirming이 된 상태.
pub fn confirming(stop_at: i64) -> State {
    run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Stop, stop_at),
    ])
}

/// 0초에 A 시작, `at`초에 B로 StopAndStart해 Confirming(next = B)이 된 상태.
pub fn confirming_with_next(at: i64) -> State {
    run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::StopAndStart(task("B")), at),
    ])
}

pub fn find<T>(effects: &[Effect], f: impl Fn(&Effect) -> Option<T>) -> Option<T> {
    effects.iter().find_map(f)
}

pub fn has(effects: &[Effect], f: impl Fn(&Effect) -> bool) -> bool {
    effects.iter().any(f)
}

pub fn is_running_with(state: &State, task_id: &str) -> bool {
    matches!(state, State::Running(s) if s.task.id == task_id)
}
