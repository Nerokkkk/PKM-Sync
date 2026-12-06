//! 타이머 서비스: 이벤트 → 상태 기계 → DB 반영 → 화면이 할 일(UI 요청). 윈도우와 무관한 동기 코드.
//! (작업 카드 12, SDD 2장·3장·4장·10장, TRD 6장·7장)
//! 시각은 주입한 시계에서만 읽는다. 화면은 직접 다루지 않고 `UiRequest`로 돌려준다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use pkm_core::clock::Clock;
use pkm_core::source::Task;
use pkm_core::store::Store;

use crate::duration_calc::active_seconds;
use crate::persist::{apply, heartbeat, load_state};
use crate::recovery::{
    self, recover_on_startup, start_gate, DiscardedSession, RecoveredSession, StartGate,
};
use crate::state_machine::{transition, ConfirmRequest, Effect, Notice, State, TimerEvent};

/// 트레이 툴팁·아이콘에 쓸 현재 상태 요약.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimerStatus {
    Idle,
    Running { task_title: String },
    Paused { task_title: String },
    Confirming { task_title: String },
}

/// 화면(트레이·팝업·알림)이 할 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiRequest {
    /// 알림 표시 (`persistent`면 닫을 때까지 남는 알림).
    ShowNotice {
        notice: Notice,
        persistent: bool,
    },
    OpenConfirmDialog(ConfirmRequest),
    /// 확인 팝업을 앞으로 가져옴.
    FocusConfirmDialog,
    /// "현재 작업을 종료하고 [할 일]을 시작할까요?" 질문.
    AskStopAndStart(Task),
    /// 툴팁·아이콘 갱신. 상태가 바뀐 전이마다 마지막 상태로 하나 낸다.
    UpdateStatus(TimerStatus),
    /// 시작 점검에서 60초 미만이라 버린 세션 (짧은 알림).
    ShortSessionsDiscarded(Vec<DiscardedSession>),
    /// 시작 점검 뒤 확인할 복구 세션 (오래된 순서).
    ReviewRecovered(Vec<RecoveredSession>),
    /// 확인 안 한 복구 세션이 `pending`건 있어 시작을 거부함: "이전 세션부터 확인".
    RecoveryFirst {
        pending: usize,
    },
    /// DB 기록 실패 알림. 메모리 상태는 바뀌지 않았다.
    RecordFailed {
        message: String,
    },
}

/// 타이머 서비스. 상태 기계(전이), persist(DB 반영), recovery(시작 점검·복구)를 조합할 뿐 새 규칙을 만들지 않는다.
pub struct TimerService {
    store: Store,
    clock: Arc<dyn Clock>,
    state: State,
}

impl TimerService {
    /// 시작 점검(복구)을 한 번 돌리고 그 결과를 UI 요청으로 돌려준 뒤, DB에서 현재 상태를 읽는다.
    pub fn open(
        mut store: Store,
        clock: Arc<dyn Clock>,
    ) -> rusqlite::Result<(Self, Vec<UiRequest>)> {
        let report = recover_on_startup(&mut store)?;
        let mut ui = Vec::new();
        if !report.discarded.is_empty() {
            ui.push(UiRequest::ShortSessionsDiscarded(report.discarded));
        }
        if !report.pending.is_empty() {
            ui.push(UiRequest::ReviewRecovered(report.pending));
        }
        let state = state_from_db(&store)?;
        Ok((
            Self {
                store,
                clock,
                state,
            },
            ui,
        ))
    }

    /// 지금 상태.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// 주입한 시계의 지금 시각 (종료 마감 시각 등에 쓴다).
    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// 지금 상태 요약 (툴팁·아이콘용).
    pub fn status(&self) -> TimerStatus {
        status_of(&self.state)
    }

    /// 지금까지의 작업 시간(초, 일시정지를 뺀 값). 진행 중·일시정지는 시계의 지금까지,
    /// 확인 팝업 중에는 종료 때 계산한 값이다. 그 밖에는 0이다.
    pub fn elapsed_seconds(&self) -> i64 {
        match &self.state {
            State::Running(s) | State::Paused(s) => {
                active_seconds(s.started_at, self.clock.now(), &s.pauses)
            }
            State::Confirming(p) => p.active_seconds,
            State::Idle | State::Closed { .. } => 0,
        }
    }

