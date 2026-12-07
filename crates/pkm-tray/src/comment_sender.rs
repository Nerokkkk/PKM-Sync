//! 전송 스레드: 확정한 세션의 댓글(과 완료 처리)을 Todoist로 보낸다. 윈도우와 무관한 순수 로직. (작업 카드 17)
//! 타이머 워커와 따로 돌고 별도 DB 연결을 쓴다. 일정 간격마다, 그리고 기록 확정·토큰 저장 직후에는 바로
//! `outbox::process_due`를 실행한다. 알림 결정(401 한 번, 404 세션별 한 번)과 미전송 건수도 여기서 정한다.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use pkm_core::clock::Clock;
use pkm_core::outbox::{pending_count, process_due, session_title};
use pkm_core::source::TaskSource;
use pkm_core::store::Store;
use pkm_core::token::TokenStore;

use crate::tooltip::{shorten, units, MAX_TOOLTIP_UNITS};

/// 기본 전송 간격.
pub const SEND_INTERVAL: Duration = Duration::from_secs(60);
/// 프로그램을 끝낼 때 전송 스레드를 기다리는 최대 시간.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);

/// 저장된 토큰으로 할 일 소스(TodoistClient 등)를 만드는 함수.
pub type SourceFactory = Arc<dyn Fn(&str) -> Box<dyn TaskSource> + Send + Sync>;

/// 전송 스레드에 보내는 신호.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderSignal {
    /// 기록을 확정했다: 바로 보낸다.
    RecordConfirmed,
    /// 토큰을 저장했다: 401 알림 기억을 지우고 바로 보낸다.
    TokenSaved,
}

/// 전송 쪽이 화면에 알릴 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderNotice {
    /// 401: "Todoist 토큰을 다시 입력해 주세요" (지속 알림).
    TokenNeeded,
    /// 404로 포기한 세션: "할 일이 없어 기록을 보내지 못했습니다: [할 일 제목]".
    GaveUp { session_id: i64, task_title: String },
}

impl SenderNotice {
    /// 알림 문구.
    pub fn text(&self) -> String {
        match self {
            Self::TokenNeeded => "Todoist 토큰을 다시 입력해 주세요".into(),
            Self::GaveUp { task_title, .. } => {
                format!("할 일이 없어 기록을 보내지 못했습니다: {task_title}")
            }
        }
    }

    /// 닫을 때까지 남는 알림인지.
    pub fn persistent(&self) -> bool {
        matches!(self, Self::TokenNeeded)
    }
}

/// 전송 스레드가 내보내는 사건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderEvent {
    Notice(SenderNotice),
    /// 한 회차가 끝난 뒤 남은 미전송 건수 (토큰이 없어 보내지 않은 회차 포함).
    Pending(i64),
    /// 로그에 남길 실패 (DB·토큰 저장소 오류). 토큰 값은 담지 않는다.
    Failed(String),
}

/// 트레이 툴팁의 미전송 표시: 0이면 None, 아니면 "미전송 N건".
pub fn pending_label(count: i64) -> Option<String> {
    (count > 0).then(|| format!("미전송 {count}건"))
}

/// 툴팁 문구에 미전송 표시를 붙인다. 윈도우 툴팁 한도를 넘으면 앞 문구를 줄이고 "미전송 N건"은 남긴다.
/// 앞 문구가 괄호(경과 시간 등)로 끝나면 그 괄호도 남기고 그 앞을 줄인다.
pub fn tooltip_with_pending(tooltip: &str, count: i64) -> String {
    let Some(label) = pending_label(count) else {
        return tooltip.to_string();
    };
    let room = MAX_TOOLTIP_UNITS.saturating_sub(units(&label) + 1);
    if units(tooltip) <= room {
        return format!("{tooltip}\n{label}");
    }
    let (head, tail) = match tooltip.rfind(" (") {
        Some(at) if tooltip.ends_with(')') => tooltip.split_at(at),
        _ => (tooltip, ""),
    };
    let head = shorten(head, room.saturating_sub(units(tail)));
    format!("{head}{tail}\n{label}")
}

/// 전송 스레드 설정.
#[derive(Debug, Clone)]
pub struct SenderConfig {
    /// pkm.db 경로 (전송 스레드가 별도 연결로 연다).
    pub db_path: PathBuf,
    /// 전송 간격 (기본 `SEND_INTERVAL`, 테스트는 짧게).
    pub interval: Duration,
}

enum Message {
    Signal(SenderSignal),
    Stop,
}

/// 다른 스레드(타이머 워커, 화면)에서 즉시 실행 신호만 보내는 손잡이.
#[derive(Clone)]
pub struct SignalHandle {
    tx: Sender<Message>,
}

impl SignalHandle {
    pub fn signal(&self, signal: SenderSignal) {
        // 전송 스레드가 이미 끝났으면 보낼 곳이 없다. 남은 기록은 다음 실행에서 보낸다.
        let _ = self.tx.send(Message::Signal(signal));
    }
}

/// 전송 스레드.
pub struct CommentSender {
    handle: SignalHandle,
    events: Receiver<SenderEvent>,
    /// 스레드가 끝나면 보내는 쪽이 사라져 끊긴다.
    done: Receiver<()>,
}

