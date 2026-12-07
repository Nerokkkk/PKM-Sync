//! egui 창: 선택 팝업, 기록 확인 팝업, 다른 할 일 질문, 토큰 입력 창, 토스트 대체 창. (작업 카드 11 기준 6, 카드 14, TRD 12장 "egui와 트레이 이벤트 루프 통합")
//!
//! 통합 방식: **별도 UI 스레드**. winit은 프로세스에서 이벤트 루프를 한 번만 만들 수 있으므로(`RecreationAttempt`),
//! UI 스레드에서 `eframe`을 한 번만 돌리고 루트 창은 계속 숨겨 둔다. 선택 팝업과 대체 창은 그 안의 자식 창(viewport)이며,
//! 열고 닫는 요청은 채널로 보내고 `egui::Context::request_repaint`로 UI 스레드를 깨운다.
//! 메인 스레드는 숨김 창의 윈도우 메시지 루프(트레이·단축키·세션·전원)만 맡아 UI와 서로 막지 않는다.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use winit::platform::windows::EventLoopBuilderExtWindows;

use focus_timer::task_cache::TaskCache;

use crate::comment_sender::SignalHandle;
use crate::confirm_state::ConfirmDialog;
use crate::confirm_window::{show_confirm, show_switch};
use crate::log::{log, log_event};
use crate::pause_gate::NoticeTag;
use crate::picker_window::{PickerOutcome, PickerWindow};
use crate::screen::SwitchQuestion;
use crate::timer_worker::{WorkerRequest, WorkerSender};
use crate::token_window::TokenWindow;
use crate::ui_state::{Applied, UiCommand, UiState};

/// 확인 팝업에서 요청을 보낸 뒤 버튼을 막아 두는 시간. 기록이 실패해 팝업이 남으면 이 시간 뒤 다시 누를 수 있다.
const CONFIRM_BUSY: Duration = Duration::from_millis(1500);

/// UI 스레드가 끝나기를 기다리는 최대 시간. 넘으면 기다리지 않고 프로그램을 계속 끝낸다.
const JOIN_TIMEOUT: Duration = Duration::from_secs(3);

/// UI 스레드에 요청을 보내기만 하는 복제 가능한 손잡이. 다른 스레드로 넘겨도 된다.
/// UI 스레드가 이미 끝났다면 요청은 조용히 버려진다.
#[derive(Clone)]
pub struct UiRemote {
    tx: Sender<UiCommand>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
}

