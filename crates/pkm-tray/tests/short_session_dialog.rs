//! 작업 카드 20: "1분 미만" 확인 팝업 상태 (질문, 버튼, 분 수정). 윈도우 없이 확인한다.

use focus_timer::state_machine::{ConfirmRequest, TimerEvent};
use pkm_core::source::{Priority, Task};
use pkm_tray::confirm_state::{ConfirmButton, ConfirmDialog};

fn task(title: &str) -> Task {
    Task {
        id: "A".into(),
        title: title.into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

fn dialog(active_seconds: i64) -> ConfirmDialog {
    let minutes = ((active_seconds + 30) / 60).max(1) as u32;
    ConfirmDialog::new(ConfirmRequest {
        task: task("보고서 쓰기"),
        active_seconds,
        minutes,
        is_recurring: false,
        next: None,
    })
}

const SHORT_QUESTION: &str =
    "작업시간이 1분 미만입니다. 시간을 고쳐 기록할까요, 저장하지 않고 끝낼까요?";

// ---- 기준 1: 질문과 버튼 ----

#[test]
fn under_sixty_seconds_is_short() {
    assert!(dialog(0).is_short());
    assert!(dialog(40).is_short());
    assert!(dialog(59).is_short());
    assert!(!dialog(60).is_short());
    assert!(!dialog(1500).is_short());
}

#[test]
fn short_question_names_task() {
    let q = dialog(40).question();
    assert!(q.contains("보고서 쓰기"), "{q}");
    assert!(q.contains(SHORT_QUESTION), "{q}");
}

#[test]
fn short_dialog_buttons_and_labels() {
    let d = dialog(40);
    assert_eq!(
        d.buttons(),
        vec![
            ConfirmButton::Edit,
            ConfirmButton::Discard,
            ConfirmButton::Cancel
        ]
    );
    let labels: Vec<&str> = d.buttons().into_iter().map(|b| d.button_label(b)).collect();
    assert_eq!(labels, vec!["수정", "저장 안 하고 종료", "취소"]);
}

// ---- 기준 4: 60초 이상은 그대로 ----

#[test]
fn normal_dialog_keeps_question_and_buttons() {
    let d = dialog(1500);
    let q = d.question();
    assert!(q.contains("실제 작업시간 25분을 기록할까요?"), "{q}");
    assert!(!q.contains("1분 미만"), "{q}");
    assert_eq!(
        d.buttons(),
        vec![
            ConfirmButton::Record,
            ConfirmButton::Edit,
            ConfirmButton::Discard,
            ConfirmButton::Cancel
        ]
    );
    let labels: Vec<&str> = d.buttons().into_iter().map(|b| d.button_label(b)).collect();
    assert_eq!(labels, vec!["기록", "수정", "버리기", "취소"]);
}

// ---- 기준 2: [수정]·[저장 안 하고 종료]·[취소] ----

#[test]
fn short_edit_opens_minutes_input_and_enter_confirms_it() {
    let mut d = dialog(40);
    d.start_edit();
    assert_eq!(
        d.edit.as_deref(),
        Some("1"),
        "1분 미만은 1분이 미리 채워져야 함"
    );
    d.edit = Some("5".into());
    d.complete = true;
    assert_eq!(
        d.enter(),
        Ok(TimerEvent::Confirm {
            minutes: 5,
            complete: true
        })
    );
    assert_eq!(d.record_button(), d.enter(), "[기록]과 Enter가 같아야 함");
}

#[test]
fn short_edit_rejects_out_of_range() {
    let mut d = dialog(40);
    d.start_edit();
    for bad in ["0", "1441", "abc", ""] {
        d.edit = Some(bad.into());
        assert!(d.enter().is_err(), "{bad:?}가 통과함");
    }
}

#[test]
fn short_enter_without_edit_does_not_record() {
    // 1분 미만 팝업에는 [기록]이 없으므로, 수정하지 않고 Enter를 눌러도 계산값(1분)으로 확정하지 않는다.
    let d = dialog(40);
    assert!(
        !matches!(d.enter(), Ok(TimerEvent::Confirm { .. })),
        "수정하지 않았는데 확정됨: {:?}",
        d.enter()
    );
}

#[test]
fn short_discard_and_cancel_events() {
    let d = dialog(40);
    assert_eq!(d.discard(), TimerEvent::Discard);
    assert_eq!(d.cancel(), TimerEvent::Cancel);
}