    /// 저장소 (테스트·조회용).
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// 이벤트 하나를 처리한다. DB 반영이 성공한 뒤에만 메모리 상태를 바꾼다.
    pub fn handle(&mut self, event: TimerEvent) -> Vec<UiRequest> {
        if let Some(refused) = self.refuse_start(&event) {
            return refused;
        }
        let now = self.clock.now();
        let (next, effects) = transition(&self.state, event.clone(), now);
        if let Err(e) = apply(&mut self.store, &effects, now) {
            return vec![record_failed(&e)];
        }
        let changed = next != self.state;
        let lifecycle = lifecycle_notice(&self.state, &event, &next, now);
        self.state = next;
        let mut ui = ui_requests(&effects);
        ui.extend(lifecycle.map(|notice| UiRequest::ShowNotice {
            notice,
            persistent: false,
        }));
        if changed {
            ui.push(UiRequest::UpdateStatus(status_of(&self.state)));
        }
        ui
    }

    /// 복구 세션을 확정한다.
    pub fn confirm_recovered(
        &mut self,
        session_id: i64,
        minutes: u32,
        complete: bool,
    ) -> rusqlite::Result<Vec<UiRequest>> {
        recovery::confirm_recovered(
            &mut self.store,
            session_id,
            minutes,
            complete,
            self.clock.now(),
        )?;
        self.reload_state_after_recovery()
    }

    /// 복구 세션을 버린다.
    pub fn discard_recovered(&mut self, session_id: i64) -> rusqlite::Result<Vec<UiRequest>> {
        recovery::discard_recovered(&mut self.store, session_id)?;
        self.reload_state_after_recovery()
    }

    /// 진행 중 세션이 있을 때만 하트비트를 기록한다. 상태는 바꾸지 않는다.
    pub fn heartbeat(&mut self) -> rusqlite::Result<()> {
        if matches!(self.state, State::Running(_) | State::Paused(_)) {
            heartbeat(&mut self.store, self.clock.now())?;
        }
        Ok(())
    }

    /// 윈도우·프로그램 종료: 진행 중 세션을 마감 규칙대로 기록한다. 없으면 아무것도 쓰지 않는다.
    pub fn shutdown(&mut self, at: DateTime<Utc>) -> rusqlite::Result<()> {
        if !matches!(self.state, State::Running(_) | State::Paused(_)) {
            return Ok(());
        }
        let now = self.clock.now();
        let (next, effects) = transition(&self.state, TimerEvent::Shutdown { at }, now);
        apply(&mut self.store, &effects, now)?;
        self.state = next;
        Ok(())
    }

    /// 처리 안 된 복구 세션이 있으면 `Start`·`StopAndStart`를 거부하는 UI 요청.
    /// 이번 실행에서 `Stop`으로 연 확인 팝업(`Confirming`)에는 상태 기계가 팝업을 앞으로 가져오므로 거르지 않는다.
    /// 이전 실행에서 남은 확인 대기 세션은 `Confirming`이 아니라 복구 대상이라 여기서 거른다.
    fn refuse_start(&self, event: &TimerEvent) -> Option<Vec<UiRequest>> {
        let is_start = matches!(event, TimerEvent::Start(_) | TimerEvent::StopAndStart(_));
        if !is_start || matches!(self.state, State::Confirming(_)) {
            return None;
        }
        match start_gate(&self.store) {
            Ok(StartGate::Allowed) => None,
            Ok(StartGate::Blocked { pending }) => Some(vec![UiRequest::RecoveryFirst { pending }]),
            // 확인하지 못했으니 시작하지 않는 쪽이 안전하다.
            Err(e) => Some(vec![record_failed(&e)]),
        }
    }

