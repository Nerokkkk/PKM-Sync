//! 작업 카드 7 테스트 2: DB에서 상태 다시 읽기 (기준 7). 임시 DB 파일을 쓴다.
//! 여러 전이를 반영한 뒤 load_state 결과가 메모리 상태와 같은지 본다.
//! 비교는 DB에 저장되는 값만 한다 (common::db::assert_same_state 설명 참고).

mod common;

use common::db::*;
use focus_timer::persist::load_state;
use focus_timer::state_machine::{PauseReason, State, TimerEvent};
use pkm_core::store::Store;

fn check(d: &mut Db, memory: &State) {
    let loaded = load_state(&d.store).unwrap();
    assert_same_state(&loaded, memory);
    // 다시 연 Store(다음 실행)에서도 같다.
    let reopened = Store::open(&d.path).unwrap();
    assert_same_state(&load_state(&reopened).unwrap(), memory);
}

#[test]
fn load_empty_db_is_idle() {
    let mut d = db();
    check(&mut d, &State::Idle);
}

#[test]
fn load_running() {
    let mut d = db();
    let s = steps(&mut d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    assert!(matches!(s, State::Running(_)));
    check(&mut d, &s);
}

#[test]
fn load_running_after_pauses_keeps_pauses_and_last_resume() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
            (
                TimerEvent::AutoPause {
                    reason: PauseReason::Lock,
                    at: common::t(300),
                },
                305,
            ),
            (TimerEvent::Resume, 400),
        ],
    );
    check(&mut d, &s);
}

#[test]
fn load_paused() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
            (TimerEvent::Pause, 900),
        ],
    );
    assert!(matches!(s, State::Paused(_)));
    check(&mut d, &s);
}

#[test]
fn load_confirming() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 100),
            (TimerEvent::Resume, 160),
            (TimerEvent::Stop, 1500),
        ],
    );
    assert!(matches!(s, State::Confirming(_)));
    check(&mut d, &s);
}

#[test]
fn load_closed_after_shutdown() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Pause, 300),
            (
                TimerEvent::Shutdown {
                    at: common::t(5000),
                },
                5000,
            ),
        ],
    );
    assert!(matches!(s, State::Closed { .. }));
    check(&mut d, &s);
}

#[test]
fn load_idle_after_confirm_discard_and_short_stop() {
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::Stop, 1500),
            (
                TimerEvent::Confirm {
                    minutes: 25,
                    complete: false,
                },
                1600,
            ),
            (TimerEvent::Start(stored_task("B")), 2000),
            (TimerEvent::Stop, 3000),
            (TimerEvent::Discard, 3010),
            (TimerEvent::Start(stored_task("C")), 4000),
            (TimerEvent::Stop, 4030),
            // 작업 카드 20: 30초 세션도 확인 팝업을 거친다. 저장 안 하고 종료로 답한다.
            (TimerEvent::Discard, 4035),
        ],
    );
    assert_eq!(s, State::Idle);
    check(&mut d, &s);
}

#[test]
fn load_running_next_session_after_confirm_with_next() {
    // 지난 세션이 확정된 뒤 새 세션이 진행 중이면, 지난 세션이 아니라 새 세션을 읽는다.
    let mut d = db();
    let s = steps(
        &mut d,
        vec![
            (TimerEvent::Start(stored_task("A")), 0),
            (TimerEvent::StopAndStart(stored_task("B")), 600),
            (
                TimerEvent::Confirm {
                    minutes: 10,
                    complete: false,
                },
                700,
            ),
            (TimerEvent::Pause, 900),
        ],
    );
    assert!(matches!(&s, State::Paused(sess) if sess.task.id == "B"));
    check(&mut d, &s);
}
