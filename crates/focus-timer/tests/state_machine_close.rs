//! 작업 카드 6 테스트 2: 종료(Stop)·종료 후 시작(StopAndStart)·확인(Confirm/Discard) (기준 3·4·6).
//! 이벤트 연쇄로 상태를 만들고, 상태 종류와 효과만 본다.

mod common;

use common::*;
use focus_timer::duration_calc::Pause;
use focus_timer::state_machine::{
    comment_text, transition, ConfirmRequest, Effect, Notice, OutboxItem, State, TimerEvent,
};

fn confirm_request(fx: &[Effect]) -> ConfirmRequest {
    find(fx, |e| match e {
        Effect::OpenConfirmDialog(r) => Some(r.clone()),
        _ => None,
    })
    .unwrap_or_else(|| panic!("확인 팝업 효과 없음: {fx:?}"))
}

fn session_ended(fx: &[Effect]) -> (chrono::DateTime<chrono::Utc>, Vec<Pause>, i64) {
    find(fx, |e| match e {
        Effect::SessionEnded {
            ended_at,
            pauses,
            active_seconds,
        } => Some((*ended_at, pauses.clone(), *active_seconds)),
        _ => None,
    })
    .unwrap_or_else(|| panic!("세션 마감 효과 없음: {fx:?}"))
}

// ---- 표: Running + Stop (60초 이상) → Confirming, 확인 팝업 (기준 3) ----

#[test]
fn transition_running_stop_opens_confirm_with_minutes() {
    // 0초 시작, 100~160초 일시정지, 1500초 종료 → 1440초 = 24분
    let s0 = run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Pause, 100),
        (TimerEvent::Resume, 160),
    ]);
    let (s, fx) = transition(&s0, TimerEvent::Stop, t(1500));
    assert!(
        matches!(&s, State::Confirming(p) if p.next.is_none()),
        "{s:?}"
    );
    let (ended, _, secs) = session_ended(&fx);
    assert_eq!(ended, t(1500));
    assert_eq!(secs, 1440);
    let req = confirm_request(&fx);
    assert_eq!(req.task.id, "A");
    assert_eq!(req.active_seconds, 1440);
    assert_eq!(req.minutes, 24);
    assert!(!req.is_recurring);
    assert_eq!(req.next, None);
}

#[test]
fn transition_stop_at_exactly_60_seconds_confirms() {
    let (s, fx) = transition(&running(), TimerEvent::Stop, t(60));
    assert!(matches!(s, State::Confirming(_)), "{s:?}");
    assert_eq!(confirm_request(&fx).minutes, 1);
}

#[test]
fn transition_stop_recurring_task_marks_request() {
    let s0 = run(vec![(TimerEvent::Start(recurring_task("R")), 0)]);
    let (_, fx) = transition(&s0, TimerEvent::Stop, t(600));
    assert!(confirm_request(&fx).is_recurring);
}

// ---- 표: Paused + Stop (60초 이상) → Confirming, 열린 구간을 닫음 (기준 3) ----

#[test]
fn transition_paused_stop_closes_open_pause() {
    // 0초 시작, 900초 일시정지, 1500초 종료 → 마감은 일시정지 시작 900초, 900초 = 15분
    let (s, fx) = transition(&paused_at(900), TimerEvent::Stop, t(1500));
    assert!(matches!(s, State::Confirming(_)), "{s:?}");
    let (ended, pauses, secs) = session_ended(&fx);
    assert_eq!(ended, t(900));
    assert!(pauses.iter().all(|p| p.end.is_some()), "{pauses:?}");
    assert_eq!(secs, 900);
    assert_eq!(confirm_request(&fx).minutes, 15);
}

// ---- 표: Running/Paused + Stop (60초 미만) → Confirming, "1분 미만" 확인 팝업 (작업 카드 20, Master 결정으로 명세 변경) ----

#[test]
fn transition_stop_under_60_seconds_asks_instead_of_discarding() {
    let cases = [
        (running(), 59, 59),
        // 0초 시작, 30초 일시정지, 500초 종료 → 30초
        (paused_at(30), 500, 30),
    ];
    for (s0, stop_at, secs) in cases {
        let (s, fx) = transition(&s0, TimerEvent::Stop, t(stop_at));
        assert!(matches!(s, State::Confirming(_)), "{fx:?}");
        assert_eq!(confirm_request(&fx).active_seconds, secs);
        assert!(
            !has(&fx, |e| matches!(e, Effect::AutoDiscarded { .. })),
            "{fx:?}"
        );
        assert!(!fx.contains(&Effect::Notify {
            notice: Notice::ShortSessionDiscarded,
            persistent: false
        }));
        assert!(!has(&fx, |e| matches!(e, Effect::EnqueueOutbox(_))));
    }
}

// ---- 표: Running/Paused + StopAndStart(other) (60초 이상) → Confirming(next) (기준 4) ----

#[test]
fn transition_stop_and_start_keeps_next_task() {
    for s0 in [running(), paused_at(300)] {
        let (s, fx) = transition(&s0, TimerEvent::StopAndStart(task("B")), t(600));
        match &s {
            State::Confirming(p) => {
                assert_eq!(p.session.task.id, "A");
                assert_eq!(p.next, Some(task("B")));
            }
            other => panic!("Confirming이 아님: {other:?}"),
        }
        let req = confirm_request(&fx);
        assert_eq!(req.task.id, "A");
        assert_eq!(req.next, Some(task("B")));
        // 새 세션은 확인 뒤에 시작한다.
        assert!(!has(&fx, |e| matches!(e, Effect::SessionStarted { .. })));
    }
}

