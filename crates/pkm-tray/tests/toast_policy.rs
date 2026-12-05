//! 토스트 재시도 판단 테스트. (작업 카드 11, PR #13 리뷰 수정)

use std::sync::atomic::{AtomicBool, Ordering};

use pkm_tray::toast_policy::{
    next_step, retries_allowed, take_first_run, FailureKind, Step, FIRST_RUN_RETRIES, RETRY_WAIT,
};

#[test]
fn first_run_flag_is_taken_only_once() {
    let flag = AtomicBool::new(true);
    assert!(take_first_run(&flag), "첫 호출은 첫 실행이어야 함");
    assert!(
        !flag.load(Ordering::SeqCst),
        "첫 시도 때 표시가 내려가야 함"
    );
    assert!(!take_first_run(&flag), "두 번째 호출은 첫 실행이 아님");
    assert!(!take_first_run(&flag));
}

#[test]
fn flag_not_set_means_no_first_run() {
    let flag = AtomicBool::new(false);
    assert!(!take_first_run(&flag));
}

#[test]
fn retries_only_allowed_on_first_run() {
    assert_eq!(retries_allowed(true), FIRST_RUN_RETRIES);
    assert_eq!(retries_allowed(false), 0);
}

#[test]
fn show_failure_on_first_run_retries_up_to_limit_then_falls_back() {
    let allowed = retries_allowed(true);
    for done in 0..allowed {
        assert_eq!(
            next_step(FailureKind::Show, done, allowed),
            Step::Retry,
            "{done}번 다시 시도한 뒤에는 한 번 더 시도해야 함"
        );
    }
    assert_eq!(
        next_step(FailureKind::Show, allowed, allowed),
        Step::Fallback
    );
}

#[test]
fn disabled_notifications_fall_back_immediately_even_on_first_run() {
    let allowed = retries_allowed(true);
    assert_eq!(next_step(FailureKind::Disabled, 0, allowed), Step::Fallback);
}

#[test]
fn later_notifications_fall_back_immediately_on_failure() {
    let allowed = retries_allowed(false);
    assert_eq!(next_step(FailureKind::Show, 0, allowed), Step::Fallback);
    assert_eq!(next_step(FailureKind::Disabled, 0, allowed), Step::Fallback);
}

// 메인 루프를 막는 시간의 상한이 아니라 백그라운드 스레드가 쓰는 시간이다. 그래도 너무 길어지지 않게 묶어 둔다.
#[test]
fn total_retry_wait_stays_short() {
    let total = RETRY_WAIT * FIRST_RUN_RETRIES;
    assert!(total.as_secs() <= 5, "{total:?}");
}
