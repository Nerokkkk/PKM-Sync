//! 작업 카드 5 테스트: 실제 작업시간 계산 규칙 (기준 1~7).
//! 순수 함수만 부른다. 시각은 모두 인자로 준다.

use chrono::{DateTime, Duration, TimeZone, Utc};
use focus_timer::duration_calc::{
    active_seconds, close_at, close_session, idle_pause_start, is_auto_discard, to_minutes,
    CloseReason, Outcome, Pause,
};

/// 기준 시각. 실제 현재 시각과 멀리 떨어뜨려 시계를 읽으면 드러나게 한다.
fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + Duration::seconds(sec)
}

fn closed(start: i64, end: i64) -> Pause {
    Pause {
        start: t(start),
        end: Some(t(end)),
    }
}

fn open(start: i64) -> Pause {
    Pause {
        start: t(start),
        end: None,
    }
}

// ---- 기준 1: 일시정지 구간을 모두 뺀다 ----

#[test]
fn duration_without_pauses() {
    assert_eq!(active_seconds(t(0), t(1500), &[]), 1500);
}

#[test]
fn duration_excludes_pauses() {
    // 30분 세션, 일시정지 5분 + 2분 + 30초
    let pauses = [closed(300, 600), closed(900, 1020), closed(1500, 1530)];
    assert_eq!(
        active_seconds(t(0), t(1800), &pauses),
        1800 - 300 - 120 - 30
    );
}

// ---- 기준 2: 열린 구간은 마감 시각으로 닫고, 음수가 되지 않는다 ----

#[test]
fn open_pause_is_closed_at_end() {
    // 10분에 일시정지 시작, 25분에 마감 → 일시정지 15분
    let pauses = [closed(60, 120), open(600)];
    assert_eq!(active_seconds(t(0), t(1500), &pauses), 1500 - 60 - 900);
}

#[test]
fn open_pause_starting_at_end_counts_zero() {
    assert_eq!(active_seconds(t(0), t(600), &[open(600)]), 600);
}

#[test]
fn pause_beyond_end_never_makes_negative() {
    // 일시정지가 마감 시각을 넘어도 [start, end] 안쪽만 뺀다.
    assert_eq!(active_seconds(t(0), t(100), &[closed(50, 400)]), 50);
    // 전부 일시정지면 0
    assert_eq!(active_seconds(t(0), t(100), &[closed(0, 100)]), 0);
    // 열린 구간이 마감 뒤에 시작해도 음수가 아니다
    assert!(active_seconds(t(0), t(100), &[open(150)]) >= 0);
}

#[test]
fn overlapping_pauses_never_make_negative() {
    // 잘못 겹친 구간이 들어와도 결과는 0 이상이다 (값 자체는 기준이 정하지 않음).
    let pauses = [closed(0, 100), closed(0, 100), open(50)];
    assert!(active_seconds(t(0), t(100), &pauses) >= 0);
}

#[test]
fn close_session_closes_open_pause_at_close_time() {
    let r = close_session(
        t(0),
        &[closed(60, 120), open(600)],
        CloseReason::Stop { at: t(1500) },
    );
    // 일시정지 중 Stop → 마감 = 일시정지 시작(600). 열린 구간은 600으로 닫혀 길이 0.
    assert_eq!(r.end, t(600));
    assert_eq!(r.pauses, vec![closed(60, 120), closed(600, 600)]);
    assert!(r.pauses.iter().all(|p| p.end.is_some()));
    assert_eq!(r.active_seconds, 600 - 60);
}

// ---- 기준 3: 분 환산 반올림, 최소 1분 ----

#[test]
fn rounding_rules() {
    let cases = [
        (60, 1),
        (89, 1),
        (90, 2), // 정확히 30초 남음 → 올림
        (119, 2),
        (120, 2),
        (149, 2),
        (150, 3),
        (3599, 60),
        (3600, 60),
        (3629, 60),
        (3630, 61),
    ];
    for (sec, min) in cases {
        assert_eq!(to_minutes(sec), min, "{sec}초");
    }
}

#[test]
fn minutes_are_at_least_one() {
    for sec in [0, 1, 29, 30, 59] {
        assert_eq!(to_minutes(sec), 1, "{sec}초");
    }
}

