//! 작업 카드 20: 1분 미만 종료 확인 팝업 (Master 요청 2026-12-07, 이전 "60초 미만 자동 버림" 규칙 변경).
//! 60초 미만으로 끝나면 자동 버림 대신 확인 팝업을 띄우고, 수정한 분으로 확정하거나 저장 없이 끝내거나 취소한다.

mod common;

use std::sync::Arc;

use common::db::*;
use common::*;
use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::{transition, Effect, OutboxItem, State, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::store::Store;

/// 0초에 A를 시작해 40초에 종료한 확인 대기 상태.
fn short_confirming() -> State {
    let s = run(vec![(TimerEvent::Start(task("A")), 0)]);
    let (s, fx) = transition(&s, TimerEvent::Stop, t(40));
    assert!(matches!(s, State::Confirming(_)), "{fx:?}");
    s
}

// ---- 기준 1: 60초 미만 종료 → 확인 팝업 ----

#[test]
fn short_stop_opens_confirm_with_actual_seconds() {
    let s = run(vec![(TimerEvent::Start(task("A")), 0)]);
    let (s, fx) = transition(&s, TimerEvent::Stop, t(40));
    assert!(matches!(&s, State::Confirming(p) if p.active_seconds == 40));
    let req = find(&fx, |e| match e {
        Effect::OpenConfirmDialog(r) => Some(r.clone()),
        _ => None,
    })
    .expect("확인 팝업");
    assert_eq!(req.task.id, "A");
    assert_eq!(req.active_seconds, 40);
    assert!(!has(&fx, |e| matches!(e, Effect::AutoDiscarded { .. })));
}

#[test]
fn short_stop_counts_pauses_like_before() {
    // 0초 시작, 30초 일시정지, 500초 종료 → 일시정지를 뺀 30초 → 1분 미만 팝업
    let (s, fx) = transition(&paused_at(30), TimerEvent::Stop, t(500));
    assert!(
        matches!(&s, State::Confirming(p) if p.active_seconds == 30),
        "{fx:?}"
    );
}

// ---- 기준 2: [수정] 확정, [저장 안 하고 종료], [취소] ----

#[test]
fn edited_minutes_confirm_short_session_with_comment() {
    let (s, fx) = transition(
        &short_confirming(),
        TimerEvent::Confirm {
            minutes: 5,
            complete: true,
        },
        t(60),
    );
    assert_eq!(s, State::Idle);
    assert!(fx.contains(&Effect::Confirmed {
        minutes: 5,
        complete: true
    }));
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::Comment {
        task_id: "A".into(),
        content: "실제 작업시간: 5분".into(),
    })));
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::CloseTask {
        task_id: "A".into()
    })));
}

#[test]
fn discard_without_saving_writes_no_comment() {
    let (s, fx) = transition(&short_confirming(), TimerEvent::Discard, t(60));
    assert_eq!(s, State::Idle);
    assert!(fx.contains(&Effect::Discarded));
    assert!(!has(&fx, |e| matches!(e, Effect::EnqueueOutbox(_))));
}

#[test]
fn cancel_returns_to_same_session_and_keeps_counting() {
    let s = short_confirming();
    let (s, _) = transition(&s, TimerEvent::Cancel, t(50));
    assert!(matches!(&s, State::Running(sess) if sess.task.id == "A" && sess.started_at == t(0)));
    // 다시 종료하면 처음부터 이어서 센다 (팝업 시간 포함): 0~100초 → 100초, 일반 확인 팝업
    let (s, fx) = transition(&s, TimerEvent::Stop, t(100));
    assert!(matches!(&s, State::Confirming(p) if p.active_seconds == 100));
    let req = find(&fx, |e| match e {
        Effect::OpenConfirmDialog(r) => Some(r.clone()),
        _ => None,
    })
    .unwrap();
    assert_eq!(req.minutes, 2);
}

// ---- 기준 3: StopAndStart 중 60초 미만 ----

#[test]
fn short_stop_and_start_then_discard_starts_next() {
    let s = run(vec![(TimerEvent::Start(task("A")), 0)]);
    let (s, fx) = transition(&s, TimerEvent::StopAndStart(task("B")), t(40));
    assert!(
        matches!(&s, State::Confirming(p) if p.next == Some(task("B"))),
        "{fx:?}"
    );
    let (s, fx) = transition(&s, TimerEvent::Discard, t(45));
    assert!(is_running_with(&s, "B"), "{s:?}");
    assert!(fx.contains(&Effect::Discarded));
    assert!(fx.contains(&Effect::SessionStarted {
        task: task("B"),
        started_at: t(45),
    }));
}

#[test]
fn short_stop_and_start_then_confirm_starts_next() {
    let s = run(vec![(TimerEvent::Start(task("A")), 0)]);
    let (s, _) = transition(&s, TimerEvent::StopAndStart(task("B")), t(40));
    let (s, fx) = transition(
        &s,
        TimerEvent::Confirm {
            minutes: 1,
            complete: false,
        },
        t(45),
    );
    assert!(is_running_with(&s, "B"), "{s:?}");
    assert!(fx.contains(&Effect::EnqueueOutbox(OutboxItem::Comment {
        task_id: "A".into(),
        content: "실제 작업시간: 1분".into(),
    })));
}

// ---- 기준 4: 60초 이상은 그대로 ----

#[test]
fn sixty_seconds_or_more_is_unchanged() {
    let s = run(vec![(TimerEvent::Start(task("A")), 0)]);
    let (s, fx) = transition(&s, TimerEvent::Stop, t(60));
    assert!(matches!(&s, State::Confirming(p) if p.minutes == 1 && p.active_seconds == 60));
    assert!(has(&fx, |e| matches!(e, Effect::OpenConfirmDialog(_))));
}

// ---- 서비스 + DB ----

fn open_at(d: &Db, at: i64) -> (TimerService, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t(at)));
    let (svc, _) = TimerService::open(Store::open(&d.path).unwrap(), clock.clone()).unwrap();
    (svc, clock)
}

#[test]
fn service_short_stop_then_edited_confirm_records_minutes_and_comment() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(40));
    let ui = svc.handle(TimerEvent::Stop);
    assert!(ui
        .iter()
        .any(|r| matches!(r, UiRequest::OpenConfirmDialog(req) if req.active_seconds == 40)));
    let row = only_session(svc.store());
    assert_eq!(row.status, "confirming");
    assert_eq!(row.computed_seconds, 40);

    clock.set(t(60));
    svc.handle(TimerEvent::Confirm {
        minutes: 3,
        complete: false,
    });
    let row = only_session(svc.store());
    assert_eq!(row.status, "confirmed");
    assert_eq!(row.confirmed_minutes, 3);
    assert_eq!(row.computed_seconds, 40, "원래 계산값은 남아야 함");
    let ob = outbox(svc.store());
    assert_eq!(ob.len(), 1);
    assert!(
        ob[0].payload.contains("실제 작업시간: 3분"),
        "{}",
        ob[0].payload
    );
}

#[test]
fn service_short_stop_then_discard_saves_nothing() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(40));
    svc.handle(TimerEvent::Stop);
    clock.set(t(45));
    svc.handle(TimerEvent::Discard);
    assert_eq!(svc.state(), &State::Idle);
    assert_eq!(only_session(svc.store()).status, "discarded");
    assert!(outbox(svc.store()).is_empty());
}