// ---- 표: Running/Paused + StopAndStart(other) (60초 미만) → Confirming(next), "1분 미만" 확인 팝업 (작업 카드 20) ----

#[test]
fn transition_stop_and_start_under_60_asks_and_keeps_next() {
    let (s, fx) = transition(&running(), TimerEvent::StopAndStart(task("B")), t(40));
    match &s {
        State::Confirming(p) => {
            assert_eq!(p.session.task.id, "A");
            assert_eq!(p.next, Some(task("B")));
        }
        other => panic!("Confirming이 아님: {other:?}"),
    }
    assert!(!has(&fx, |e| matches!(e, Effect::AutoDiscarded { .. })));
    assert!(
        !has(&fx, |e| matches!(e, Effect::SessionStarted { .. })),
        "확인 전에 새 세션을 시작함"
    );
    assert_eq!(confirm_request(&fx).active_seconds, 40);
}

// ---- 표: Confirming + Confirm → Idle, 확정 + 대기열 (기준 6) ----

#[test]
fn transition_confirm_enqueues_comment() {
    let (s, fx) = transition(
        &confirming(1500),
        TimerEvent::Confirm {
            minutes: 30,
            complete: false,
        },
        t(1600),
    );
    assert_eq!(s, State::Idle);
    assert!(fx.contains(&Effect::Confirmed {
        minutes: 30,
        complete: false
    }));
    let items: Vec<OutboxItem> = fx
        .iter()
        .filter_map(|e| match e {
            Effect::EnqueueOutbox(i) => Some(i.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        items,
        vec![OutboxItem::Comment {
            task_id: "A".into(),
            content: comment_text(30),
        }]
    );
}

#[test]
fn transition_confirm_with_complete_enqueues_close_task() {
    let (_, fx) = transition(
        &confirming(1500),
        TimerEvent::Confirm {
            minutes: 25,
            complete: true,
        },
        t(1600),
    );
    assert!(fx.contains(&Effect::Confirmed {
        minutes: 25,
        complete: true
    }));
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::Comment {
        task_id: "A".into(),
        content: comment_text(25),
    })));
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::CloseTask {
        task_id: "A".into()
    })));
}

// ---- 표: Confirming + Confirm, next 있음 → Running(next) (기준 6) ----

#[test]
fn transition_confirm_with_next_starts_next() {
    let (s, fx) = transition(
        &confirming_with_next(600),
        TimerEvent::Confirm {
            minutes: 10,
            complete: false,
        },
        t(700),
    );
    assert!(is_running_with(&s, "B"), "{s:?}");
    assert!(fx.contains(&Effect::SessionStarted {
        task: task("B"),
        started_at: t(700),
    }));
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::Comment {
        task_id: "A".into(),
        content: comment_text(10),
    })));
}

// ---- 표: Confirming + Discard → Idle / Running(next), 대기열 없음 (기준 6) ----

#[test]
fn discard_writes_no_comment() {
    let (s, fx) = transition(&confirming(1500), TimerEvent::Discard, t(1600));
    assert_eq!(s, State::Idle);
    assert!(fx.contains(&Effect::Discarded));
    assert!(!has(&fx, |e| matches!(e, Effect::EnqueueOutbox(_))));
}

#[test]
fn transition_discard_with_next_starts_next() {
    let (s, fx) = transition(&confirming_with_next(600), TimerEvent::Discard, t(700));
    assert!(is_running_with(&s, "B"), "{s:?}");
    assert!(fx.contains(&Effect::Discarded));
    assert!(fx.contains(&Effect::SessionStarted {
        task: task("B"),
        started_at: t(700),
    }));
    assert!(!has(&fx, |e| matches!(e, Effect::EnqueueOutbox(_))));
}

// ---- 표: Confirming + Start/Pause/Resume/Stop → 무시, 팝업 앞으로 (기준 6) ----

#[test]
fn transition_confirming_ignores_hotkeys() {
    let c = confirming(1500);
    for e in [
        TimerEvent::Start(task("B")),
        TimerEvent::Pause,
        TimerEvent::Resume,
        TimerEvent::Stop,
    ] {
        let (s, fx) = transition(&c, e.clone(), t(1600));
        assert_eq!(s, c, "{e:?}");
        assert_eq!(fx, vec![Effect::FocusConfirmDialog], "{e:?}");
    }
}

// ---- 흐름: 진행 중 시작 → 종료 질문 [예] → 확인 → 새 세션 (SDD 11장 start_while_running_flow) ----

#[test]
fn start_while_running_flow() {
    let s0 = running();
    // 선택 팝업에서 B를 고름 → 질문만, 상태 그대로
    let (s1, fx1) = transition(&s0, TimerEvent::Start(task("B")), t(600));
    assert_eq!(s1, s0);
    assert_eq!(fx1, vec![Effect::AskStopAndStart(task("B"))]);
    // [예] → Confirming(next = B)
    let (s2, _) = transition(&s1, TimerEvent::StopAndStart(task("B")), t(610));
    assert!(matches!(&s2, State::Confirming(p) if p.next == Some(task("B"))));
    // [기록] → B로 Running
    let (s3, _) = transition(
        &s2,
        TimerEvent::Confirm {
            minutes: 10,
            complete: false,
        },
        t(620),
    );
    assert!(is_running_with(&s3, "B"));
}
