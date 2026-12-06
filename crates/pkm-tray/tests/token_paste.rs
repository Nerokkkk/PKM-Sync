//! 작업 카드 13 회귀 테스트 (Master 점검 13-5): 가린 토큰 입력란에 붙여넣기(Ctrl+V)가 된다.
//! 원인은 eframe의 clipboard 기능이 꺼져 있어 윈도우 클립보드를 읽지 못한 것이다. 붙여넣기 이벤트를 받는 쪽은 egui가 맡으므로,
//! 헤드리스 egui로 붙여넣기·복사 동작을 확인하고, 클립보드 라이브러리가 빌드에 들어 있는지는 의존성 트리로 확인한다.
#![cfg(windows)]

use std::process::Command;

use eframe::egui::{self, Event, Key, Modifiers, OutputCommand};

fn run_frame(
    ctx: &egui::Context,
    time: f64,
    events: Vec<Event>,
    text: &mut String,
) -> Vec<OutputCommand> {
    let input = egui::RawInput {
        time: Some(time),
        events,
        focused: true,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .id(egui::Id::unique("paste-test"))
                .password(true),
        );
        response.request_focus();
    });
    output.textures_delta.clear();
    output.platform_output.commands
}

#[test]
fn paste_event_fills_masked_input() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    run_frame(&ctx, 0.0, vec![], &mut text);
    run_frame(
        &ctx,
        0.1,
        vec![Event::Paste("fake0token0abc".into())],
        &mut text,
    );
    assert_eq!(text, "fake0token0abc");
}

#[test]
fn copy_and_cut_are_blocked_on_masked_input() {
    let ctx = egui::Context::default();
    let mut text = "fake0token0abc".to_string();
    run_frame(&ctx, 0.0, vec![], &mut text);
    let select_all = Event::Key {
        key: Key::A,
        physical_key: Some(Key::A),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    run_frame(&ctx, 0.1, vec![select_all], &mut text);
    let commands = run_frame(&ctx, 0.2, vec![Event::Copy], &mut text);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, OutputCommand::CopyText(_))),
        "가린 입력란에서 복사가 됨"
    );
    let commands = run_frame(&ctx, 0.3, vec![Event::Cut], &mut text);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, OutputCommand::CopyText(_))),
        "가린 입력란에서 잘라내기가 클립보드에 씀"
    );
}

/// 클립보드 라이브러리(arboard)가 빌드 의존성에 있어야 Ctrl+V가 윈도우 클립보드를 읽는다.
/// eframe의 clipboard 기능을 끄면 이 시험이 실패한다.
#[test]
fn clipboard_support_is_built_in() {
    let out = Command::new(env!("CARGO"))
        .args(["tree", "-p", "pkm-tray", "-i", "arboard", "--offline"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree 실행");
    assert!(
        out.status.success(),
        "arboard가 의존성에 없음(eframe clipboard 기능이 꺼짐): {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
