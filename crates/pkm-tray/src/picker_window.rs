//! 할 일 선택 팝업 (egui). (작업 카드 14 기준 1·2)
//! 캐시의 지금 목록으로 바로 그리고, 갱신이 필요하면 백그라운드 스레드가 Todoist에서 새로 받아 목록을 바꾼다.
//! 목록·선택·키 규칙은 `PickerState`(순수 로직)가 맡고, 이 파일은 그리기와 갱신 스레드만 다룬다.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use chrono::{FixedOffset, Local};
use eframe::egui::{self, Key, Modifiers, ViewportBuilder, ViewportCommand, ViewportId};
use focus_timer::picker::PickerRow;
use focus_timer::task_cache::{CacheStatus, TaskCache};
use pkm_core::source::todoist::TodoistClient;
use pkm_core::source::Task;
use pkm_core::token::TokenStore;

use crate::log::log;
use crate::picker_state::{PickerAction, PickerKey, PickerState};
use crate::token_settings::credential_store;

/// 팝업을 그린 결과.
pub enum PickerOutcome {
    Keep,
    Close,
    Start(Task),
}

/// 백그라운드 갱신이 끝났다는 알림. `no_token`이면 저장된 토큰이 없어 부르지 않았다.
struct RefreshDone {
    no_token: bool,
}

/// 열려 있는 선택 팝업 하나.
pub struct PickerWindow {
    state: PickerState,
    query: String,
    note: Option<String>,
    cache: Arc<TaskCache>,
    tx: Sender<RefreshDone>,
    rx: Receiver<RefreshDone>,
    first_frame: bool,
}

impl PickerWindow {
    /// 캐시의 지금 목록으로 바로 만든다. 갱신이 필요하면 뒤에서 시작한다.
    pub fn open(cache: Arc<TaskCache>, ctx: &egui::Context) -> Self {
        let snapshot = cache.snapshot();
        let (tx, rx) = channel();
        let window = Self {
            state: PickerState::new(
                snapshot.today,
                snapshot.overdue,
                false,
                snapshot.status == CacheStatus::Loading,
                local_offset(),
            ),
            query: String::new(),
            note: status_note(&snapshot.status),
            cache,
            tx,
            rx,
            first_frame: true,
        };
        if window.cache.should_refresh() {
            window.start_refresh(ctx);
        }
        window
    }

    fn start_refresh(&self, ctx: &egui::Context) {
        let (cache, tx, ctx) = (self.cache.clone(), self.tx.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("task-refresh".into())
            .spawn(move || {
                let no_token = match credential_store().get() {
                    Ok(Some(token)) => {
                        cache.refresh(&TodoistClient::new(token.expose()));
                        false
                    }
                    _ => true,
                };
                let _ = tx.send(RefreshDone { no_token });
                ctx.request_repaint();
            });
        if let Err(e) = spawned {
            log(format!("할 일 갱신 스레드 시작 실패: {e}"));
        }
    }

    /// 갱신이 끝났으면 새 목록으로 바꾼다.
    fn apply_refresh(&mut self) {
        let mut no_token = None;
        while let Ok(done) = self.rx.try_recv() {
            no_token = Some(done.no_token);
        }
        let Some(no_token) = no_token else { return };
        let snapshot = self.cache.snapshot();
        self.state.set_lists(snapshot.today, snapshot.overdue);
        self.note = if no_token {
            Some(
                "Todoist 토큰이 없습니다. 트레이 메뉴 [Todoist 토큰 설정]에서 저장해 주세요."
                    .into(),
            )
        } else {
            status_note(&snapshot.status)
        };
    }

    /// 창을 그린다. `focus`면 앞으로 가져온다.
    pub fn show(&mut self, ctx: &egui::Context, focus: bool) -> PickerOutcome {
        self.apply_refresh();
        let id = ViewportId::from_hash_of("picker");
        let builder = ViewportBuilder::default()
            .with_title("할 일 선택")
            .with_inner_size([460.0, 420.0]);
        let mut outcome = PickerOutcome::Keep;
        ctx.show_viewport_immediate(id, builder, |ui, _class| {
            if focus || self.first_frame {
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            }
            if let Some(action) = self.handle_keys(ui) {
                outcome = action;
            }
            egui::CentralPanel::default().show(ui, |ui| self.draw(ui, &mut outcome));
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                outcome = PickerOutcome::Close;
            }
        });
        self.first_frame = false;
        outcome
    }

