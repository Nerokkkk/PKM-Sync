//! 작업 카드 4 통합 테스트: 재시도 백오프·인증 오류·재시도 전 중복 확인 (기준 4·5·6).
//! 가짜 TaskSource와 FakeClock만 쓴다. 실제 네트워크는 쓰지 않는다.

mod common;

use common::*;
use pkm_core::outbox::{enqueue, process_due};
use pkm_core::source::SourceError;

// ---- 기준 4 ----

#[test]
fn retryable_error_keeps_row_with_backoff_and_error_text() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let rid = comment_row(&f.store).request_id;
    let src = FakeSource::default();
    src.push_add(Err(retryable()));
    let now = t0() + mins(3);
    let report = process_due(&mut f.store, &src, now).unwrap();
    assert_eq!(report.retry_later, 1);
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    assert_eq!(r.next_try_at, now + mins(1));
    assert_eq!(r.request_id, rid, "재시도에도 같은 request_id");
    assert_eq!(r.created_at, t0(), "created_at은 바뀌지 않는다");
    let err = r.last_error.expect("last_error");
    assert!(!err.trim().is_empty());
}

#[test]
fn backoff_doubles_and_caps_at_30_minutes() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let mut now = t0();
    // attempts 1..=7 → 1, 2, 4, 8, 16, 30, 30분
    for (attempt, delay) in [1, 2, 4, 8, 16, 30, 30].into_iter().enumerate() {
        src.push_add(Err(retryable()));
        // 재시도 회차에는 중복 확인 조회가 먼저 온다 (빈 목록 = 중복 없음).
        process_due(&mut f.store, &src, now).unwrap();
        let r = comment_row(&f.store);
        assert_eq!(r.attempts, attempt as i64 + 1);
        assert_eq!(r.next_try_at, now + mins(delay), "attempts={}", r.attempts);
        now = r.next_try_at;
    }
}

#[test]
fn other_error_is_handled_like_retryable() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(SourceError::Other("HTTP 400".into())));
    process_due(&mut f.store, &src, t0()).unwrap();
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    assert_eq!(r.next_try_at, t0() + mins(1));
    assert!(r.last_error.is_some());
}

#[test]
fn close_task_failure_also_backs_off() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let src = FakeSource::default();
    src.push_close(Err(retryable()));
    process_due(&mut f.store, &src, t0()).unwrap();
    process_due(&mut f.store, &src, t0()).unwrap();
    let rs = rows(&f.store);
    assert_eq!(rs.len(), 1, "{rs:?}");
    assert_eq!(rs[0].kind, "close_task");
    assert_eq!(rs[0].attempts, 1);
    assert_eq!(rs[0].next_try_at, t0() + mins(1));
}

// ---- 기준 5 ----

#[test]
fn auth_error_keeps_rows_and_stops_the_round() {
    let mut f = fixture();
    let a = confirmed_session(&f.store, "TA");
    let b = confirmed_session(&f.store, "TB");
    enqueue(&mut f.store, &f.clock, a, "TA", 10, true).unwrap();
    enqueue(&mut f.store, &f.clock, b, "TB", 20, false).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(SourceError::Auth));
    let report = process_due(&mut f.store, &src, t0()).unwrap();
    assert!(report.auth_required);
    assert_eq!(
        src.calls().len(),
        1,
        "회차를 멈추지 않음: {:?}",
        src.calls()
    );
    let rs = rows(&f.store);
    assert_eq!(rs.len(), 3);
    assert!(rs.iter().all(|r| r.attempts == 0 && r.next_try_at == t0()));
}

// ---- 기준 6 ----

#[test]
fn first_attempt_does_not_look_up_comments() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(src.comments_calls(), 0);
}

#[test]
fn retry_finds_recent_same_comment_and_deletes_without_sending() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    // 서버는 첫 시도 때 실제로 댓글을 달았다 (응답만 유실). 서버 시계가 4분 늦다.
    src.push_comments(Ok(vec![
        comment("다른 댓글", Some(t0())),
        comment("실제 작업시간: 25분", Some(t0() - mins(4))),
    ]));
    process_due(&mut f.store, &src, retry_at).unwrap();
    process_due(&mut f.store, &src, retry_at).unwrap();
    assert_eq!(src.add_calls(), 1, "댓글을 다시 보냄: {:?}", src.calls());
    assert_eq!(src.comments_calls(), 1);
    assert!(src.calls().contains(&Call::Comments("T1".into())));
    // 성공으로 처리했으므로 완료 처리도 이어서 보낸다.
    assert_eq!(src.close_calls(), 1);
    assert!(rows(&f.store).is_empty());
}

#[test]
fn retry_sends_when_same_comment_is_older_than_window() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    // 같은 내용이지만 행 생성 6분 전: 예전 세션의 댓글로 본다.
    src.push_comments(Ok(vec![comment(
        "실제 작업시간: 25분",
        Some(t0() - mins(6)),
    )]));
    process_due(&mut f.store, &src, retry_at).unwrap();
    assert_eq!(src.add_calls(), 2);
    assert!(rows(&f.store).is_empty());
}

#[test]
fn retry_sends_when_recent_comment_has_different_content() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    src.push_comments(Ok(vec![comment("실제 작업시간: 26분", Some(t0()))]));
    process_due(&mut f.store, &src, retry_at).unwrap();
    assert_eq!(src.add_calls(), 2);
}

#[test]
fn retry_ignores_comment_without_posted_at() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    src.push_comments(Ok(vec![comment("실제 작업시간: 25분", None)]));
    process_due(&mut f.store, &src, retry_at).unwrap();
    assert_eq!(src.add_calls(), 2);
}

#[test]
fn retry_lookup_failure_backs_off_without_sending() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    src.push_comments(Err(retryable()));
    process_due(&mut f.store, &src, retry_at).unwrap();
    assert_eq!(src.add_calls(), 1, "조회 실패인데 보냄");
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 2);
    assert_eq!(r.next_try_at, retry_at + mins(2));
    assert!(r.last_error.is_some());
}

#[test]
fn retry_lookup_auth_error_stops_without_counting() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    let retry_at = fail_once(&mut f, &src);
    src.push_comments(Err(SourceError::Auth));
    let report = process_due(&mut f.store, &src, retry_at).unwrap();
    assert!(report.auth_required);
    assert_eq!(src.add_calls(), 1);
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    assert_eq!(r.next_try_at, retry_at);
}
