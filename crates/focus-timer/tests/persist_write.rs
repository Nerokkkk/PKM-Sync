//! 작업 카드 7 테스트 1: 효과를 DB에 반영 (기준 1~6). 임시 DB 파일을 쓴다.
//! 상태는 transition으로 만들고, 그 효과를 apply로 반영한 뒤 행을 읽어 본다.

mod common;

use common::db::*;
use common::t;
use focus_timer::persist::{apply, heartbeat};
use focus_timer::state_machine::{transition, PauseReason, State, TimerEvent};

fn start_a(d: &mut Db) -> State {
    steps(d, vec![(TimerEvent::Start(stored_task("A")), 0)])
}

// ---- 기준 1: SessionStarted → 진행 중 행 + active_session ----

#[test]
fn session_started_inserts_running_row_and_active_session() {
    let mut d = db();
    start_a(&mut d);
    let s = only_session(&d.store);
    assert_eq!(s.task_id, "A");
    assert_eq!(s.task_title, "할 일 A");
    assert_eq!(s.project_name, "proj-A");
    assert_eq!(s.planned_minutes, Some(25));
    assert_eq!(s.due_date.as_deref(), Some("2031-03-09"));
    assert_eq!(s.is_recurring, 1);
    assert_eq!(time(&s.started_at), t(0));
    assert!(
        s.started_at.ends_with('Z'),
        "Z 형식이 아님: {}",
        s.started_at
    );
    assert_eq!(s.status, "running");
    assert_eq!(s.ended_at, None);
    assert_eq!(active(&d.store), Some((s.id, t(0))));
}

#[test]
fn session_started_without_due_or_plan_stores_nulls() {
    let mut d = db();
    steps(&mut d, vec![(TimerEvent::Start(common::task("N")), 0)]);
    let s = only_session(&d.store);
    assert_eq!(s.planned_minutes, None);
    assert_eq!(s.due_date, None);
    assert_eq!(s.is_recurring, 0);
}

// ---- 기준 2: PauseStarted/PauseEnded → pauses 행, 상태 paused/running ----

#[test]
fn pause_and_resume_write_pause_rows_and_status() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::Pause, 100);
    let sid = only_session(&d.store).id;
    assert_eq!(only_session(&d.store).status, "paused");
    assert_eq!(
        pauses(&d.store),
        vec![PauseRow {
            session_id: sid,
            started_at: t(100),
            ended_at: None,
            reason: "manual".into()
        }]
    );
    step(&mut d, &s, TimerEvent::Resume, 160);
    assert_eq!(only_session(&d.store).status, "running");
    assert_eq!(pauses(&d.store)[0].ended_at, Some(t(160)));
}

#[test]
fn autopause_reasons_are_stored() {
    let cases = [
        (PauseReason::Lock, "lock"),
        (PauseReason::ScreenSaver, "screensaver"),
        (PauseReason::Sleep, "sleep"),
        (PauseReason::Idle, "idle"),
    ];
    for (reason, text) in cases {
        let mut d = db();
        let s = start_a(&mut d);
        step(&mut d, &s, TimerEvent::AutoPause { reason, at: t(90) }, 100);
        let p = pauses(&d.store);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].reason, text);
        assert_eq!(p[0].started_at, t(90));
    }
}

// ---- 기준 3: 마감 효과 ----

#[test]
fn stop_writes_confirming_and_leaves_active_session() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
        ],
    );
    step(&mut d, &s, TimerEvent::Stop, 1500);
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirming");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1500)));
    assert_eq!(row.computed_seconds, 1440);
    assert_eq!(active(&d.store), None);
}

#[test]
fn stop_while_paused_closes_open_pause_row() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 900),
        ],
    );
    step(&mut d, &s, TimerEvent::Stop, 1500);
    let row = only_session(&d.store);
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(900)));
    assert_eq!(row.computed_seconds, 900);
    assert!(pauses(&d.store).iter().all(|p| p.ended_at.is_some()));
}

#[test]
fn short_stop_writes_confirming() {
    // 작업 카드 20: 60초 미만도 자동 버림 없이 확인 대기로 기록한다.
    let mut d = db();
    let s = start_a(&mut d);
    step(&mut d, &s, TimerEvent::Stop, 40);
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirming");
    assert_eq!(row.computed_seconds, 40);
    assert_eq!(active(&d.store), None);
    assert!(outbox(&d.store).is_empty());
}

#[test]
fn shutdown_while_paused_writes_auto_closed_and_closes_pause() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 300),
        ],
    );
    step(&mut d, &s, TimerEvent::Shutdown { at: t(5000) }, 5000);
    let row = only_session(&d.store);
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(300)));
    assert_eq!(pauses(&d.store)[0].ended_at, Some(t(300)));
    assert_eq!(active(&d.store), None);
}

#[test]
fn shutdown_while_running_writes_event_time() {
    let mut d = db();
    let s = start_a(&mut d);
    step(&mut d, &s, TimerEvent::Shutdown { at: t(1000) }, 1001);
    let row = only_session(&d.store);
    assert_eq!(row.status, "auto_closed");
    assert_eq!(row.ended_at.as_deref().map(time), Some(t(1000)));
}

