//! 타이머 워커: `TimerService`를 워커 스레드 하나에서만 돌리고, 다른 스레드는 명령 채널로만 요청한다.
//! (작업 카드 14 기준 6·7, SDD 3장) 윈도우와 무관한 순수 로직이다.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::{State, TimerEvent};

/// 워커에 보내는 요청.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRequest {
    /// 타이머 이벤트 (Start, Pause, Resume, Stop, Confirm, Discard, StopAndStart 등).
    Event(TimerEvent),
    /// 워커를 끝낸다. 남은 요청은 처리하지 않는다.
    Quit,
}

/// 진행 중 세션의 하트비트 간격 (TRD 6장). 강제 종료 때 마지막 하트비트로 마감한다.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);

/// 작업 시간을 다시 계산하는 간격.
const ELAPSED_TICK: Duration = Duration::from_millis(500);

/// 워커가 이미 끝나 요청을 받을 수 없음.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerGone;

/// 여러 스레드(메인·UI)가 복제해 쓰는 요청 보내기 손잡이.
#[derive(Clone)]
pub struct WorkerSender {
    tx: Sender<WorkerRequest>,
}

impl WorkerSender {
    pub fn send(&self, request: WorkerRequest) -> Result<(), WorkerGone> {
        self.tx.send(request).map_err(|_| WorkerGone)
    }
}

/// 워커 스레드와 그 결과(UI 요청) 받는 쪽.
pub struct TimerWorker {
    tx: Sender<WorkerRequest>,
    ui_rx: Receiver<UiRequest>,
    join: Option<JoinHandle<()>>,
    /// 워커가 1초마다 갱신하는 작업 시간(초). 툴팁이 읽는다.
    elapsed: Arc<AtomicI64>,
}

impl TimerWorker {
    /// 서비스를 워커 스레드로 옮겨 돌린다. 요청은 받은 순서대로 처리하고, 돌려받은 UI 요청을 순서대로 내보낸다.
    /// 서비스는 이 스레드에서만 쓰인다.
    pub fn spawn(service: TimerService) -> Self {
        Self::spawn_with_notify(service, || {})
    }

    /// `spawn`과 같고, UI 요청을 내보낼 때마다 `notify`를 부른다(받는 쪽 메시지 루프를 깨우는 용도).
    pub fn spawn_with_notify(service: TimerService, notify: impl Fn() + Send + 'static) -> Self {
        Self::spawn_with_hooks(service, notify, || {})
    }

    /// `spawn_with_notify`와 같고, 확인 팝업의 [기록]이 성공할 때마다 `recorded`를 부른다(전송 스레드 깨우기).
    pub fn spawn_with_hooks(
        service: TimerService,
        notify: impl Fn() + Send + 'static,
        recorded: impl Fn() + Send + 'static,
    ) -> Self {
        Self::start(service, notify, recorded, HEARTBEAT_INTERVAL)
    }

    /// `spawn`과 같고 하트비트 간격을 정한다 (테스트는 짧은 간격). 진행 중 세션이 있을 때만 하트비트를 쓴다.
    pub fn spawn_with_heartbeat(service: TimerService, interval: Duration) -> Self {
        Self::start(service, || {}, || {}, interval)
    }

    fn start(
        mut service: TimerService,
        notify: impl Fn() + Send + 'static,
        recorded: impl Fn() + Send + 'static,
        heartbeat_interval: Duration,
    ) -> Self {
        let (tx, rx) = channel::<WorkerRequest>();
        let (ui_tx, ui_rx) = channel();
        let elapsed = Arc::new(AtomicI64::new(service.elapsed_seconds()));
        let shared = elapsed.clone();
        let tick = ELAPSED_TICK.min(heartbeat_interval);
        let join = std::thread::spawn(move || {
            let mut last_heartbeat = Instant::now();
            loop {
                let request = rx.recv_timeout(tick);
                match request {
                    Ok(WorkerRequest::Event(event)) => {
                        let confirming = matches!(event, TimerEvent::Confirm { .. })
                            && matches!(service.state(), State::Confirming(_));
                        let requests = service.handle(event);
                        // 기록에 실패하면 확인 대기에 남는다.
                        if confirming && !matches!(service.state(), State::Confirming(_)) {
                            recorded();
                        }
                        shared.store(service.elapsed_seconds(), Ordering::SeqCst);
                        let any = !requests.is_empty();
                        for ui in requests {
                            // 받는 쪽이 사라졌으면 더 보낼 곳이 없다.
                            if ui_tx.send(ui).is_err() {
                                break;
                            }
                        }
                        if any {
                            notify();
                        }
                    }
                    Ok(WorkerRequest::Quit) | Err(RecvTimeoutError::Disconnected) => {
                        close_for_shutdown(&mut service);
                        return;
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        shared.store(service.elapsed_seconds(), Ordering::SeqCst);
                    }
                }
                if last_heartbeat.elapsed() >= heartbeat_interval {
                    last_heartbeat = Instant::now();
                    // 서비스는 진행 중 세션이 있을 때만 쓴다. 실패해도 다음 간격에 다시 시도한다.
                    let _ = service.heartbeat();
                }
            }
        });
        Self {
            tx,
            ui_rx,
            join: Some(join),
            elapsed,
        }
    }

    /// 지금까지의 작업 시간(초). 워커가 최대 1초 간격으로 갱신한다.
    pub fn elapsed_seconds(&self) -> i64 {
        self.elapsed.load(Ordering::SeqCst)
    }

    /// 요청 보내기 손잡이 (복제해 여러 스레드에 나눠 준다).
    pub fn sender(&self) -> WorkerSender {
        WorkerSender {
            tx: self.tx.clone(),
        }
    }

    /// 지금 도착한 UI 요청 하나 (없으면 None, 기다리지 않음).
    pub fn try_recv(&self) -> Option<UiRequest> {
        self.ui_rx.try_recv().ok()
    }

    /// UI 요청 하나를 `timeout`까지 기다린다.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<UiRequest> {
        self.ui_rx.recv_timeout(timeout).ok()
    }

    /// 워커를 끝내고 스레드가 끝날 때까지 기다린다.
    pub fn quit(mut self) {
        let _ = self.tx.send(WorkerRequest::Quit);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// 워커를 끝낼 때 진행 중 세션을 지금 시각으로 마감해 기록한다. 대기 상태면 아무것도 쓰지 않는다.
/// 이 기록이 없으면 다음 실행의 복구가 마지막 하트비트(없으면 시작 시각)로 마감해 작업 시간이 사라진다.
fn close_for_shutdown(service: &mut TimerService) {
    let now = service.now();
    // 실패해도 더 할 수 있는 일이 없다. 다음 실행의 복구가 마지막 하트비트로 마감한다.
    let _ = service.shutdown(now);
}
