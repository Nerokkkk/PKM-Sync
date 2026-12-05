//! 타이머 상태 기계: 순수 함수 `transition(state, event, now) -> (State, Vec<Effect>)`.
//! (작업 카드 6, SDD 4장·6장, TRD 7장)
//! 시계·DB·네트워크를 읽지 않는다. 효과(Effect)는 서비스가 실행한다.

use chrono::{DateTime, Utc};
use pkm_core::source::Task;

use crate::duration_calc::Pause;

/// 일시정지 이유 (`pauses.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseReason {
    Manual,
    Lock,
    ScreenSaver,
    Sleep,
    /// 무입력. `AutoPause.at`은 마지막 입력 시각이고, 상태 기계가 소급 시각을 제한한다.
    Idle,
}

/// 진행 중 세션.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub task: Task,
    pub started_at: DateTime<Utc>,
    /// 일시정지 구간. Paused면 마지막 구간이 열려 있다.
    pub pauses: Vec<Pause>,
    /// 직전 재개 시각 (무입력 소급 제한용).
    pub last_resume: Option<DateTime<Utc>>,
}

/// 확인 팝업을 기다리는 세션.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub session: Session,
    pub ended_at: DateTime<Utc>,
    pub active_seconds: i64,
    pub minutes: u32,
    /// 확인 뒤 이어서 시작할 할 일 (`StopAndStart`).
    pub next: Option<Task>,
}

/// 타이머 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Idle,
    Running(Session),
    Paused(Session),
    Confirming(Pending),
    /// 윈도우·프로그램 종료로 마감됨. 다음 실행 때 복구한다 (다음 카드).
    Closed {
        session: Session,
        ended_at: DateTime<Utc>,
    },
}

/// 타이머 이벤트 (SDD 6장).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimerEvent {
    Start(Task),
    Pause,
    Resume,
    Stop,
    AutoPause {
        reason: PauseReason,
        at: DateTime<Utc>,
    },
    Unlocked,
    ScreenSaverEnded,
    Shutdown {
        at: DateTime<Utc>,
    },
    Confirm {
        minutes: u32,
        complete: bool,
    },
    Discard,
    /// 진행 중 다른 할 일 시작: 종료 확인 뒤 이 할 일을 시작.
    StopAndStart(Task),
}

/// 알림 종류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// "진행 중인 작업 없음".
    NoActiveSession,
    /// "1분 미만이라 기록하지 않았습니다".
    ShortSessionDiscarded,
    /// 자동 일시정지됨.
    AutoPaused {
        reason: PauseReason,
        task_title: String,
    },
    /// "일시정지 중: [할 일]".
    StillPaused { task_title: String },
}

/// 확인 팝업 내용.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmRequest {
    pub task: Task,
    pub active_seconds: i64,
    /// 계산된 분 (팝업 기본값).
    pub minutes: u32,
    /// 반복 할 일이면 완료 체크 문구를 "이번 회차 완료"로.
    pub is_recurring: bool,
    pub next: Option<Task>,
}

/// 전송 대기열에 넣을 항목.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboxItem {
    Comment { task_id: String, content: String },
    CloseTask { task_id: String },
}

/// 서비스가 실행할 효과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// 세션 생성, `active_session` 기록.
    SessionStarted {
        task: Task,
        started_at: DateTime<Utc>,
    },
    /// `pauses` 행 추가.
    PauseStarted {
        at: DateTime<Utc>,
        reason: PauseReason,
    },
    /// 열린 `pauses` 행의 `end_at` 기록.
    PauseEnded {
        at: DateTime<Utc>,
    },
    /// 세션 마감 기록 (`ended_at`, 열린 구간을 닫은 일시정지 목록, 계산된 초).
    SessionEnded {
        ended_at: DateTime<Utc>,
        pauses: Vec<Pause>,
        active_seconds: i64,
    },
    /// 60초 미만 자동 버림: `status=discarded`, outbox 없음.
    AutoDiscarded {
        active_seconds: i64,
    },
    /// 종료로 마감: `status=auto_closed`.
    AutoClosed {
        ended_at: DateTime<Utc>,
        pauses: Vec<Pause>,
    },
    /// 확정: `confirmed_minutes` 저장.
    Confirmed {
        minutes: u32,
        complete: bool,
    },
    /// 사용자 버리기: `status=discarded`, outbox 없음.
    Discarded,
    EnqueueOutbox(OutboxItem),
    Notify {
        notice: Notice,
        persistent: bool,
    },
    OpenConfirmDialog(ConfirmRequest),
    /// Confirming 중 단축키: 팝업을 앞으로.
    FocusConfirmDialog,
    /// "현재 작업을 종료하고 [할 일]을 시작할까요?"
    AskStopAndStart(Task),
}

/// 실제 작업시간 댓글 문구.
pub fn comment_text(_minutes: u32) -> String {
    todo!("구현: 개발자")
}

/// 상태 전이. 같은 입력이면 항상 같은 결과.
pub fn transition(_state: &State, _event: TimerEvent, _now: DateTime<Utc>) -> (State, Vec<Effect>) {
    todo!("구현: 개발자")
}
