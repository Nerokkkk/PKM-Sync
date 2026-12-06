//! Todoist 토큰 입력 창 (egui). (작업 카드 13 기준 5·6)
//! 입력란은 가려서 보여 주고, [저장]은 자격 증명 관리자에, [연결 확인]은 백그라운드 스레드에서 오늘 목록을 한 번 불러온다.
//! 토큰은 로그·화면 문구·오류에 싣지 않는다. 동작은 `TokenForm`(순수 로직)이 맡고 이 파일은 그리기만 한다.

use std::sync::mpsc::{channel, Receiver, Sender};

use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportId};
use pkm_core::source::todoist::TodoistClient;

use crate::log::log;
use crate::token_form::TokenForm;
use crate::token_settings::{check_connection, credential_store, ConnectionCheck};

/// 열려 있는 토큰 입력 창 하나.
pub struct TokenWindow {
    form: TokenForm,
    tx: Sender<ConnectionCheck>,
    rx: Receiver<ConnectionCheck>,
}

impl Default for TokenWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenWindow {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self {
            form: TokenForm::default(),
            tx,
            rx,
        }
    }

    /// 창을 그린다. 닫아야 하면 true. 닫을 때 입력란을 비운다.
    pub fn show(&mut self, ctx: &egui::Context, focus: bool) -> bool {
        while let Ok(check) = self.rx.try_recv() {
            log(format!("토큰 연결 확인: {}", check.message()));
            self.form.finish_check(&check);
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
                .password(true)
                .hint_text("API 토큰")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("저장").clicked() && self.form.save(&credential_store()) {
                log("토큰 저장: 성공");
            }
            if ui
                .add_enabled(!self.form.checking, egui::Button::new("연결 확인"))
                .clicked()
                && self.form.begin_check()
            {
                self.spawn_check(ui.ctx().clone());
            }
        });
        ui.add_space(8.0);
        if let Some(result) = &self.form.result {
            ui.label(result);
        }
    }

    /// 저장된 토큰으로 오늘 목록을 한 번 불러오는 스레드. 끝나면 창을 다시 그리게 깨운다.
    fn spawn_check(&self, ctx: egui::Context) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let check = check_connection(&credential_store(), |token| TodoistClient::new(token));
            let _ = tx.send(check);
            ctx.request_repaint();
        });
    }
}
