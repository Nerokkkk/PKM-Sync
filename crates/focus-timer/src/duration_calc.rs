//! 실제 작업시간 계산 순수 함수. (작업 카드 5, TRD 7장, SDD 4장·11장)
//! 시계를 직접 읽지 않는다. 모든 시각은 UTC 인자로 받는다.

use chrono::{DateTime, Duration, Utc};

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
/// 구간은 [start, end] 안쪽만 세고, 겹친 구간은 합집합으로 세어 같은 시간을 두 번 빼지 않는다.
/// 결과는 0 이상.
pub fn active_seconds(start: DateTime<Utc>, end: DateTime<Utc>, pauses: &[Pause]) -> i64 {
    if end <= start {
        return 0;
    }
    let mut spans: Vec<(DateTime<Utc>, DateTime<Utc>)> = pauses
        .iter()
        .map(|p| (p.start.max(start), p.end.unwrap_or(end).min(end)))
        .filter(|(from, to)| from < to)
        .collect();
    spans.sort();

    // 구간마다 초로 내리면 소수 초가 사라져 일시정지가 줄고 실제 시간이 부푼다. 끝에서 한 번만 내린다.
    let mut paused = Duration::zero();
    let mut current: Option<(DateTime<Utc>, DateTime<Utc>)> = None;
    for (from, to) in spans {
        current = match current {
            Some((cur_from, cur_to)) if from <= cur_to => Some((cur_from, cur_to.max(to))),
            Some((cur_from, cur_to)) => {
                paused += cur_to - cur_from;
                Some((from, to))
            }
            None => Some((from, to)),
        };
    }
    if let Some((from, to)) = current {
        paused += to - from;
    }
    ((end - start) - paused).num_seconds().max(0)
}

/// 초 → 기록 분. 반올림(30초 이상 올림), 최소 1분.
pub fn to_minutes(seconds: i64) -> u32 {
    let rounded = seconds.max(0).saturating_add(30) / 60;
    u32::try_from(rounded).unwrap_or(u32::MAX).max(1)
}

/// 60초 미만이면 자동 버림.
pub fn is_auto_discard(active_seconds: i64) -> bool {
    active_seconds < 60
}

/// 무입력 일시정지의 시작 시각 = max(마지막 입력, 세션 시작, 직전 재개).
/// 마지막 입력이 세션 시작이나 직전 재개보다 앞서도 그 앞으로 소급하지 않는다.
pub fn idle_pause_start(
    last_input: DateTime<Utc>,
    session_start: DateTime<Utc>,
    last_resume: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    let start = last_input.max(session_start);
    last_resume.map_or(start, |resume| start.max(resume))
}

/// 마감 시각. 일시정지 중(`open_pause_start`가 있음)이면 그 시작 시각,
/// 아니면 Stop·Shutdown은 `at`, Recovery는 마지막 하트비트.
pub fn close_at(reason: CloseReason, open_pause_start: Option<DateTime<Utc>>) -> DateTime<Utc> {
    open_pause_start.unwrap_or(match reason {
        CloseReason::Stop { at } | CloseReason::Shutdown { at } => at,
        CloseReason::Recovery { last_heartbeat } => last_heartbeat,
    })
}

/// 세션을 마감한다: 마감 시각을 정하고, 열린 일시정지를 그 시각으로 닫고, 실제 시간과 판정을 낸다.
pub fn close_session(start: DateTime<Utc>, pauses: &[Pause], reason: CloseReason) -> Closed {
    // 열린 구간은 일시정지 중이라는 뜻이다. 둘 이상이면(비정상 입력) 가장 이른 시작을 쓴다.
    let open_pause_start = pauses
        .iter()
        .filter(|p| p.end.is_none())
        .map(|p| p.start)
        .min();
    let end = close_at(reason, open_pause_start);
    let pauses: Vec<Pause> = pauses
        .iter()
        .map(|p| Pause {
            start: p.start,
            // 열린 구간의 시작이 마감보다 늦은 비정상 입력에서도 끝이 시작보다 앞서지 않게 한다.
            end: Some(p.end.unwrap_or_else(|| p.start.max(end))),
        })
        .collect();
    let active = active_seconds(start, end, &pauses);
    let outcome = if is_auto_discard(active) {
        Outcome::AutoDiscard
    } else {
        Outcome::Record {
            minutes: to_minutes(active),
        }
    };
    Closed {
        end,
        pauses,
        active_seconds: active,
        outcome,
    }
}