// ---- 기준 4: 60초 미만 자동 버림 ----

#[test]
fn auto_discard_boundary_at_60_seconds() {
    assert!(is_auto_discard(0));
    assert!(is_auto_discard(59));
    assert!(!is_auto_discard(60));
    assert!(!is_auto_discard(61));
}

#[test]
fn close_session_discards_under_60_active_seconds() {
    // 경과 5분이지만 일시정지 4분 1초 → 59초 → 버림
    let r = close_session(t(0), &[closed(10, 251)], CloseReason::Stop { at: t(300) });
    assert_eq!(r.active_seconds, 59);
    assert_eq!(r.outcome, Outcome::AutoDiscard);
    // 정확히 60초 → 기록 1분
    let r = close_session(t(0), &[closed(10, 250)], CloseReason::Stop { at: t(300) });
    assert_eq!(r.active_seconds, 60);
    assert_eq!(r.outcome, Outcome::Record { minutes: 1 });
}

#[test]
fn close_session_records_rounded_minutes() {
    let r = close_session(t(0), &[closed(100, 130)], CloseReason::Stop { at: t(120) });
    // 120 − 20(구간 중 [100,120]) = 100초 → 2분
    assert_eq!(r.active_seconds, 100);
    assert_eq!(r.outcome, Outcome::Record { minutes: 2 });
}

// ---- 기준 5: 무입력 일시정지 시작 = max(마지막 입력, 세션 시작, 직전 재개) ----

#[test]
fn idle_pause_backdates_to_last_input() {
    // 세션 0초 시작, 마지막 입력 300초 → 300초로 소급
    assert_eq!(idle_pause_start(t(300), t(0), None), t(300));
    assert_eq!(idle_pause_start(t(900), t(0), Some(t(600))), t(900));
}

#[test]
fn idle_backdate_clamped_to_session_start() {
    // 마지막 입력이 세션 시작보다 앞서면 세션 시작
    assert_eq!(idle_pause_start(t(-120), t(0), None), t(0));
}

#[test]
fn idle_backdate_clamped_to_last_resume() {
    // 마지막 입력이 직전 재개보다 앞서면 직전 재개
    assert_eq!(idle_pause_start(t(500), t(0), Some(t(600))), t(600));
    // 셋 중 가장 늦은 시각
    assert_eq!(idle_pause_start(t(-50), t(0), Some(t(40))), t(40));
}

// ---- 기준 6: 마감 시각 규칙 ----

#[test]
fn close_at_stop_running_is_event_time() {
    assert_eq!(close_at(CloseReason::Stop { at: t(1500) }, None), t(1500));
}

#[test]
fn close_at_stop_while_paused_is_pause_start() {
    assert_eq!(
        close_at(CloseReason::Stop { at: t(1500) }, Some(t(900))),
        t(900)
    );
}

#[test]
fn close_at_shutdown_running_is_event_time() {
    assert_eq!(
        close_at(CloseReason::Shutdown { at: t(1500) }, None),
        t(1500)
    );
}

#[test]
fn shutdown_while_paused_closes_at_pause_start() {
    assert_eq!(
        close_at(CloseReason::Shutdown { at: t(1500) }, Some(t(900))),
        t(900)
    );
    let r = close_session(
        t(0),
        &[closed(100, 200), open(900)],
        CloseReason::Shutdown { at: t(5000) },
    );
    assert_eq!(r.end, t(900));
    assert_eq!(r.pauses[1], closed(900, 900));
    // 부풀지도(5000 기준) 음수도 아님
    assert_eq!(r.active_seconds, 900 - 100);
}

#[test]
fn recovery_uses_last_heartbeat() {
    assert_eq!(
        close_at(
            CloseReason::Recovery {
                last_heartbeat: t(1230)
            },
            None
        ),
        t(1230)
    );
    let r = close_session(
        t(0),
        &[closed(100, 160)],
        CloseReason::Recovery {
            last_heartbeat: t(1230),
        },
    );
    assert_eq!(r.end, t(1230));
    assert_eq!(r.active_seconds, 1230 - 60);
}

