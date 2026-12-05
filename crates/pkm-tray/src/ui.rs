//! egui 창: 빈 선택 팝업과 토스트 대체 창. (작업 카드 11 기준 6, TRD 12장 "egui와 트레이 이벤트 루프 통합")
//!
//! 통합 방식: **별도 UI 스레드**. winit은 프로세스에서 이벤트 루프를 한 번만 만들 수 있으므로(`RecreationAttempt`),
//! UI 스레드에서 `eframe`을 한 번만 돌리고 루트 창은 계속 숨겨 둔다. 선택 팝업과 대체 창은 그 안의 자식 창(viewport)이며,
//! 열고 닫는 요청은 채널로 보내고 `egui::Context::request_repaint`로 UI 스레드를 깨운다.
//! 메인 스레드는 숨김 창의 윈도우 메시지 루프(트레이·단축키·세션·전원)만 맡아 UI와 서로 막지 않는다.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use winit::platform::windows::EventLoopBuilderExtWindows;

use crate::log::log;

/// UI 스레드에 보내는 요청.
enum UiCommand {
    OpenPicker,
    Fallback { title: String, text: String },
    Quit,
}

/// UI 스레드에 요청을 보내는 쪽. 떨어뜨리면 UI 스레드를 끝내고 기다린다.
pub struct UiHandle {
    tx: Sender<UiCommand>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    thread: Option<JoinHandle<()>>,
}

impl UiHandle {
    fn send(&self, command: UiCommand) {
        let _ = self.tx.send(command);
        if let Ok(ctx) = self.ctx.lock() {
            if let Some(ctx) = ctx.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    /// 빈 선택 팝업을 연다. 이미 열려 있으면 앞으로 가져온다.
    pub fn open_picker(&self) {
        self.send(UiCommand::OpenPicker);
    }

    /// 토스트를 못 띄웠을 때 같은 내용을 보여 주는 항상 위 창.
    pub fn show_fallback(&self, title: &str, text: &str) {
        self.send(UiCommand::Fallback {
            title: title.to_string(),
            text: text.to_string(),
        });
    }
}

impl Drop for UiHandle {
    fn drop(&mut self) {
        self.send(UiCommand::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// UI 스레드를 시작한다.
pub fn spawn() -> UiHandle {
    let (tx, rx) = channel();
    let ctx_slot = Arc::new(Mutex::new(None));
    let slot = ctx_slot.clone();
    let thread = std::thread::spawn(move || run(rx, slot));
    UiHandle {
        tx,
        ctx: ctx_slot,
        thread: Some(thread),
    }
}

fn run(rx: Receiver<UiCommand>, ctx_slot: Arc<Mutex<Option<egui::Context>>>) {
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
            Ok(Box::new(UiApp::new(rx)))
        }),
    );
    if let Err(e) = result {
        log(format!("UI 스레드 오류: {e}"));
    }
}

struct FallbackWindow {
    id: u64,
    title: String,
    text: String,
}

struct UiApp {
    rx: Receiver<UiCommand>,
    picker_open: bool,
    focus_picker: bool,
    fallbacks: Vec<FallbackWindow>,
    next_id: u64,
}

impl UiApp {
    fn new(rx: Receiver<UiCommand>) -> Self {
        Self {
            rx,
            picker_open: false,
            focus_picker: false,
            fallbacks: Vec::new(),
            next_id: 0,
        }
    }

    fn handle_commands(&mut self, ctx: &egui::Context) {
        while let Ok(command) = self.rx.try_recv() {
            match command {
                UiCommand::OpenPicker => {
                    if self.picker_open {
                        self.focus_picker = true;
                    }
                    self.picker_open = true;
                    log("선택 팝업 열기");
                }
                UiCommand::Fallback { title, text } => {
                    self.next_id += 1;
                    log(format!("대체 창 열기: {title}"));
                    self.fallbacks.push(FallbackWindow {
                        id: self.next_id,
                        title,
                        text,
                    });
                }
                UiCommand::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }

    fn has_windows(&self) -> bool {
        self.picker_open || !self.fallbacks.is_empty()
    }
}

impl eframe::App for UiApp {
    /// 루트 창이 숨겨져 있어도 요청이 오면 불린다.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_commands(ctx);
        if self.has_windows() {
            // 숨긴 루트 창 안에서 자식 창을 그리려면 한 프레임씩 계속 요청해야 한다.
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.picker_open {
            self.show_picker(&ctx);
        }
        self.show_fallbacks(&ctx);
    }
}

impl UiApp {
    fn show_picker(&mut self, ctx: &egui::Context) {
        let id = ViewportId::from_hash_of("picker");
        let builder = ViewportBuilder::default()
            .with_title("할 일 선택")
            .with_inner_size([420.0, 320.0]);
        let focus = std::mem::take(&mut self.focus_picker);
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |ui, _class| {
            if focus {
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            }
            egui::CentralPanel::default().show(ui, |ui| {
                ui.heading("할 일 선택");
                ui.label("빈 선택 팝업입니다. 한글이 깨지지 않고 보이는지 확인합니다.");
                ui.add_space(12.0);
                if ui.button("닫기").clicked() {
                    close = true;
                }
            });
            let ctx = ui.ctx();
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
        if close {
            self.picker_open = false;
            log("선택 팝업 닫기");
        }
    }

    fn show_fallbacks(&mut self, ctx: &egui::Context) {
        let mut closed = Vec::new();
        for window in &self.fallbacks {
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
            self.fallbacks.retain(|w| !closed.contains(&w.id));
            log("대체 창 닫기");
        }
    }
}
