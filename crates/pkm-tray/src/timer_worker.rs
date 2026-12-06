//! 타이머 워커: `TimerService`를 워커 스레드 하나에서만 돌리고, 다른 스레드는 명령 채널로만 요청한다.
//! (작업 카드 14 기준 6·7, SDD 3장) 윈도우와 무관한 순수 로직이다.

use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::TimerEvent;

/// 워커에 보내는 요청.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRequest {
    /// 타이머 이벤트 (Start, Pause, Resume, Stop, Confirm, Discard, StopAndStart 등).
    Event(TimerEvent),
    /// 워커를 끝낸다. 남은 요청은 처리하지 않는다.
    Quit,
}

/// 워커가 이미 끝나 요청을 받을 수 없음.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerGone;

/// 여러 스레드(메인·UI)가 복제해 쓰는 요청 보내기 손잡이.
#[derive(Clone)]
pub struct WorkerSender {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    tx: Sender<WorkerRequest>,
}

impl WorkerSender {
    pub fn send(&self, _request: WorkerRequest) -> Result<(), WorkerGone> {
        todo!("구현: 개발자")
    }
}

/// 워커 스레드와 그 결과(UI 요청) 받는 쪽.
pub struct TimerWorker {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    tx: Sender<WorkerRequest>,
    #[allow(dead_code)] // 구현 시 이 줄 제거
    ui_rx: Receiver<UiRequest>,
    #[allow(dead_code)] // 구현 시 이 줄 제거
    join: Option<JoinHandle<()>>,
}

impl TimerWorker {
    /// 서비스를 워커 스레드로 옮겨 돌린다. 요청은 받은 순서대로 처리하고, 돌려받은 UI 요청을 순서대로 내보낸다.
    pub fn spawn(_service: TimerService) -> Self {
        todo!("구현: 개발자")
    }

    /// 요청 보내기 손잡이 (복제해 여러 스레드에 나눠 준다).
    pub fn sender(&self) -> WorkerSender {
        todo!("구현: 개발자")
    }

    /// 지금 도착한 UI 요청 하나 (없으면 None, 기다리지 않음).
    pub fn try_recv(&self) -> Option<UiRequest> {
        todo!("구현: 개발자")
    }

    /// UI 요청 하나를 `timeout`까지 기다린다.
    pub fn recv_timeout(&self, _timeout: Duration) -> Option<UiRequest> {
        todo!("구현: 개발자")
    }

    /// 워커를 끝내고 스레드가 끝날 때까지 기다린다.
    pub fn quit(self) {
        todo!("구현: 개발자")
    }
}
