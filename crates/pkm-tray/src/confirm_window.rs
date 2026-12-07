//! 기록 확인 팝업과 "다른 할 일 시작" 질문 창 (egui). (작업 카드 14 기준 4·5)
//! 문구·분 검증·누른 버튼이 보낼 이벤트는 `ConfirmDialog`, `SwitchQuestion`(순수 로직)이 정하고, 여기서는 그리고 워커에 보내기만 한다.
//! 확인 팝업은 버튼(Enter, Esc 포함)으로만 닫힌다(창 닫기 버튼은 무시): 기록 확인을 건너뛰고 닫히면 세션이 확인 대기 상태로 남기 때문이다.

use eframe::egui::{self, Key, Modifiers, ViewportBuilder, ViewportCommand, ViewportId};

use focus_timer::state_machine::TimerEvent;

use crate::confirm_state::{ConfirmButton, ConfirmDialog};
use crate::screen::SwitchQuestion;
use crate::timer_worker::{WorkerRequest, WorkerSender};

/// 기록 확인 팝업을 그린다. 이번 프레임에 워커로 요청을 보냈으면 true.
/// 창은 닫지 않는다: 워커가 알린 상태가 확인 대기를 벗어날 때 `UiState`가 닫고, 기록이 실패하면 남아서 다시 누를 수 있다.
/// `busy`면 요청을 보낸 직후라 버튼과 Enter를 잠시 막는다(두 번 보내지 않게).
/// `error`는 분 입력이 잘못됐을 때 보여 줄 안내이고, 팝업은 그대로 남는다.
pub fn show_confirm(
    ctx: &egui::Context,
    dialog: &mut ConfirmDialog,
    error: &mut Option<String>,
    focus: bool,
    busy: bool,
    worker: &WorkerSender,
) -> bool {
    let id = ViewportId::from_hash_of("confirm");
    // 1분 미만 질문은 길어 몇 줄로 접히므로 창을 높인다.
    let height = if dialog.is_short() { 290.0 } else { 230.0 };
    let builder = ViewportBuilder::default()
        .with_title("기록 확인")
        .with_inner_size([440.0, height])
        .with_always_on_top();
    let mut sent = false;
    ctx.show_viewport_immediate(id, builder, |ui, _class| {
        if focus {
            ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
        }
        // 창 닫기 버튼은 무시한다.
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let esc = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(dialog.question());
            ui.add_space(8.0);
            let label = dialog.complete_label();
            ui.checkbox(&mut dialog.complete, label);
            draw_edit(ui, dialog, error);
            ui.add_space(8.0);
            let mut event = ui
                .add_enabled_ui(!busy, |ui| draw_buttons(ui, dialog, error))
                .inner;
            if enter && event.is_none() && !busy {
                event = record_event(dialog, error);
            }
            // Esc는 [취소]와 같다: 종료를 취소하고 같은 세션으로 돌아간다.
            if esc && event.is_none() && !busy {
                event = Some(dialog.cancel());
            }
            if let Some(event) = event {
                let _ = worker.send(WorkerRequest::Event(event));
                sent = true;
            }
        });
    });
    sent
}

/// [수정]을 눌렀으면 분 입력칸과 오류 안내를 그린다.
fn draw_edit(ui: &mut egui::Ui, dialog: &mut ConfirmDialog, error: &mut Option<String>) {
    if let Some(text) = dialog.edit.as_mut() {
        ui.horizontal(|ui| {
            ui.label("기록할 분:");
            let edit = ui.add(egui::TextEdit::singleline(text).desired_width(80.0));
            if edit.changed() {
                *error = None;
            }
            if !edit.has_focus() && error.is_none() {
                edit.request_focus();
            }
        });
    }
    if let Some(message) = error.as_ref() {
        ui.colored_label(ui.visuals().error_fg_color, message);
    }
}

/// 팝업 상태가 정한 버튼들을 그린다. 누른 버튼이 보낼 이벤트를 돌려준다.
/// [기록]은 Enter와 같은 경로라 수정한 분을 쓰고, 잘못된 입력이면 안내만 남기고 아무것도 보내지 않는다.
fn draw_buttons(
    ui: &mut egui::Ui,
    dialog: &mut ConfirmDialog,
    error: &mut Option<String>,
) -> Option<TimerEvent> {
    let mut event = None;
    ui.horizontal(|ui| {
        for button in dialog.buttons() {
            if !ui.button(dialog.button_label(button)).clicked() {
                continue;
            }
            match button {
                ConfirmButton::Record => event = record_event(dialog, error),
                ConfirmButton::Edit => {
                    dialog.start_edit();
                    // 안내가 남아 있으면 입력칸이 포커스를 받지 못한다.
                    *error = None;
                }
                ConfirmButton::Discard => event = Some(dialog.discard()),
                ConfirmButton::Cancel => event = Some(dialog.cancel()),
            }
        }
    });
    event
}

/// [기록]과 Enter: 보낼 이벤트. 잘못된 입력이면 안내만 남긴다.
fn record_event(dialog: &ConfirmDialog, error: &mut Option<String>) -> Option<TimerEvent> {
    match dialog.record_button() {
        Ok(event) => Some(event),
        Err(e) => {
            *error = Some(e.to_string());
            None
        }
    }
}

/// "현재 작업을 종료하고 [새 할 일]을 시작할까요?" 창을 그린다. 닫아야 하면 true.
/// [예]면 `StopAndStart`를 보내고, [아니오]·Esc·창 닫기는 아무것도 보내지 않는다.
pub fn show_switch(
    ctx: &egui::Context,
    question: &SwitchQuestion,
    focus: bool,
    worker: &WorkerSender,
) -> bool {
    let id = ViewportId::from_hash_of("switch");
    let builder = ViewportBuilder::default()
        .with_title("다른 할 일 시작")
        .with_inner_size([420.0, 150.0])
        .with_always_on_top();
    let mut answer: Option<bool> = None;
    ctx.show_viewport_immediate(id, builder, |ui, _class| {
        // 열릴 때 한 번만 앞으로 가져온다. 매 프레임 가져오면 다른 창으로 옮겨 갈 수 없다.
        if focus {
            ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
        }
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            answer = Some(false);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            answer = Some(false);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label(question.text());
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("예").clicked() {
                    answer = Some(true);
                }
                if ui.button("아니오").clicked() {
                    answer = Some(false);
                }
            });
        });
    });
    let Some(yes) = answer else { return false };
    if let Some(event) = question.answer(yes) {
        let _ = worker.send(WorkerRequest::Event(event));
    }
    true
}