#[test]
fn short_stop_and_start_waits_for_answer_then_starts_new_session() {
    // 작업 카드 20: 60초 미만이어도 먼저 묻는다. 버리기로 답하면 그때 새 세션을 시작한다.
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::StopAndStart(stored_task("B")), 40);
    let all = sessions(&d.store);
    assert_eq!(all.len(), 1, "답하기 전에 새 세션이 생김: {all:?}");
    assert_eq!(all[0].status, "confirming");
    step(&mut d, &s, TimerEvent::Discard, 45);
    let all = sessions(&d.store);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(
        (all[0].task_id.as_str(), all[0].status.as_str()),
        ("A", "discarded")
    );
    assert_eq!(
        (all[1].task_id.as_str(), all[1].status.as_str()),
        ("B", "running")
    );
    assert_eq!(active(&d.store), Some((all[1].id, t(45))));
}

#[test]
fn confirm_writes_minutes_and_outbox_rows() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::Stop, 1500);
    step(
        &mut d,
        &s,
        TimerEvent::Confirm {
            minutes: 25,
            complete: true,
        },
        1600,
    );
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirmed");
    assert_eq!(row.confirmed_minutes, 25);
    assert_eq!(row.completed_task, 1);
    let ob = outbox(&d.store);
    let kinds: Vec<&str> = ob.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, vec!["comment", "close_task"]);
    assert!(ob.iter().all(|r| r.session_id == row.id && r.attempts == 0));
    assert!(ob.iter().all(|r| r.created_at == t(1600)));
    assert!(
        ob[0].payload.contains("실제 작업시간: 25분"),
        "{}",
        ob[0].payload
    );
}

#[test]
fn confirm_without_complete_writes_comment_only() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::Stop, 1500);
    step(
        &mut d,
        &s,
        TimerEvent::Confirm {
            minutes: 30,
            complete: false,
        },
        1600,
    );
    assert_eq!(only_session(&d.store).completed_task, 0);
    let kinds: Vec<String> = outbox(&d.store).into_iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec!["comment".to_string()]);
}

#[test]
fn discard_writes_status_only() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::Stop, 1500);
    step(&mut d, &s, TimerEvent::Discard, 1600);
    assert_eq!(only_session(&d.store).status, "discarded");
    assert!(outbox(&d.store).is_empty());
}

#[test]
fn confirm_with_next_confirms_old_and_starts_next() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::StopAndStart(stored_task("B")), 600);
    step(
        &mut d,
        &s,
        TimerEvent::Confirm {
            minutes: 10,
            complete: false,
        },
        700,
    );
    let all = sessions(&d.store);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].status, "confirmed");
    assert_eq!(all[1].status, "running");
    assert_eq!(time(&all[1].started_at), t(700));
    assert_eq!(active(&d.store), Some((all[1].id, t(700))));
    assert!(outbox(&d.store).iter().all(|r| r.session_id == all[0].id));
}

// ---- 기준 5: 한 트랜잭션, 실패하면 반영 전 그대로 + 오류 ----

#[test]
fn failed_confirm_leaves_db_unchanged() {
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::Stop, 1500);
    // 전송 대기열 INSERT만 실패하게 만든다.
    d.store
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_outbox BEFORE INSERT ON outbox
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let (_, fx) = transition(
        &s,
        TimerEvent::Confirm {
            minutes: 25,
            complete: true,
        },
        t(1600),
    );
    assert!(apply(&mut d.store, &fx, t(1600)).is_err());
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirming", "확정이 남음");
    assert_eq!(row.confirmed_minutes, 0);
    assert!(outbox(&d.store).is_empty());
}

#[test]
fn failed_start_leaves_no_session() {
    let mut d = db();
    d.store
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_active BEFORE INSERT ON active_session
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let (_, fx) = transition(&State::Idle, TimerEvent::Start(stored_task("A")), t(0));
    assert!(apply(&mut d.store, &fx, t(0)).is_err());
    assert!(sessions(&d.store).is_empty(), "세션 행이 남음");
    assert_eq!(active(&d.store), None);
}

#[test]
fn failed_short_stop_and_start_rolls_back_discard_too() {
    // 작업 카드 20: 짧은 세션도 확인 팝업을 거치므로, 버리기 답과 새 세션 시작이 한 트랜잭션이어야 한다.
    let mut d = db();
    let s = start_a(&mut d);
    let s = step(&mut d, &s, TimerEvent::StopAndStart(stored_task("B")), 40);
    // 새 세션 INSERT만 실패하게 만든다 (B).
    d.store
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_b BEFORE INSERT ON sessions WHEN NEW.task_id = 'B'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    let (_, fx) = transition(&s, TimerEvent::Discard, t(45));
    assert!(apply(&mut d.store, &fx, t(45)).is_err());
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirming", "A의 버림이 남음");
    assert_eq!(active(&d.store), None);
}

// ---- 기준 6: heartbeat ----

#[test]
fn heartbeat_updates_running_session() {
    let mut d = db();
    start_a(&mut d);
    heartbeat(&mut d.store, t(30)).unwrap();
    let id = only_session(&d.store).id;
    assert_eq!(active(&d.store), Some((id, t(30))));
    heartbeat(&mut d.store, t(60)).unwrap();
    assert_eq!(active(&d.store), Some((id, t(60))));
}

#[test]
fn heartbeat_without_active_session_changes_nothing() {
    let mut d = db();
    heartbeat(&mut d.store, t(30)).unwrap();
    assert_eq!(active(&d.store), None);
    assert!(sessions(&d.store).is_empty());
    // 마감 뒤(확인 대기)에도 바꾸지 않는다.
    let s = start_a(&mut d);
    step(&mut d, &s, TimerEvent::Stop, 1500);
    heartbeat(&mut d.store, t(1530)).unwrap();
    assert_eq!(active(&d.store), None);
    assert_eq!(only_session(&d.store).status, "confirming");
}
