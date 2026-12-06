//! 작업 카드 14 테스트 2: 확인 팝업 상태, UiRequest → 화면 명령, 다른 할 일 시작 질문, 툴팁 (기준 3·4·5·6·7).

use focus_timer::service::{TimerStatus, UiRequest};
use focus_timer::state_machine::{ConfirmRequest, Notice, PauseReason, TimerEvent};
use pkm_core::source::{Due, Priority, Task};
use pkm_tray::confirm_state::{parse_minutes, ConfirmDialog, MinutesError, MAX_MINUTES};
use pkm_tray::screen::{timer_tooltip, to_screen, ScreenCommand, SwitchQuestion};
use pkm_tray::tooltip::MAX_TOOLTIP_UNITS;

fn task(id: &str, title: &str) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

fn recurring(id: &str, title: &str) -> Task {
    Task {
        due: Some(Due {
            date: chrono::NaiveDate::from_ymd_opt(2031, 3, 9).unwrap(),
            time: None,
            is_recurring: true,
        }),
        ..task(id, title)
    }
}

fn request(t: Task, minutes: u32) -> ConfirmRequest {
    let is_recurring = t.due.as_ref().is_some_and(|d| d.is_recurring);
    ConfirmRequest {
        task: t,
        active_seconds: i64::from(minutes) * 60,
        minutes,
        is_recurring,
        next: None,
    }
}

// ---- 기준 4: 확인 팝업 ----

#[test]
fn confirm_question_names_task_and_minutes() {
    let d = ConfirmDialog::new(request(task("A", "보고서 쓰기"), 25));
    let q = d.question();
    assert!(q.starts_with("보고서 쓰기"), "{q}");
    assert!(q.contains("실제 작업시간 25분을 기록할까요?"), "{q}");
}

#[test]
fn complete_label_depends_on_recurring() {
    assert_eq!(
        ConfirmDialog::new(request(task("A", "a"), 5)).complete_label(),
        "Todoist 할 일도 완료 처리"
    );
    assert_eq!(
        ConfirmDialog::new(request(recurring("R", "r"), 5)).complete_label(),
        "이번 회차 완료"
    );
}

#[test]
fn record_and_enter_confirm_computed_minutes_with_checkbox() {
    let mut d = ConfirmDialog::new(request(task("A", "a"), 25));
    assert_eq!(
        d.record(),
        TimerEvent::Confirm {
            minutes: 25,
            complete: false
        }
    );
    assert_eq!(
        d.enter(),
        Ok(TimerEvent::Confirm {
            minutes: 25,
            complete: false
        }),
        "Enter는 [기록]"
    );
    d.complete = true;
    assert_eq!(
        d.record(),
        TimerEvent::Confirm {
            minutes: 25,
            complete: true
        }
    );
}

#[test]
fn discard_sends_discard() {
    let d = ConfirmDialog::new(request(task("A", "a"), 25));
    assert_eq!(d.discard(), TimerEvent::Discard);
}

#[test]
fn edit_is_prefilled_with_computed_minutes_and_enter_uses_it() {
    let mut d = ConfirmDialog::new(request(task("A", "a"), 25));
    d.start_edit();
    assert_eq!(d.edit.as_deref(), Some("25"), "계산값이 미리 채워져야 함");
    d.edit = Some(" 40 ".into());
    d.complete = true;
    assert_eq!(
        d.enter(),
        Ok(TimerEvent::Confirm {
            minutes: 40,
            complete: true
        })
    );
}

#[test]
fn invalid_edit_keeps_dialog_with_error() {
    let mut d = ConfirmDialog::new(request(task("A", "a"), 25));
    d.start_edit();
    d.edit = Some("abc".into());
    assert_eq!(d.enter(), Err(MinutesError::NotNumber));
    assert!(d.edit.is_some(), "잘못된 입력이면 입력칸이 남아야 함");
}

#[test]
fn minutes_validation() {
    assert_eq!(parse_minutes("25"), Ok(25));
    assert_eq!(parse_minutes("  7 "), Ok(7));
    assert_eq!(parse_minutes("1"), Ok(1));
    assert_eq!(parse_minutes(&MAX_MINUTES.to_string()), Ok(1440));
    assert_eq!(parse_minutes(""), Err(MinutesError::Empty));
    assert_eq!(parse_minutes("   "), Err(MinutesError::Empty));
    assert_eq!(parse_minutes("0"), Err(MinutesError::OutOfRange));
    assert_eq!(parse_minutes("1441"), Err(MinutesError::OutOfRange));
    for bad in ["abc", "-5", "2.5", "10분", "1e3"] {
        assert_eq!(parse_minutes(bad), Err(MinutesError::NotNumber), "{bad:?}");
    }
    for e in [
        MinutesError::Empty,
        MinutesError::NotNumber,
        MinutesError::OutOfRange,
    ] {
        assert!(!e.to_string().trim().is_empty(), "{e:?}");
    }
}

// ---- 기준 5: 진행 중 다른 할 일 선택 질문 ----

