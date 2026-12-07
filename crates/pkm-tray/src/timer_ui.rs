//! 타이머와 화면 연결: 단축키를 워커 요청으로 바꾸고, 워커가 돌려준 UI 요청을 화면 명령으로 바꿔 알림·팝업·툴팁에 반영한다.
//! (작업 카드 14 기준 3·5·6) 서비스는 워커 스레드 하나에서만 돌고, 여기서는 채널로만 요청한다.
//! 윈도우 없이 확인할 수 있는 부분(요청 변환, 문구)은 `screen`, `confirm_state`, `picker_state`에 있다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::TimerEvent;

use crate::hotkey::HotkeyAction;
use crate::log::{log, log_event};
use crate::notice_throttle::{NoticeThrottle, DEFAULT_WINDOW};
use crate::notify::{self, ToastKind};
use crate::pause_gate::TrackedPauseGate;
use crate::screen::{
    has_resume_button, is_pause_resume_notice, timer_tooltip, to_screen, ScreenCommand,
};
use crate::timer_worker::{TimerWorker, WorkerRequest, WorkerSender};
use crate::ui::UiHandle;
use crate::win_events::wake;

/// 알림 제목.
const TOAST_TITLE: &str = "PKM Sync 포커스 타이머";

/// 툴팁 경과 시간을 다시 그리도록 메시지 루프를 깨우는 간격.
const TICK: Duration = Duration::from_secs(1);

pub struct TimerUi {
    worker: TimerWorker,
    status: TimerStatus,
    /// 시작 점검(`TimerService::open`)이 돌려준 요청. 화면이 준비된 뒤 첫 `drain`에서 처리한다.
    startup: Vec<UiRequest>,
    stop_ticker: Arc<AtomicBool>,
    /// 같은 일반 알림이 5초 안에 겹쳐 뜨지 않게 한다. 지속 알림은 거르지 않는다.
    throttle: NoticeThrottle,
    /// 일시정지/재개 단축키 잠금. 그 알림이 닫히거나 10초가 지나면 풀린다.
    pause_gate: TrackedPauseGate,
}