impl CommentSender {
    /// 전송 스레드를 시작한다. 시작하자마자 한 회차를 돌려 밀린 기록을 보낸다.
    pub fn spawn(
        config: SenderConfig,
        tokens: Arc<dyn TokenStore + Send + Sync>,
        make_source: SourceFactory,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let (tx, rx) = channel();
        let (event_tx, events) = channel();
        let (done_tx, done) = channel();
        let mut worker = Worker {
            db_path: config.db_path,
            store: None,
            tokens,
            make_source,
            clock,
            events: event_tx.clone(),
            auth_notified: false,
        };
        let spawned = std::thread::Builder::new()
            .name("comment-sender".into())
            .spawn(move || {
                let _done = done_tx;
                worker.run(&rx, config.interval);
            });
        if let Err(e) = spawned {
            let _ = event_tx.send(SenderEvent::Failed(format!("전송 스레드 시작 실패: {e}")));
        }
        Self {
            handle: SignalHandle { tx },
            events,
            done,
        }
    }

    /// 즉시 실행 신호.
    pub fn signal(&self, signal: SenderSignal) {
        self.handle.signal(signal);
    }

    /// 다른 스레드에 나눠 줄 신호 손잡이.
    pub fn handle(&self) -> SignalHandle {
        self.handle.clone()
    }

    /// 사건 하나를 `timeout`까지 기다린다.
    pub fn recv_timeout(&self, timeout: Duration) -> Option<SenderEvent> {
        self.events.recv_timeout(timeout).ok()
    }

    /// 지금 도착한 사건 하나 (기다리지 않음).
    pub fn try_recv(&self) -> Option<SenderEvent> {
        self.events.try_recv().ok()
    }

    /// 전송 스레드를 멈춘다. 최대 `SHUTDOWN_WAIT`만 기다리고, 그 안에 끝났으면 true.
    /// 못 끝냈으면 스레드를 두고 돌아온다. 보내던 행은 대기열에 남아 다음 실행에서 이어 보낸다.
    pub fn stop(self) -> bool {
        let _ = self.handle.tx.send(Message::Stop);
        !matches!(
            self.done.recv_timeout(SHUTDOWN_WAIT),
            Err(RecvTimeoutError::Timeout)
        )
    }
}

/// 전송 스레드 안에서만 쓰는 상태.
struct Worker {
    db_path: PathBuf,
    store: Option<Store>,
    tokens: Arc<dyn TokenStore + Send + Sync>,
    make_source: SourceFactory,
    clock: Arc<dyn Clock>,
    events: Sender<SenderEvent>,
    /// 401 알림을 이미 냈는지. 토큰을 다시 저장하면 지운다.
    auth_notified: bool,
}

impl Worker {
    fn run(&mut self, rx: &Receiver<Message>, interval: Duration) {
        loop {
            self.round();
            let mut next = match rx.recv_timeout(interval) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // 밀린 신호는 한 번의 회차로 합친다.
            while let Some(message) = next {
                match message {
                    Message::Stop => return,
                    Message::Signal(SenderSignal::TokenSaved) => self.auth_notified = false,
                    Message::Signal(SenderSignal::RecordConfirmed) => {}
                }
                next = rx.try_recv().ok();
            }
        }
    }

    /// 한 회차: 보낼 때가 된 행을 보내고, 알림과 남은 건수를 내보낸다.
    fn round(&mut self) {
        if self.store.is_none() {
            match Store::open(&self.db_path) {
                Ok(store) => self.store = Some(store),
                // 오류 문구에는 전체 경로가 들어갈 수 있어 싣지 않는다.
                Err(_) => return self.emit(SenderEvent::Failed("전송용 DB 열기 실패".into())),
            }
        }
        let Some(mut store) = self.store.take() else {
            return;
        };
        self.send_due(&mut store);
        match pending_count(&store) {
            Ok(count) => self.emit(SenderEvent::Pending(count)),
            Err(e) => self.emit(SenderEvent::Failed(format!("미전송 건수 읽기 실패: {e}"))),
        }
        self.store = Some(store);
    }

    /// 토큰이 있으면 보낸다. 없으면 대기열을 그대로 둔다.
    fn send_due(&mut self, store: &mut Store) {
        let token = match self.tokens.get() {
            Ok(Some(token)) => token,
            Ok(None) => return,
            Err(e) => return self.emit(SenderEvent::Failed(e.to_string())),
        };
        let source = (self.make_source)(token.expose());
        let report = match process_due(store, source.as_ref(), self.clock.now()) {
            Ok(report) => report,
            Err(e) => return self.emit(SenderEvent::Failed(format!("기록 전송 실패: {e}"))),
        };
        // 포기한 세션은 대기열에서 지워지므로 세션마다 한 번만 알리게 된다.
        for session_id in report.gave_up_sessions {
            let task_title = session_title(store, session_id).unwrap_or_else(|e| {
                self.emit(SenderEvent::Failed(format!("할 일 제목 읽기 실패: {e}")));
                format!("세션 {session_id}")
            });
            self.emit(SenderEvent::Notice(SenderNotice::GaveUp {
                session_id,
                task_title,
            }));
        }
        if report.auth_required && !self.auth_notified {
            self.auth_notified = true;
            self.emit(SenderEvent::Notice(SenderNotice::TokenNeeded));
        }
    }

    fn emit(&self, event: SenderEvent) {
        // 받는 쪽이 사라졌으면(끝내는 중) 버린다.
        let _ = self.events.send(event);
    }
}
