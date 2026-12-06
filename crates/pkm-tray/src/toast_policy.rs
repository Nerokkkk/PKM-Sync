//! 토스트 재시도 판단. 윈도우에 기대지 않는 순수 로직이라 테스트할 수 있다. (작업 카드 11 리뷰 수정)
//! 바로가기를 이번 실행에서 처음 만들었을 때만, 표시 호출이 실패한 경우에 한해 잠깐 기다렸다가 다시 시도한다.
//! 알림이 꺼져 있는 것처럼 다시 해도 소용없는 실패는 바로 대체 창으로 넘어간다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// 바로가기를 처음 만든 실행에서 표시를 다시 시도하는 최대 횟수.
pub const FIRST_RUN_RETRIES: u32 = 2;
/// 다시 시도하기 전에 기다리는 시간.
pub const RETRY_WAIT: Duration = Duration::from_secs(1);

/// 토스트를 못 띄운 이유의 갈래.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// 알림이 꺼져 있음(사용자, 앱, 그룹 정책 설정). 기다려도 소용없다.
    Disabled,
    /// 표시 호출 자체가 실패함. 윈도우가 막 만든 바로가기를 아직 모를 때 날 수 있다.
    Show,
}

/// 실패한 뒤 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 잠깐 기다렸다가 다시 시도한다.
    Retry,
    /// 대체 창을 쓴다.
    Fallback,
}

/// "이번 실행에서 바로가기를 처음 만들었다"는 표시를 한 번만 꺼내 쓴다. 첫 호출만 `true`다.
/// 첫 토스트 시도에서 내려 두면 이후 [지속 알림 시험]은 재시도 없이 바로 판단한다.
pub fn take_first_run(flag: &AtomicBool) -> bool {
    flag.swap(false, Ordering::SeqCst)
}

/// 이번 알림에서 허용하는 재시도 횟수.
pub fn retries_allowed(first_run: bool) -> u32 {
    if first_run {
        FIRST_RUN_RETRIES
    } else {
        0
    }
}

/// `retries_done`번 다시 시도한 뒤 `failure`로 실패했을 때 다음 할 일.
pub fn next_step(failure: FailureKind, retries_done: u32, retries_allowed: u32) -> Step {
    match failure {
        FailureKind::Show if retries_done < retries_allowed => Step::Retry,
        _ => Step::Fallback,
    }
}
