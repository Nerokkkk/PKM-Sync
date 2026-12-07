//! 작업 카드 14 Master 요청 A: 종료 확인 팝업 [취소].
//! 취소하면 같은 세션으로 돌아가 시간이 계속 카운트된다 (팝업이 떠 있던 시간 포함).
//! 일시정지 중에 종료했다가 취소하면 일시정지로 돌아간다. 보관한 다음 할 일은 버린다.

mod common;

use std::sync::Arc;

use common::db::*;
use common::*;
use focus_timer::duration_calc::Pause;
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::{transition, State, TimerEvent};
use pkm_core::clock::FakeClock;
use pkm_core::store::Store;

// ---- 상태 기계 ----

#[test]
fn cancel_returns_to_running_same_session() {
    // 0초 시작, 100~160초 일시정지, 1500초 종료 → 1600초 취소
    let before_stop = run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Pause, 100),
        (TimerEvent::Resume, 160),
    ]);
    let (confirming, _) = transition(&before_stop, TimerEvent::Stop, t(1500));
    assert!(matches!(confirming, State::Confirming(_)));
    let (s, _) = transition(&confirming, TimerEvent::Cancel, t(1600));
    match (&s, &before_stop) {
        (State::Running(now), State::Running(was)) => {
            assert_eq!(now.task.id, "A");
            assert_eq!(now.started_at, t(0), "시작 시각이 바뀜");
            assert_eq!(now.pauses, was.pauses, "일시정지 구간이 바뀜");
            assert_eq!(now.last_resume, was.last_resume);
        }
        other => panic!("Running이 아님: {other:?}"),
    }
}

#[test]
fn cancel_after_stop_while_paused_returns_to_paused() {
    // 0초 시작, 900초 일시정지, 1500초 종료(마감 = 900초) → 1600초 취소 → 일시정지 그대로
    let paused = paused_at(900);
    let (confirming, _) = transition(&paused, TimerEvent::Stop, t(1500));
    let (s, _) = transition(&confirming, TimerEvent::Cancel, t(1600));
    match &s {
        State::Paused(sess) => {
            assert_eq!(sess.started_at, t(0));
            assert_eq!(
                sess.pauses,
                vec![Pause {
                    start: t(900),
                    end: None
                }],
                "열린 일시정지 구간으로 돌아가야 함"
            );
        }
        other => panic!("Paused가 아님: {other:?}"),
    }
}

#[test]
fn cancel_from_stop_and_start_drops_next_task() {
    let (s, fx) = transition(&confirming_with_next(600), TimerEvent::Cancel, t(700));
    assert!(is_running_with(&s, "A"), "원래 세션으로 돌아가야 함: {s:?}");
    assert!(
        !has(&fx, |e| matches!(
            e,
            focus_timer::state_machine::Effect::SessionStarted { .. }
        )),
        "보관한 다음 할 일이 시작됨: {fx:?}"
    );
}

#[test]
fn stop_after_cancel_counts_popup_time() {
    // 0초 시작, 1500초 종료(25분), 1600초 취소, 2000초 다시 종료 → 2000초 = 33분
    let s = run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Stop, 1500),
        (TimerEvent::Cancel, 1600),
    ]);
    let (_, fx) = transition(&s, TimerEvent::Stop, t(2000));
    let req = find(&fx, |e| match e {
        focus_timer::state_machine::Effect::OpenConfirmDialog(r) => Some(r.clone()),
        _ => None,
    })
    .expect("확인 팝업");
    assert_eq!(req.active_seconds, 2000, "팝업이 떠 있던 시간이 빠짐");
    assert_eq!(req.minutes, 33);
}

#[test]
fn cancel_outside_confirming_changes_nothing() {
    for s0 in [State::Idle, running(), paused_at(300)] {
        let (s, _) = transition(&s0, TimerEvent::Cancel, t(400));
        assert_eq!(s, s0);
    }
}

// ---- 서비스 + DB ----

fn open_at(d: &Db, at: i64) -> (TimerService, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t(at)));
    let (svc, _) = TimerService::open(Store::open(&d.path).unwrap(), clock.clone()).unwrap();
    (svc, clock)
}

#[test]
fn cancel_restores_running_session_in_db() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    assert_eq!(only_session(svc.store()).status, "confirming");
    clock.set(t(1600));
    let ui = svc.handle(TimerEvent::Cancel);
    assert!(
        ui.contains(&UiRequest::UpdateStatus(TimerStatus::Running {
            task_title: "할 일 A".into()
        })),
        "{ui:?}"
    );
    let row = only_session(svc.store());
    assert_eq!(row.status, "running");
    assert_eq!(row.ended_at, None, "ended_at이 남음");
    assert_eq!(time(&row.started_at), t(0));
    assert_eq!(
        active(svc.store()).map(|a| a.0),
        Some(row.id),
        "active_session이 복원되지 않음"
    );

    clock.set(t(2000));
    let ui = svc.handle(TimerEvent::Stop);
    let req = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::OpenConfirmDialog(r) => Some(r.clone()),
            _ => None,
        })
        .expect("확인 팝업");
    assert_eq!(req.minutes, 33);
    assert_eq!(only_session(svc.store()).computed_seconds, 2000);
}

#[test]
fn cancel_after_paused_stop_restores_paused_session_in_db() {
    let d = db();
    let (mut svc, clock) = open_at(&d, 0);
    svc.handle(TimerEvent::Start(stored_task("A")));
    clock.set(t(900));
    svc.handle(TimerEvent::Pause);
    clock.set(t(1500));
    svc.handle(TimerEvent::Stop);
    clock.set(t(1600));
    svc.handle(TimerEvent::Cancel);
    assert!(matches!(svc.state(), State::Paused(_)));
    let row = only_session(svc.store());
    assert_eq!(row.status, "paused");
    assert_eq!(row.ended_at, None);
    let p = pauses(svc.store());
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].started_at, t(900));
    assert_eq!(p[0].ended_at, None, "일시정지 구간이 다시 열리지 않음");
    assert!(active(svc.store()).is_some());
}

#[test]
fn cancel_survives_restart_as_active_session() {
    // 취소 뒤 프로그램이 죽어도, 다음 실행은 진행 중 세션으로 복구(하트비트 마감)한다.
    let d = db();
    {
        let (mut svc, clock) = open_at(&d, 0);
        svc.handle(TimerEvent::Start(stored_task("A")));
        clock.set(t(1500));
        svc.handle(TimerEvent::Stop);
        clock.set(t(1600));
        svc.handle(TimerEvent::Cancel);
        clock.set(t(1800));
        svc.heartbeat().unwrap();
    }
    let clock = Arc::new(FakeClock::new(t(9000)));
    let (_, ui) = TimerService::open(Store::open(&d.path).unwrap(), clock).unwrap();
    let review = ui
        .iter()
        .find_map(|r| match r {
            UiRequest::ReviewRecovered(v) => Some(v.clone()),
            _ => None,
        })
        .expect("복구 확인 요청");
    assert_eq!(review[0].ended_at, t(1800));
    assert_eq!(review[0].active_seconds, 1800);
}
