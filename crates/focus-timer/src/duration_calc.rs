//! 실제 작업시간 계산 순수 함수. (작업 카드 5, TRD 7장, SDD 4장·11장)
//! 시계를 직접 읽지 않는다. 모든 시각은 UTC 인자로 받는다.

use chrono::{DateTime, Utc};

/// 일시정지 구간. `end`가 `None`이면 아직 끝나지 않은 구간.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
    pub start: DateTime<Utc>,
    pub end: Option<DateTime<Utc>>,
}

/// 세션을 마감하는 이유와 그 시각.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    /// 정상 종료(Stop, StopAndStart). `at` = 이벤트 시각.
    Stop { at: DateTime<Utc> },
    /// 윈도우 종료·프로그램 종료. `at` = 종료 이벤트 시각.
    Shutdown { at: DateTime<Utc> },
    /// 비정상 종료 뒤 다음 실행에서 복구.
    Recovery { last_heartbeat: DateTime<Utc> },
}

/// 마감 판정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 기록한다. 확인 팝업의 기본값(분).
    Record { minutes: u32 },
    /// 일시정지를 뺀 시간이 60초 미만이라 자동 버림.
    AutoDiscard,
}

/// 마감한 세션의 계산 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    /// 마감 시각 (`ended_at`).
    pub end: DateTime<Utc>,
    /// 열린 구간을 `end`로 닫은 일시정지 목록.
    pub pauses: Vec<Pause>,
    /// 일시정지를 뺀 실제 시간(초). 음수가 아니다.
    pub active_seconds: i64,
    pub outcome: Outcome,
}

/// 실제 시간(초) = (end − start) − Σ(일시정지 구간). 열린 구간은 `end`로 닫는다.
/// 구간은 [start, end] 안쪽만 센다. 결과는 0 이상.
pub fn active_seconds(_start: DateTime<Utc>, _end: DateTime<Utc>, _pauses: &[Pause]) -> i64 {
    todo!("구현: 개발자")
}

/// 초 → 기록 분. 반올림(30초 이상 올림), 최소 1분.
pub fn to_minutes(_seconds: i64) -> u32 {
    todo!("구현: 개발자")
}

/// 60초 미만이면 자동 버림.
pub fn is_auto_discard(_active_seconds: i64) -> bool {
    todo!("구현: 개발자")
}

/// 무입력 일시정지의 시작 시각 = max(마지막 입력, 세션 시작, 직전 재개).
pub fn idle_pause_start(
    _last_input: DateTime<Utc>,
    _session_start: DateTime<Utc>,
    _last_resume: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    todo!("구현: 개발자")
}

/// 마감 시각. 일시정지 중(`open_pause_start`가 있음)이면 그 시작 시각,
/// 아니면 Stop·Shutdown은 `at`, Recovery는 마지막 하트비트.
pub fn close_at(_reason: CloseReason, _open_pause_start: Option<DateTime<Utc>>) -> DateTime<Utc> {
    todo!("구현: 개발자")
}

/// 세션을 마감한다: 마감 시각을 정하고, 열린 일시정지를 그 시각으로 닫고, 실제 시간과 판정을 낸다.
pub fn close_session(_start: DateTime<Utc>, _pauses: &[Pause], _reason: CloseReason) -> Closed {
    todo!("구현: 개발자")
}