#[test]
fn recovery_when_paused_uses_pause_start() {
    assert_eq!(
        close_at(
            CloseReason::Recovery {
                last_heartbeat: t(1230)
            },
            Some(t(700))
        ),
        t(700)
    );
    let r = close_session(
        t(0),
        &[open(700)],
        CloseReason::Recovery {
            last_heartbeat: t(1230),
        },
    );
    assert_eq!(r.end, t(700));
    assert_eq!(r.pauses, vec![closed(700, 700)]);
    assert_eq!(r.active_seconds, 700);
}

// ---- 기준 7: 시계를 읽지 않고, 같은 입력이면 같은 결과 ----

#[test]
fn same_input_same_output_far_from_now() {
    // 먼 과거·미래 시각에서도 인자만으로 계산한다 (현재 시각을 읽으면 결과가 달라진다).
    let past = Utc.with_ymd_and_hms(2001, 1, 1, 0, 0, 0).unwrap();
    let future = Utc.with_ymd_and_hms(2099, 12, 31, 23, 0, 0).unwrap();
    for base in [past, future] {
        let s = base;
        let pauses = [Pause {
            start: s + Duration::seconds(100),
            end: None,
        }];
        let reason = CloseReason::Stop {
            at: s + Duration::seconds(400),
        };
        let a = close_session(s, &pauses, reason);
        let b = close_session(s, &pauses, reason);
        assert_eq!(a, b);
        assert_eq!(a.end, s + Duration::seconds(100));
        assert_eq!(a.active_seconds, 100);
        assert_eq!(a.outcome, Outcome::Record { minutes: 2 });
        assert_eq!(
            active_seconds(s, s + Duration::seconds(400), &pauses),
            100 // 열린 구간 [100, 400]을 뺀다
        );
    }
}

// ---- PR #7 리뷰 지적 회귀 ----

/// 밀리초 단위 시각.
fn tm(ms: i64) -> DateTime<Utc> {
    t(0) + Duration::milliseconds(ms)
}

fn closed_ms(start: i64, end: i64) -> Pause {
    Pause {
        start: tm(start),
        end: Some(tm(end)),
    }
}

// 1) 구간마다 소수 초를 버린 뒤 합산하면 일시정지가 줄어 실제 시간이 부푼다.
// 119.0초 세션에 29.9초 일시정지 2회 → 실제 59.2초 → 59초, 자동 버림.
#[test]
fn fractional_pauses_do_not_inflate_active_time() {
    let pauses = [closed_ms(10_000, 39_900), closed_ms(50_000, 79_900)];
    assert_eq!(active_seconds(tm(0), tm(119_000), &pauses), 59);
    let r = close_session(tm(0), &pauses, CloseReason::Stop { at: tm(119_000) });
    assert_eq!(r.active_seconds, 59);
    assert_eq!(r.outcome, Outcome::AutoDiscard);
}

// 1) 보충: 세션 길이 자체에 소수 초가 있어도 내림한 값 (119.6초 → 119초).
#[test]
fn fractional_session_length_is_floored() {
    assert_eq!(active_seconds(tm(0), tm(119_600), &[]), 119);
    // 일시정지 0.6초 + 0.6초 = 1.2초 → 120.0 − 1.2 = 118.8초 → 118초
    let pauses = [closed_ms(1_000, 1_600), closed_ms(2_000, 2_600)];
    assert_eq!(active_seconds(tm(0), tm(120_000), &pauses), 118);
}

// 2) 열린 구간이 둘 이상인 비정상 입력에서도 끝이 시작보다 앞서는 구간을 돌려주지 않는다.
#[test]
fn multiple_open_pauses_never_yield_inverted_spans() {
    let r = close_session(
        t(0),
        &[open(600), open(800)],
        CloseReason::Stop { at: t(1500) },
    );
    for p in &r.pauses {
        let end = p.end.expect("모든 구간이 닫혀야 함");
        assert!(end >= p.start, "끝이 시작보다 앞섬: {p:?}");
    }
    assert!(r.active_seconds >= 0);
}

// 3) 아주 큰 초에서도 디버그 빌드에서 패닉 없이 값을 돌려준다 (u32 상한으로 포화).
#[test]
fn to_minutes_does_not_overflow_on_huge_input() {
    assert_eq!(to_minutes(i64::MAX), u32::MAX);
    assert_eq!(to_minutes(i64::MAX - 29), u32::MAX);
}
