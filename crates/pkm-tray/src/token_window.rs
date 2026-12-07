//! Todoist 토큰 입력 창 (egui). (작업 카드 13 기준 5·6)
//! 입력란은 가려서 보여 주고, [저장]은 자격 증명 관리자에, [연결 확인]은 백그라운드 스레드에서 오늘 목록을 한 번 불러온다.
//! 토큰은 로그·화면 문구·오류에 싣지 않는다. 동작은 `TokenForm`(순수 로직)이 맡고 이 파일은 그리기만 한다.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use focus_timer::task_cache::TaskCache;
use pkm_core::source::todoist::TodoistClient;

use crate::comment_sender::{SenderSignal, SignalHandle};
use crate::log::log;
use crate::token_form::TokenForm;
use crate::token_settings::{check_connection, credential_store, ConnectionCheck};

/// 토큰 입력란의 위젯 번호. 실행 취소 이력을 찾아 비울 때 쓴다.
const INPUT_ID: &str = "token-input";

/// 입력란의 실행 취소 이력(egui `TextEditState`의 undoer)을 비운다.
/// 이력에는 입력했던 평문 토큰이 남으므로 저장하거나 창을 닫을 때 지운다.
fn clear_undo_history(ctx: &egui::Context) {
    let id = egui::Id::unique(INPUT_ID);
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.clear_undoer();
        egui::TextEdit::store_state(ctx, id, state);
    }
}

/// 열려 있는 토큰 입력 창 하나.
pub struct TokenWindow {
    cache: Arc<TaskCache>,
    sender: SignalHandle,
    form: TokenForm,
    tx: Sender<(u64, ConnectionCheck)>,
    rx: Receiver<(u64, ConnectionCheck)>,
}

impl TokenWindow {
    /// `cache`와 `sender`는 새 토큰을 저장했을 때 다시 불러오고 밀린 기록을 보내게 알리는 데 쓴다.
    pub fn new(cache: Arc<TaskCache>, sender: SignalHandle) -> Self {
        let (tx, rx) = channel();
        Self {
            cache,
            sender,
            form: TokenForm::default(),
            tx,
            rx,
        }
    }

    /// 창을 그린다. 닫아야 하면 true. 닫을 때 입력란을 비운다.
    pub fn show(&mut self, ctx: &egui::Context, focus: bool) -> bool {
        while let Ok((request, check)) = self.rx.try_recv() {
            log(format!("토큰 연결 확인: {}", check.message()));
            self.form.finish_check_for(request, &check);
        }
        let id = ViewportId::from_hash_of("token-settings");
        let builder = ViewportBuilder::default()
            .with_title("Todoist 토큰 설정")
            .with_inner_size([440.0, 230.0]);
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |ui, _class| {
            if focus {
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            }
            egui::CentralPanel::default().show(ui, |ui| self.draw(ui));
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                close = true;
            }
        });
        if close {
            self.form.input.clear();
            clear_undo_history(ctx);
            log("토큰 설정 창 닫기");
        }
        close
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        ui.heading("Todoist 토큰 설정");
        ui.label("Todoist 설정 > 연동 > 개발자의 API 토큰을 붙여 넣어 주세요.");
        ui.add_space(8.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.form.input)
                .id(egui::Id::unique(INPUT_ID))
                .password(true)
                .hint_text("API 토큰")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("저장").clicked() && self.form.save(&credential_store()) {
                log("토큰 저장: 성공");
                self.cache.token_changed();
                self.sender.signal(SenderSignal::TokenSaved);
                clear_undo_history(ui.ctx());
            }
            if ui
                .add_enabled(!self.form.checking, egui::Button::new("연결 확인"))
                .clicked()
                && self.form.begin_check()
            {
                self.spawn_check(ui.ctx().clone(), self.form.request);
            }
        });
        ui.add_space(8.0);
        if let Some(result) = &self.form.result {
            ui.label(result);
        }
    }

    /// 저장된 토큰으로 오늘 목록을 한 번 불러오는 스레드. 끝나면 창을 다시 그리게 깨운다.
    fn spawn_check(&self, ctx: egui::Context, request: u64) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let check = check_connection(&credential_store(), |token| TodoistClient::new(token));
            let _ = tx.send((request, check));
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 한 프레임을 그린다: 입력란 하나와 주어진 이벤트.
    fn frame(ctx: &egui::Context, time: f64, events: Vec<egui::Event>, text: &mut String) {
        let input = egui::RawInput {
            time: Some(time),
            events,
            focused: true,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let edit = egui::TextEdit::singleline(text)
                .id(egui::Id::unique(INPUT_ID))
                .password(true);
            let response = ui.add(edit);
            response.request_focus();
        });
        output.textures_delta.clear();
    }

    fn undo_count(ctx: &egui::Context) -> String {
        let state = egui::TextEdit::load_state(ctx, egui::Id::unique(INPUT_ID)).unwrap();
        format!("{:?}", state.undoer())
    }

    #[test]
    fn clearing_undo_history_drops_typed_text() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        frame(&ctx, 0.0, vec![], &mut text);
        for (i, ch) in ["a", "b", "c"].into_iter().enumerate() {
            let t = 1.0 + i as f64 * 3.0;
            frame(&ctx, t, vec![egui::Event::Text(ch.into())], &mut text);
            frame(&ctx, t + 2.0, vec![], &mut text);
        }
        assert_eq!(text, "abc");
        assert!(
            !undo_count(&ctx).contains("undo count: 0"),
            "시험 준비: 실행 취소 이력이 쌓여야 함: {}",
            undo_count(&ctx)
        );
        clear_undo_history(&ctx);
        assert!(
            undo_count(&ctx).contains("undo count: 0"),
            "{}",
            undo_count(&ctx)
        );
    }
}