    /// ↑↓ Enter Esc. 검색창이 가져가기 전에 먼저 처리한다.
    fn handle_keys(&mut self, ui: &mut egui::Ui) -> Option<PickerOutcome> {
        let pressed =
            |ui: &mut egui::Ui, key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        for (key, picker_key) in [
            (Key::ArrowUp, PickerKey::Up),
            (Key::ArrowDown, PickerKey::Down),
            (Key::Enter, PickerKey::Enter),
            (Key::Escape, PickerKey::Esc),
        ] {
            if pressed(ui, key) {
                return match self.state.key(picker_key) {
                    PickerAction::Start(task) => Some(PickerOutcome::Start(task)),
                    PickerAction::Close => Some(PickerOutcome::Close),
                    PickerAction::None => None,
                };
            }
        }
        None
    }

    fn draw(&mut self, ui: &mut egui::Ui, outcome: &mut PickerOutcome) {
        ui.heading("할 일 선택");
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("검색")
                .desired_width(f32::INFINITY),
        );
        if self.first_frame {
            search.request_focus();
        }
        if search.changed() {
            self.state.set_query(&self.query);
        }
        let mut overdue = self.state.show_overdue();
        if ui.checkbox(&mut overdue, "기한 지난 할 일 표시").changed() {
            self.state.set_show_overdue(overdue);
        }
        if self.state.loading() {
            ui.label("불러오는 중...");
        }
        if let Some(note) = &self.note {
            ui.colored_label(ui.visuals().warn_fg_color, note);
        }
        ui.separator();
        self.draw_rows(ui, outcome);
    }

    fn draw_rows(&mut self, ui: &mut egui::Ui, outcome: &mut PickerOutcome) {
        let selected_id = self.state.selected().map(|t| t.id.clone());
        let mut clicked: Option<Task> = None;
        let mut started: Option<Task> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for row in self.state.rows() {
                match row {
                    PickerRow::Divider => {
                        ui.separator();
                    }
                    PickerRow::Task(task) => {
                        let is_selected = selected_id.as_deref() == Some(task.id.as_str());
                        let label = format!("[{:?}] {}", task.priority, task.title);
                        let response = ui.selectable_label(is_selected, label);
                        if is_selected {
                            response.scroll_to_me(None);
                        }
                        if response.double_clicked() {
                            started = Some(task.clone());
                        } else if response.clicked() {
                            clicked = Some(task.clone());
                        }
                    }
                }
            }
        });
        if let Some(task) = started {
            *outcome = PickerOutcome::Start(task);
        } else if let Some(task) = clicked {
            self.state.select(&task.id);
        }
    }
}

fn local_offset() -> FixedOffset {
    *Local::now().offset()
}

/// 목록 아래에 보여 줄 안내. 정상이면 없다.
fn status_note(status: &CacheStatus) -> Option<String> {
    match status {
        CacheStatus::Loading | CacheStatus::Ready => None,
        CacheStatus::AuthRequired => Some(
            "Todoist 토큰이 올바르지 않습니다. 트레이 메뉴 [Todoist 토큰 설정]에서 다시 입력해 주세요."
                .into(),
        ),
        CacheStatus::RetryLater => {
            Some("Todoist에 연결하지 못했습니다. 지금 목록은 이전에 받은 것입니다.".into())
        }
        CacheStatus::Failed => Some("할 일 목록을 받지 못했습니다. 로그를 확인해 주세요.".into()),
    }
}