#[test]
fn switch_question_text_and_answers() {
    let q = SwitchQuestion {
        next: task("B", "회의 준비"),
    };
    let text = q.text();
    assert!(text.contains("현재 작업을 종료하고"), "{text}");
    assert!(text.contains("회의 준비"), "{text}");
    assert!(text.contains("시작할까요?"), "{text}");
    assert_eq!(
        q.answer(true),
        Some(TimerEvent::StopAndStart(task("B", "회의 준비")))
    );
    assert_eq!(q.answer(false), None);
}

// ---- 기준 6: UiRequest → 화면 명령 ----

#[test]
fn ask_stop_and_start_becomes_switch_question() {
    let b = task("B", "회의 준비");
    assert_eq!(
        to_screen(UiRequest::AskStopAndStart(b.clone())),
        vec![ScreenCommand::AskSwitch(SwitchQuestion { next: b })]
    );
}

#[test]
fn open_confirm_becomes_confirm_dialog_and_focus_passes_through() {
    let req = request(task("A", "a"), 25);
    assert_eq!(
        to_screen(UiRequest::OpenConfirmDialog(req.clone())),
        vec![ScreenCommand::OpenConfirm(ConfirmDialog::new(req))]
    );
    assert_eq!(
        to_screen(UiRequest::FocusConfirmDialog),
        vec![ScreenCommand::FocusConfirm]
    );
}

#[test]
fn status_update_becomes_set_status() {
    let st = TimerStatus::Running {
        task_title: "a".into(),
    };
    assert_eq!(
        to_screen(UiRequest::UpdateStatus(st.clone())),
        vec![ScreenCommand::SetStatus(st)]
    );
}

#[test]
fn notices_become_toasts_keeping_persistence() {
    let short = to_screen(UiRequest::ShowNotice {
        notice: Notice::ShortSessionDiscarded,
        persistent: false,
    });
    assert_eq!(
        short,
        vec![ScreenCommand::Toast {
            text: "1분 미만이라 기록하지 않았습니다".into(),
            persistent: false
        }]
    );
    let paused = to_screen(UiRequest::ShowNotice {
        notice: Notice::AutoPaused {
            reason: PauseReason::Lock,
            task_title: "보고서".into(),
        },
        persistent: true,
    });
    match paused.as_slice() {
        [ScreenCommand::Toast { text, persistent }] => {
            assert!(*persistent);
            assert!(text.contains("보고서"), "{text}");
        }
        other => panic!("{other:?}"),
    }
    let none = to_screen(UiRequest::ShowNotice {
        notice: Notice::NoActiveSession,
        persistent: false,
    });
    assert!(matches!(
        none.as_slice(),
        [ScreenCommand::Toast {
            persistent: false,
            ..
        }]
    ));
}

#[test]
fn record_failure_and_recovery_first_become_visible_toasts() {
    let failed = to_screen(UiRequest::RecordFailed {
        message: "database is locked".into(),
    });
    match failed.as_slice() {
        [ScreenCommand::Toast { text, .. }] => assert!(text.contains("기록"), "{text}"),
        other => panic!("{other:?}"),
    }
    let first = to_screen(UiRequest::RecoveryFirst { pending: 2 });
    match first.as_slice() {
        [ScreenCommand::Toast { text, .. }] => {
            assert!(text.contains('2'), "{text}");
            assert!(text.contains("이전"), "{text}");
        }
        other => panic!("{other:?}"),
    }
}

// ---- 기준 3: 툴팁 ----

#[test]
fn tooltip_shows_state_task_and_elapsed_minutes() {
    let running = timer_tooltip(
        &TimerStatus::Running {
            task_title: "보고서 쓰기".into(),
        },
        12 * 60 + 30,
    );
    assert!(running.contains("보고서 쓰기"), "{running}");
    assert!(running.contains("12분"), "{running}");
    assert!(running.contains("진행"), "{running}");
    let paused = timer_tooltip(
        &TimerStatus::Paused {
            task_title: "보고서 쓰기".into(),
        },
        300,
    );
    assert!(paused.contains("일시정지"), "{paused}");
    assert!(paused.contains("5분"), "{paused}");
    let confirming = timer_tooltip(
        &TimerStatus::Confirming {
            task_title: "보고서 쓰기".into(),
        },
        1500,
    );
    assert!(confirming.contains("확인"), "{confirming}");
    let idle = timer_tooltip(&TimerStatus::Idle, 0);
    assert!(!idle.contains("보고서"), "{idle}");
    assert!(!idle.trim().is_empty());
}

#[test]
fn tooltip_with_long_title_fits_windows_limit() {
    let long = "아주 긴 할 일 제목 ".repeat(40);
    let tip = timer_tooltip(&TimerStatus::Running { task_title: long }, 3600);
    assert!(
        tip.encode_utf16().count() <= MAX_TOOLTIP_UNITS,
        "툴팁이 너무 김: {}",
        tip.encode_utf16().count()
    );
    assert!(tip.contains("60분"), "줄여도 경과 시간은 남아야 함: {tip}");
}
