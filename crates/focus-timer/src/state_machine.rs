//! 타이머 상태 기계: 순수 함수 `transition(state, event, now) -> (State, Vec<Effect>)`.
//! (작업 카드 6, SDD 4장·6장, TRD 7장)
//! 시계·DB·네트워크를 읽지 않는다. 효과(Effect)는 서비스가 실행한다.

use chrono::{DateTime, Utc};
use pkm_core::source::Task;

use crate::duration_calc::{close_session, idle_pause_start, CloseReason, Closed, Outcome, Pause};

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
    /// 일시정지 중에 종료했는지. [취소]하면 일시정지로 돌아간다.
    pub was_paused: bool,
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
    /// 확인 팝업 [취소]: 종료를 취소하고 같은 세션으로 돌아간다 (Master 요청, 작업 카드 14).
    /// 일시정지 중에 종료했으면 일시정지로, 아니면 진행 중으로. 보관한 다음 할 일은 버린다.
    Cancel,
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
    /// "[할 일] 시작" (Master 요청 B). 아래 네 가지 상태 알림은 서비스가 전이 전후 상태로 만든다.
    Started { task_title: String },
    /// "[할 일] 일시정지 (작업 N분)". `minutes`는 툴팁과 같은 내림 분.
    Paused { task_title: String, minutes: u32 },
    /// "[할 일] 재개".
    Resumed { task_title: String },
    /// "[할 일] 종료 - 기록을 확인해 주세요". 확인 팝업과 함께 낸다.
    Stopped { task_title: String },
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
    /// 종료 취소: 마감한 세션을 다시 진행 중(`paused`면 일시정지)으로 되돌린다.
    /// `ended_at`을 지우고, 일시정지로 돌아가면 마지막 구간을 다시 연다.
    SessionReopened {
        paused: bool,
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

impl Effect {
    /// 이 효과가 DB에 쓰는지. 알림·팝업·질문처럼 화면만 다루는 효과는 `false`.
    /// 새 효과를 만들면 여기서 정해야 하도록 `_` 없이 모두 나열한다.
    pub fn writes_db(&self) -> bool {
        match self {
            Effect::SessionStarted { .. }
            | Effect::PauseStarted { .. }
            | Effect::PauseEnded { .. }
            | Effect::SessionEnded { .. }
            | Effect::SessionReopened { .. }
            | Effect::AutoDiscarded { .. }
            | Effect::AutoClosed { .. }
            | Effect::Confirmed { .. }
            | Effect::Discarded
            | Effect::EnqueueOutbox(_) => true,
            Effect::Notify { .. }
            | Effect::OpenConfirmDialog(_)
            | Effect::FocusConfirmDialog
            | Effect::AskStopAndStart(_) => false,
        }
    }
}

/// 실제 작업시간 댓글 문구.
pub fn comment_text(minutes: u32) -> String {
    format!("실제 작업시간: {minutes}분")
}

type Step = (State, Vec<Effect>);

/// 상태 전이. 같은 입력이면 항상 같은 결과.
/// 표에 없는 조합은 상태를 그대로 두고 효과를 내지 않는다.
pub fn transition(state: &State, event: TimerEvent, now: DateTime<Utc>) -> (State, Vec<Effect>) {
    match state {
        State::Idle => from_idle(event, now),
        State::Running(session) => from_running(state, session, event, now),
        State::Paused(session) => from_paused(state, session, event, now),
        State::Confirming(pending) => from_confirming(state, pending, event, now),
        State::Closed { .. } => unchanged(state),
    }
}

fn unchanged(state: &State) -> Step {
    (state.clone(), vec![])
}

fn notify(notice: Notice, persistent: bool) -> Effect {
    Effect::Notify { notice, persistent }
}

fn start_session(task: Task, now: DateTime<Utc>) -> Step {
    let session = Session {
        task: task.clone(),
        started_at: now,
        pauses: vec![],
        last_resume: None,
    };
    let effect = Effect::SessionStarted {
        task,
        started_at: now,
    };
    (State::Running(session), vec![effect])
}

fn from_idle(event: TimerEvent, now: DateTime<Utc>) -> Step {
    match event {
        // 진행 중인 세션이 없으면 "종료하고 시작" 질문 없이 바로 시작한다.
        TimerEvent::Start(task) | TimerEvent::StopAndStart(task) => start_session(task, now),
        TimerEvent::Pause | TimerEvent::Resume | TimerEvent::Stop => {
            (State::Idle, vec![notify(Notice::NoActiveSession, false)])
        }
        _ => (State::Idle, vec![]),
    }
}

fn from_running(state: &State, session: &Session, event: TimerEvent, now: DateTime<Utc>) -> Step {
    match event {
        TimerEvent::Pause => pause(session, now, PauseReason::Manual, false),
        TimerEvent::AutoPause { reason, at } => {
            let start = if reason == PauseReason::Idle {
                idle_pause_start(at, session.started_at, session.last_resume)
            } else {
                at
            };
            pause(session, start, reason, true)
        }
        _ => from_active(state, session, event, now),
    }
}

fn from_paused(state: &State, session: &Session, event: TimerEvent, now: DateTime<Utc>) -> Step {
    match event {
        TimerEvent::Resume => resume(session, now),
        TimerEvent::Unlocked | TimerEvent::ScreenSaverEnded => (
            state.clone(),
            vec![notify(
                Notice::StillPaused {
                    task_title: session.task.title.clone(),
                },
                true,
            )],
        ),
        _ => from_active(state, session, event, now),
    }
}

/// Running과 Paused가 같게 처리하는 이벤트: 다른 할 일 시작, 종료, 종료 후 시작, 프로그램·윈도우 종료.
fn from_active(state: &State, session: &Session, event: TimerEvent, now: DateTime<Utc>) -> Step {
    match event {
        TimerEvent::Start(other) => (state.clone(), vec![Effect::AskStopAndStart(other)]),
        TimerEvent::Stop => stop(session, now, None),
        TimerEvent::StopAndStart(other) => stop(session, now, Some(other)),
        TimerEvent::Shutdown { at } => shutdown(session, at),
        _ => unchanged(state),
    }
}

fn pause(session: &Session, start: DateTime<Utc>, reason: PauseReason, auto: bool) -> Step {
    let mut paused = session.clone();
    paused.pauses.push(Pause { start, end: None });
    let mut effects = vec![Effect::PauseStarted { at: start, reason }];
    if auto {
        let notice = Notice::AutoPaused {
            reason,
            task_title: session.task.title.clone(),
        };
        effects.push(notify(notice, true));
    }
    (State::Paused(paused), effects)
}

fn resume(session: &Session, now: DateTime<Utc>) -> Step {
    let mut running = session.clone();
    // 시계가 뒤로 밀려 now가 열린 구간 시작보다 앞서면 구간 시작으로 보정한다.
    // 구간 끝, last_resume, 효과의 시각이 모두 같은 값이어야 서비스 기록과 상태가 어긋나지 않는다.
    let at = running
        .pauses
        .iter()
        .filter(|p| p.end.is_none())
        .map(|p| p.start)
        .fold(now, DateTime::max);
    for p in running.pauses.iter_mut().filter(|p| p.end.is_none()) {
        p.end = Some(at);
    }
    running.last_resume = Some(at);
    (State::Running(running), vec![Effect::PauseEnded { at }])
}

fn calc_stop(session: &Session, now: DateTime<Utc>) -> Closed {
    close_session(
        session.started_at,
        &session.pauses,
        CloseReason::Stop { at: now },
    )
}

/// 종료. 일시정지를 뺀 시간이 60초 미만이면 자동 버림, 아니면 확인 팝업.
/// `next`는 종료 뒤 시작할 할 일(`StopAndStart`)이다.
fn stop(session: &Session, now: DateTime<Utc>, next: Option<Task>) -> Step {
    let closed = calc_stop(session, now);
    let mut effects = vec![Effect::SessionEnded {
        ended_at: closed.end,
        pauses: closed.pauses.clone(),
        active_seconds: closed.active_seconds,
    }];
    match closed.outcome {
        Outcome::AutoDiscard => {
            effects.push(Effect::AutoDiscarded {
                active_seconds: closed.active_seconds,
            });
            effects.push(notify(Notice::ShortSessionDiscarded, false));
            let Some(task) = next else {
                return (State::Idle, effects);
            };
            let (state, started) = start_session(task, now);
            effects.extend(started);
            (state, effects)
        }
        Outcome::Record { minutes } => {
            let ended_session = Session {
                pauses: closed.pauses,
                ..session.clone()
            };
            effects.push(Effect::OpenConfirmDialog(ConfirmRequest {
                task: session.task.clone(),
                active_seconds: closed.active_seconds,
                minutes,
                is_recurring: session.task.due.as_ref().is_some_and(|d| d.is_recurring),
                next: next.clone(),
            }));
            let pending = Pending {
                session: ended_session,
                ended_at: closed.end,
                active_seconds: closed.active_seconds,
                minutes,
                next,
                was_paused: session.pauses.iter().any(|p| p.end.is_none()),
            };
            (State::Confirming(pending), effects)
        }
    }
}

/// 윈도우·프로그램 종료. 일시정지 중이면 마감은 일시정지 시작 시각이다.
fn shutdown(session: &Session, at: DateTime<Utc>) -> Step {
    let closed = close_session(
        session.started_at,
        &session.pauses,
        CloseReason::Shutdown { at },
    );
    let effect = Effect::AutoClosed {
        ended_at: closed.end,
        pauses: closed.pauses.clone(),
    };
    let state = State::Closed {
        session: Session {
            pauses: closed.pauses,
            ..session.clone()
        },
        ended_at: closed.end,
    };
    (state, vec![effect])
}

fn from_confirming(
    state: &State,
    pending: &Pending,
    event: TimerEvent,
    now: DateTime<Utc>,
) -> Step {
    let mut effects = match event {
        TimerEvent::Confirm { minutes, complete } => confirm_effects(pending, minutes, complete),
        TimerEvent::Discard => vec![Effect::Discarded],
        TimerEvent::Cancel => return cancel(pending),
        TimerEvent::Start(_) | TimerEvent::Pause | TimerEvent::Resume | TimerEvent::Stop => {
            return (state.clone(), vec![Effect::FocusConfirmDialog]);
        }
        _ => return unchanged(state),
    };
    // 보관한 다음 할 일이 있으면 이어서 시작한다.
    let Some(task) = pending.next.clone() else {
        return (State::Idle, effects);
    };
    let (next_state, started) = start_session(task, now);
    effects.extend(started);
    (next_state, effects)
}

/// 종료 취소. 시작 시각·일시정지 구간은 그대로 두고(팝업이 떠 있던 시간도 작업 시간에 들어간다),
/// 일시정지 중에 종료했으면 마지막 구간을 다시 연다. 보관한 다음 할 일은 버린다.
fn cancel(pending: &Pending) -> Step {
    let mut session = pending.session.clone();
    if pending.was_paused {
        if let Some(last) = session.pauses.last_mut() {
            last.end = None;
        }
        let effects = vec![Effect::SessionReopened { paused: true }];
        return (State::Paused(session), effects);
    }
    let effects = vec![Effect::SessionReopened { paused: false }];
    (State::Running(session), effects)
}

fn confirm_effects(pending: &Pending, minutes: u32, complete: bool) -> Vec<Effect> {
    confirm_effects_for(pending.session.task.id.clone(), minutes, complete)
}

/// 확정 효과 목록: 확정 기록, 실제 작업시간 댓글, 완료면 할 일 닫기. 복구 확정도 같은 규칙을 쓴다.
pub(crate) fn confirm_effects_for(task_id: String, minutes: u32, complete: bool) -> Vec<Effect> {
    let mut effects = vec![
        Effect::Confirmed { minutes, complete },
        Effect::EnqueueOutbox(OutboxItem::Comment {
            task_id: task_id.clone(),
            content: comment_text(minutes),
        }),
    ];
    if complete {
        effects.push(Effect::EnqueueOutbox(OutboxItem::CloseTask { task_id }));
    }
    effects
}
