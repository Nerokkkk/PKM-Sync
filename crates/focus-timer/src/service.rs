//! 타이머 서비스: 이벤트 → 상태 기계 → DB 반영 → 화면이 할 일(UI 요청). 윈도우와 무관한 동기 코드.
//! (작업 카드 12, SDD 2장·3장·4장·10장, TRD 6장·7장)
//! 시각은 주입한 시계에서만 읽는다. 화면은 직접 다루지 않고 `UiRequest`로 돌려준다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use pkm_core::clock::Clock;
use pkm_core::source::Task;
use pkm_core::store::Store;

use crate::recovery::{DiscardedSession, RecoveredSession};
use crate::state_machine::{ConfirmRequest, Notice, State, TimerEvent};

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

/// 타이머 서비스.
pub struct TimerService {
    store: Store,
    #[allow(dead_code)] // 구현 시 이 줄 제거
    clock: Arc<dyn Clock>,
    state: State,
}

impl TimerService {
    /// 시작 점검(복구)을 한 번 돌리고 그 결과를 UI 요청으로 돌려준 뒤, DB에서 현재 상태를 읽는다.
    pub fn open(_store: Store, _clock: Arc<dyn Clock>) -> rusqlite::Result<(Self, Vec<UiRequest>)> {
        todo!("구현: 개발자")
    }

    /// 지금 상태.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// 저장소 (테스트·조회용).
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// 이벤트 하나를 처리한다. DB 반영이 성공한 뒤에만 메모리 상태를 바꾼다.
    pub fn handle(&mut self, _event: TimerEvent) -> Vec<UiRequest> {
        todo!("구현: 개발자")
    }

    /// 복구 세션을 확정한다.
    pub fn confirm_recovered(
        &mut self,
        _session_id: i64,
        _minutes: u32,
        _complete: bool,
    ) -> rusqlite::Result<Vec<UiRequest>> {
        todo!("구현: 개발자")
    }

    /// 복구 세션을 버린다.
    pub fn discard_recovered(&mut self, _session_id: i64) -> rusqlite::Result<Vec<UiRequest>> {
        todo!("구현: 개발자")
    }

    /// 진행 중 세션이 있을 때만 하트비트를 기록한다. 상태는 바꾸지 않는다.
    pub fn heartbeat(&mut self) -> rusqlite::Result<()> {
        todo!("구현: 개발자")
    }

    /// 윈도우·프로그램 종료: 진행 중 세션을 마감 규칙대로 기록한다. 없으면 아무것도 쓰지 않는다.
    pub fn shutdown(&mut self, _at: DateTime<Utc>) -> rusqlite::Result<()> {
        todo!("구현: 개발자")
    }
}