impl UiRemote {
    fn send(&self, command: UiCommand) {
        let _ = self.tx.send(command);
        if let Ok(ctx) = self.ctx.lock() {
            if let Some(ctx) = ctx.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    /// `show_fallback`과 같고, 창을 닫으면 번호표에 알린다.
    pub fn show_tracked_fallback(&self, title: &str, text: &str, tag: NoticeTag) {
        self.send(UiCommand::TrackedFallback {
            title: title.to_string(),
            text: text.to_string(),
            tag,
        });
    }

    /// 토스트를 못 띄웠을 때 같은 내용을 보여 주는 항상 위 창.
    pub fn show_fallback(&self, title: &str, text: &str) {
        self.send(UiCommand::Fallback {
            title: title.to_string(),
            text: text.to_string(),
        });
    }
}

/// UI 스레드에 요청을 보내는 쪽. 떨어뜨리면 UI 스레드를 끝내고 기다린다.
pub struct UiHandle {
    remote: UiRemote,
    thread: Option<JoinHandle<()>>,
}

impl UiHandle {
    fn send(&self, command: UiCommand) {
        self.remote.send(command);
    }

    /// 다른 스레드에서 쓸 보내기 전용 손잡이.
    pub fn remote(&self) -> UiRemote {
        self.remote.clone()
    }

    /// 빈 선택 팝업을 연다. 이미 열려 있으면 앞으로 가져온다.
    pub fn open_picker(&self) {
        self.send(UiCommand::OpenPicker);
    }

    /// 기록 확인 팝업을 연다.
    pub fn open_confirm(&self, dialog: ConfirmDialog) {
        self.send(UiCommand::OpenConfirm(dialog));
    }

    /// 워커가 알린 타이머 상태를 UI 스레드에 전한다. 확인 팝업은 상태가 확인 대기를 벗어나면 닫힌다.
    pub fn set_status(&self, status: focus_timer::service::TimerStatus) {
        self.send(UiCommand::Status(status));
    }

    /// 떠 있는 기록 확인 팝업을 앞으로 가져온다.
    pub fn focus_confirm(&self) {
        self.send(UiCommand::FocusConfirm);
    }

    /// "현재 작업을 종료하고 [새 할 일]을 시작할까요?" 질문 창을 연다.
    pub fn ask_switch(&self, question: SwitchQuestion) {
        self.send(UiCommand::AskSwitch(question));
    }

    /// Todoist 토큰 입력 창을 연다. 이미 열려 있으면 앞으로 가져온다.
    pub fn open_token_settings(&self) {
        self.send(UiCommand::OpenTokenSettings);
    }

    /// 토스트를 못 띄웠을 때 같은 내용을 보여 주는 항상 위 창.
    pub fn show_fallback(&self, title: &str, text: &str) {
        self.remote.show_fallback(title, text);
    }
}

impl Drop for UiHandle {
    fn drop(&mut self) {
        self.send(UiCommand::Quit);
        let Some(thread) = self.thread.take() else {
            return;
        };
        let deadline = Instant::now() + JOIN_TIMEOUT;
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                log("UI 스레드 종료를 기다리다 시간이 지나 그대로 끝냅니다");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = thread.join();
    }
}

/// UI 스레드를 시작한다. `cache`는 선택 팝업과 토큰 창이, `worker`는 팝업들의 선택 결과를 타이머로 보내는 데,
/// `sender`는 토큰 창이 저장 성공을 전송 스레드에 알리는 데 쓴다.
pub fn spawn(cache: Arc<TaskCache>, worker: WorkerSender, sender: SignalHandle) -> UiHandle {
    let (tx, rx) = channel();
    let ctx_slot = Arc::new(Mutex::new(None));
    let slot = ctx_slot.clone();
    let thread = std::thread::spawn(move || run(rx, slot, cache, worker, sender));
    UiHandle {
        remote: UiRemote { tx, ctx: ctx_slot },
        thread: Some(thread),
    }
}

fn run(
    rx: Receiver<UiCommand>,
    ctx_slot: Arc<Mutex<Option<egui::Context>>>,
    cache: Arc<TaskCache>,
    worker: WorkerSender,
    sender: SignalHandle,
) {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_visible(false)
            .with_taskbar(false)
            .with_inner_size([1.0, 1.0]),
        // 메인 스레드가 아닌 곳에서 이벤트 루프를 만든다.
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    let result = eframe::run_native(
        "PKM Sync UI",
        options,
        Box::new(move |cc| {
            if let Ok(mut slot) = ctx_slot.lock() {
                *slot = Some(cc.egui_ctx.clone());
            }
            // 이 시점 전에 도착해 밀려 있는 명령(대체 창, 종료)을 처리하도록 첫 프레임을 요청한다.
            cc.egui_ctx
                .send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            cc.egui_ctx.request_repaint();
            Ok(Box::new(UiApp::new(rx, cache, worker, sender)))
        }),
    );
    if let Err(e) = result {
        log(format!("UI 스레드 오류: {e}"));
    }
}

/// 루트 창을 숨겨 두는 프레임 수. eframe은 첫 프레임을 그린 뒤 창을 보이게 하므로 그 뒤에 다시 숨겨야 한다.
const HIDE_ROOT_FRAMES: u8 = 3;

struct UiApp {
    rx: Receiver<UiCommand>,
    state: UiState,
    cache: Arc<TaskCache>,
    worker: WorkerSender,
    sender: SignalHandle,
    picker: Option<PickerWindow>,
    token: Option<TokenWindow>,
    /// 기록 확인 팝업의 분 입력 오류 안내.
    confirm_error: Option<String>,
    /// 확인 팝업에서 요청을 보낸 시각. 잠시 동안 버튼을 막아 두 번 보내지 않게 한다.
    confirm_sent_at: Option<Instant>,
    hide_root_frames: u8,
}

impl UiApp {
    fn new(
        rx: Receiver<UiCommand>,
        cache: Arc<TaskCache>,
        worker: WorkerSender,
        sender: SignalHandle,
    ) -> Self {
        Self {
            rx,
            state: UiState::default(),
            cache,
            worker,
            sender,
            picker: None,
            token: None,
            confirm_error: None,
            confirm_sent_at: None,
            hide_root_frames: 0,
        }
    }

    fn handle_commands(&mut self, ctx: &egui::Context) {
        for applied in self.state.apply_pending(&self.rx) {
            match applied {
                Applied::PickerOpened => {
                    log_event("선택 팝업 열기");
                    self.picker = Some(PickerWindow::open(self.cache.clone(), ctx));
                }
                Applied::PickerFocused => log_event("선택 팝업 열기"),
                Applied::ConfirmOpened => {
                    self.confirm_error = None;
                    log_event("기록 확인 팝업 열기");
                }
                Applied::ConfirmFocused => log("기록 확인 팝업을 앞으로"),
                Applied::SwitchAsked => log("다른 할 일 시작 질문"),
                Applied::StatusUpdated => {
                    if self.state.confirm.is_none() {
                        self.confirm_sent_at = None;
                    }
                }
                Applied::TokenSettingsOpened | Applied::TokenSettingsFocused => {
                    log_event("토큰 설정 창 열기")
                }
                Applied::FallbackOpened(title) => log(format!("대체 창 열기: {title}")),
                Applied::QuitRequested => {}
            }
        }
        if self.state.quit_requested {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for UiApp {
    /// 루트 창이 숨겨져 있어도 요청이 오면 불린다.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_commands(ctx);
        if self.hide_root_frames < HIDE_ROOT_FRAMES {
            self.hide_root_frames += 1;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if self.state.keep_painting() {
            // 숨긴 루트 창 안에서 자식 창을 그리려면 한 프레임씩 계속 요청해야 한다.
            // 마지막 창을 닫은 뒤에도 몇 프레임 더 그려야 닫힌 창이 화면에서 사라진다.
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.show_picker(&ctx);
        self.show_confirm(&ctx);
        self.show_switch(&ctx);
        self.show_token_settings(&ctx);
        self.show_fallbacks(&ctx);
    }
}

impl UiApp {
    fn show_picker(&mut self, ctx: &egui::Context) {
        if !self.state.picker_open {
            self.picker = None;
            return;
        }
        let focus = std::mem::take(&mut self.state.focus_picker);
        let Some(window) = self.picker.as_mut() else {
            return;
        };
        match window.show(ctx, focus) {
            PickerOutcome::Keep => {}
            PickerOutcome::Close => self.close_picker(),
            PickerOutcome::Start(task) => {
                log_event("선택 팝업: 고른 할 일로 시작 요청");
                let _ = self.worker.send(WorkerRequest::Event(
                    focus_timer::state_machine::TimerEvent::Start(task),
                ));
                self.close_picker();
            }
        }
    }

    fn close_picker(&mut self) {
        self.state.close_picker();
        self.picker = None;
        log("선택 팝업 닫기");
    }

    fn show_confirm(&mut self, ctx: &egui::Context) {
        let focus = std::mem::take(&mut self.state.focus_confirm);
        let busy = self
            .confirm_sent_at
            .is_some_and(|at| at.elapsed() < CONFIRM_BUSY);
        let Some(dialog) = self.state.confirm.as_mut() else {
            return;
        };
        // 팝업은 닫지 않는다. 워커가 상태를 알리면 `UiState`가 닫고, 기록이 실패하면 남아서 다시 누를 수 있다.
        if show_confirm(
            ctx,
            dialog,
            &mut self.confirm_error,
            focus,
            busy,
            &self.worker,
        ) {
            self.confirm_sent_at = Some(Instant::now());
            log("기록 확인 팝업: 요청 보냄");
        }
    }

    fn show_switch(&mut self, ctx: &egui::Context) {
        let focus = std::mem::take(&mut self.state.focus_switch);
        let Some(question) = self.state.switch.as_ref() else {
            return;
        };
        if show_switch(ctx, question, focus, &self.worker) {
            self.state.close_switch();
        }
    }

    fn show_token_settings(&mut self, ctx: &egui::Context) {
        if !self.state.token_open {
            self.token = None;
            return;
        }
        let focus = std::mem::take(&mut self.state.focus_token);
        let window = self
            .token
            .get_or_insert_with(|| TokenWindow::new(self.cache.clone(), self.sender.clone()));
        if window.show(ctx, focus) {
            self.state.close_token();
            self.token = None;
        }
    }

    fn show_fallbacks(&mut self, ctx: &egui::Context) {
        let mut closed = Vec::new();
        for window in &self.state.fallbacks {
            let builder = ViewportBuilder::default()
                .with_title(window.title.clone())
                .with_inner_size([380.0, 160.0])
                .with_always_on_top();
            let id = ViewportId::from_hash_of(("fallback", window.id));
            ctx.show_viewport_immediate(id, builder, |ui, _class| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.heading(&window.title);
                    ui.label(&window.text);
                    ui.add_space(12.0);
                    if ui.button("확인").clicked() {
                        closed.push(window.id);
                    }
                });
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    closed.push(window.id);
                }
            });
        }
        if !closed.is_empty() {
            self.state.close_fallbacks(&closed);
            log("대체 창 닫기");
        }
    }
}