    /// 복구 처리 뒤 DB에서 상태를 다시 읽는다. 바뀌었으면 상태 갱신 요청을 돌려준다.
    /// 진행 중이거나 이번 실행의 확인 팝업 중인 세션은 DB에 없는 정보(보관한 다음 할 일 등)가 있어 다시 읽지 않는다.
    fn reload_state_after_recovery(&mut self) -> rusqlite::Result<Vec<UiRequest>> {
        if !matches!(self.state, State::Idle) {
            return Ok(vec![]);
        }
        let next = state_from_db(&self.store)?;
        let changed = status_of(&next) != status_of(&self.state);
        self.state = next;
        Ok(if changed {
            vec![UiRequest::UpdateStatus(status_of(&self.state))]
        } else {
            vec![]
        })
    }
}

/// DB에서 읽은 현재 상태. 진행 중 세션(`Running`, `Paused`)만 현재 상태로 올린다.
/// 확인을 기다리는 세션(`confirming`, `auto_closed`)은 복구 대상이므로 `Idle`로 둔다.
/// `State::Confirming`은 이번 실행에서 `Stop`으로 연 확인 팝업에만 쓴다.
fn state_from_db(store: &Store) -> rusqlite::Result<State> {
    Ok(match load_state(store)? {
        state @ (State::Running(_) | State::Paused(_)) => state,
        State::Idle | State::Confirming(_) | State::Closed { .. } => State::Idle,
    })
}

/// 시작·일시정지·재개·종료 상태 알림 (Master 요청 B). 전이마다 하나만 낸다.
/// 1분 미만 종료는 기존 "1분 미만이라 기록하지 않았습니다" 알림 하나뿐이고, 자동 일시정지는 기존 지속 알림을 쓴다.
/// 종료 취소(`Cancel`)는 같은 세션으로 돌아가는 것이라 알리지 않는다.
fn lifecycle_notice(
    prev: &State,
    event: &TimerEvent,
    next: &State,
    now: DateTime<Utc>,
) -> Option<Notice> {
    match (prev, event, next) {
        (State::Idle, TimerEvent::Start(_) | TimerEvent::StopAndStart(_), State::Running(s))
        | (
            State::Confirming(_),
            TimerEvent::Confirm { .. } | TimerEvent::Discard,
            State::Running(s),
        ) => Some(Notice::Started {
            task_title: s.task.title.clone(),
        }),
        (State::Running(_), TimerEvent::Pause, State::Paused(s)) => Some(Notice::Paused {
            task_title: s.task.title.clone(),
            minutes: u32::try_from(active_seconds(s.started_at, now, &s.pauses) / 60)
                .unwrap_or(u32::MAX),
        }),
        (State::Paused(_), TimerEvent::Resume, State::Running(s)) => Some(Notice::Resumed {
            task_title: s.task.title.clone(),
        }),
        (State::Running(_) | State::Paused(_), _, State::Confirming(p)) => Some(Notice::Stopped {
            task_title: p.session.task.title.clone(),
        }),
        _ => None,
    }
}

fn record_failed(e: &rusqlite::Error) -> UiRequest {
    UiRequest::RecordFailed {
        message: e.to_string(),
    }
}

fn status_of(state: &State) -> TimerStatus {
    match state {
        State::Idle | State::Closed { .. } => TimerStatus::Idle,
        State::Running(s) => TimerStatus::Running {
            task_title: s.task.title.clone(),
        },
        State::Paused(s) => TimerStatus::Paused {
            task_title: s.task.title.clone(),
        },
        State::Confirming(p) => TimerStatus::Confirming {
            task_title: p.session.task.title.clone(),
        },
    }
}

/// 효과에서 화면이 할 일만 뽑는다. DB 효과는 이미 반영됐으므로 건너뛴다.
fn ui_requests(effects: &[Effect]) -> Vec<UiRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Notify { notice, persistent } => Some(UiRequest::ShowNotice {
                notice: notice.clone(),
                persistent: *persistent,
            }),
            Effect::OpenConfirmDialog(request) => {
                Some(UiRequest::OpenConfirmDialog(request.clone()))
            }
            Effect::FocusConfirmDialog => Some(UiRequest::FocusConfirmDialog),
            Effect::AskStopAndStart(task) => Some(UiRequest::AskStopAndStart(task.clone())),
            _ => None,
        })
        .collect()
}