impl TimerUi {
    /// 서비스를 워커 스레드로 옮기고 1초 깨우기 스레드를 시작한다.
    /// 반환값의 `WorkerSender`는 UI 스레드의 팝업들이 선택 결과를 보내는 데 쓴다.
    /// `recorded`는 [기록]이 성공할 때마다 워커 스레드에서 부른다.
    pub fn start(
        service: TimerService,
        startup: Vec<UiRequest>,
        recorded: impl Fn() + Send + 'static,
    ) -> (Self, WorkerSender) {
        let status = service.status();
        let worker = TimerWorker::spawn_with_hooks(service, wake, recorded);
        let sender = worker.sender();
        let stop_ticker = Arc::new(AtomicBool::new(false));
        let stop = stop_ticker.clone();
        // 깨우기 스레드는 멈춤 표시만 보고 스스로 끝난다. 끝낼 때 기다리지 않는다.
        if let Err(e) = std::thread::Builder::new()
            .name("timer-tick".into())
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(TICK);
                    wake();
                }
            })
        {
            log(format!("타이머 깨우기 스레드 시작 실패: {e}"));
        }
        let ui = Self {
            worker,
            status,
            startup,
            stop_ticker,
            throttle: NoticeThrottle::new(DEFAULT_WINDOW),
            pause_gate: TrackedPauseGate::default(),
        };
        (ui, sender)
    }

    /// 단축키 하나를 처리한다.
    pub fn on_hotkey(&mut self, ui: &UiHandle, action: HotkeyAction) {
        log_event(format!("단축키: {}", action.label()));
        match action {
            HotkeyAction::Start => {
                // 확인 팝업이 떠 있는 동안에는 새 시작 대신 팝업을 앞으로 가져온다.
                if matches!(self.status, TimerStatus::Confirming { .. }) {
                    ui.focus_confirm();
                } else {
                    ui.open_picker();
                }
            }
            HotkeyAction::PauseResume => self.pause_or_resume(),
            HotkeyAction::Stop => self.send(TimerEvent::Stop),
        }
    }

    /// 일시정지·재개를 실제로 보낼 때만 잠근다. 대기·확인 대기에서는 일시정지·재개 알림이 뜨지 않으므로
    /// 잠그지 않는다 ("진행 중인 작업 없음"의 반복은 알림 반복 제한이 막는다).
    fn pause_or_resume(&mut self) {
        let event = match self.status {
            TimerStatus::Paused { .. } => TimerEvent::Resume,
            _ => TimerEvent::Pause,
        };
        let toggles = matches!(
            self.status,
            TimerStatus::Running { .. } | TimerStatus::Paused { .. }
        );
        if toggles && !self.pause_gate.press(Utc::now()) {
            log_event("일시정지/재개 단축키 잠김: 무시");
            return;
        }
        self.send(event);
    }

    fn send(&self, event: TimerEvent) {
        if self
            .worker
            .sender()
            .send(WorkerRequest::Event(event))
            .is_err()
        {
            log("타이머 워커가 이미 끝나 요청을 보내지 못했습니다");
        }
    }

    /// 워커가 돌려준 UI 요청을 모두 화면에 반영한다.
    pub fn drain(&mut self, ui: &UiHandle) {
        let startup = std::mem::take(&mut self.startup);
        for request in startup {
            self.apply(ui, request);
        }
        while let Some(request) = self.worker.try_recv() {
            self.apply(ui, request);
        }
    }

    /// 일반 알림은 같은 문구를 5초에 한 번만 띄운다.
    /// 지속 알림(기록 실패, 이전 세션 먼저 확인, 자동 일시정지)은 사용자가 꼭 봐야 하는 내용이라 거르지 않는다.
    fn toast(&mut self, ui: &UiHandle, text: &str, kind: ToastKind) {
        if matches!(kind, ToastKind::Plain) && !self.throttle.allow(text, Utc::now()) {
            log_event(format!("같은 알림이 5초 안에 반복되어 건너뜀: {text}"));
            return;
        }
        notify::show_toast(ui, TOAST_TITLE, text, kind);
    }

    fn apply(&mut self, ui: &UiHandle, request: UiRequest) {
        // [재개] 버튼은 일시정지를 알리는 지속 알림에만 달린다 (다른 지속 알림에서는 할 일이 없다).
        let resumable = has_resume_button(&request);
        // 일시정지·재개 알림은 닫힘을 알아야 하고, 잠금이 반복을 막으므로 반복 제한을 거치지 않는다.
        let tracked = is_pause_resume_notice(&request);
        for command in to_screen(request) {
            match command {
                ScreenCommand::Toast { text, persistent } => {
                    let kind = match (persistent, resumable) {
                        (false, _) if tracked => ToastKind::Tracked(self.pause_gate.tag()),
                        (false, _) => ToastKind::Plain,
                        (true, true) => ToastKind::PersistentResumable(self.worker.sender()),
                        (true, false) => ToastKind::Persistent,
                    };
                    self.toast(ui, &text, kind);
                }
                ScreenCommand::OpenConfirm(dialog) => ui.open_confirm(dialog),
                ScreenCommand::FocusConfirm => ui.focus_confirm(),
                ScreenCommand::AskSwitch(question) => ui.ask_switch(question),
                ScreenCommand::SetStatus(status) => {
                    ui.set_status(status.clone());
                    self.status = status;
                }
            }
        }
    }

    /// 트레이 툴팁 문구. 대기 상태면 `None`(트레이가 기본 문구를 쓴다).
    pub fn tooltip(&self) -> Option<String> {
        (self.status != TimerStatus::Idle)
            .then(|| timer_tooltip(&self.status, self.worker.elapsed_seconds()))
    }

    /// 깨우기 스레드를 멈추고 워커가 끝날 때까지 기다린다.
    pub fn quit(self) {
        self.stop_ticker.store(true, Ordering::SeqCst);
        self.worker.quit();
    }
}
