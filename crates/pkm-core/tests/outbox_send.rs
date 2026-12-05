//! 작업 카드 4 통합 테스트: 넣기·보내기·완료 순서·미전송 수 (기준 1·2·3·7).
//! 가짜 TaskSource와 FakeClock만 쓴다. 실제 네트워크는 쓰지 않는다.

mod common;

use common::*;
use pkm_core::outbox::{enqueue, pending_count, process_due};
use pkm_core::source::SourceError;
use rusqlite::params;

// ---- 기준 1 ----

#[test]
fn enqueue_inserts_comment_row_with_fresh_fields() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let rs = rows(&f.store);
    assert_eq!(rs.len(), 1);
    let r = &rs[0];
    assert_eq!(r.session_id, sid);
    assert_eq!(r.kind, "comment");
    assert!(!r.request_id.is_empty());
    assert_eq!(r.created_at, t0());
    assert_eq!(r.attempts, 0);
    assert_eq!(r.next_try_at, t0());
    assert_eq!(r.last_error, None);
}

#[test]
fn enqueue_complete_adds_close_task_row_with_own_request_id() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let rs = rows(&f.store);
    let kinds: Vec<&str> = rs.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, vec!["comment", "close_task"]);
    assert_ne!(rs[0].request_id, rs[1].request_id);
    assert!(rs.iter().all(|r| r.session_id == sid && r.attempts == 0));
    assert!(rs
        .iter()
        .all(|r| r.created_at == t0() && r.next_try_at == t0()));
}

#[test]
fn enqueue_request_ids_are_unique_across_sessions() {
    let mut f = fixture();
    let a = confirmed_session(&f.store, "T1");
    let b = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, a, "T1", 25, true).unwrap();
    enqueue(&mut f.store, &f.clock, b, "T1", 25, true).unwrap();
    let mut ids: Vec<String> = rows(&f.store).into_iter().map(|r| r.request_id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
}

#[test]
fn enqueue_is_atomic_when_second_insert_fails() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    // close_task 행 INSERT만 실패하게 만든다.
    f.store
        .conn()
        .execute_batch(
            "CREATE TRIGGER fail_close BEFORE INSERT ON outbox WHEN NEW.kind = 'close_task'
             BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    assert!(enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).is_err());
    assert!(rows(&f.store).is_empty(), "comment 행이 남음");
}

// ---- 기준 2 ----

#[test]
fn process_due_sends_comment_content_and_request_id_then_deletes() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let rid = comment_row(&f.store).request_id;
    let src = FakeSource::default();
    process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(
        src.calls(),
        vec![Call::AddComment {
            task_id: "T1".into(),
            content: "실제 작업시간: 25분".into(),
            request_id: rid,
        }]
    );
    assert!(rows(&f.store).is_empty());
}

#[test]
fn process_due_skips_rows_not_yet_due() {
    let mut f = fixture();
    let a = confirmed_session(&f.store, "TA");
    let b = confirmed_session(&f.store, "TB");
    enqueue(&mut f.store, &f.clock, a, "TA", 10, false).unwrap();
    enqueue(&mut f.store, &f.clock, b, "TB", 20, false).unwrap();
    // B의 next_try_at을 미래로 미룬다.
    f.store
        .conn()
        .execute(
            "UPDATE outbox SET next_try_at = ?1 WHERE session_id = ?2",
            params![
                (t0() + mins(5)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                b
            ],
        )
        .unwrap();
    let src = FakeSource::default();
    process_due(&mut f.store, &src, t0() + mins(1)).unwrap();
    let sent: Vec<String> = src
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::AddComment { task_id, .. } => Some(task_id),
            _ => None,
        })
        .collect();
    assert_eq!(sent, vec!["TA".to_string()]);
    let left = rows(&f.store);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].session_id, b);
}

#[test]
fn process_due_sends_row_exactly_at_next_try_at() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    // next_try_at == now 이면 보낸다 ("이하").
    process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(src.add_calls(), 1);
}

// ---- 기준 3 ----

#[test]
fn close_task_sent_only_after_comment_succeeds() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let src = FakeSource::default();
    // 한 회차에 close까지 보내든 다음 회차에 보내든 허용한다. 순서만 본다.
    process_due(&mut f.store, &src, t0()).unwrap();
    process_due(&mut f.store, &src, t0()).unwrap();
    let calls = src.calls();
    let add_at = calls
        .iter()
        .position(|c| matches!(c, Call::AddComment { .. }))
        .expect("댓글 전송");
    let close_at = calls
        .iter()
        .position(|c| matches!(c, Call::Close(_)))
        .expect("완료 처리 전송");
    assert!(add_at < close_at, "{calls:?}");
    assert_eq!(calls[close_at], Call::Close("T1".into()));
    assert!(rows(&f.store).is_empty());
}

#[test]
fn close_task_not_sent_while_comment_row_remains() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(retryable()));
    process_due(&mut f.store, &src, t0()).unwrap();
    process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(src.close_calls(), 0, "{:?}", src.calls());
    let kinds: Vec<String> = rows(&f.store).into_iter().map(|r| r.kind).collect();
    assert_eq!(kinds, vec!["comment".to_string(), "close_task".to_string()]);
}

#[test]
fn close_task_of_other_session_is_not_blocked() {
    let mut f = fixture();
    let a = confirmed_session(&f.store, "TA");
    let b = confirmed_session(&f.store, "TB");
    enqueue(&mut f.store, &f.clock, a, "TA", 10, true).unwrap();
    enqueue(&mut f.store, &f.clock, b, "TB", 20, true).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(retryable())); // A의 댓글만 실패
    process_due(&mut f.store, &src, t0()).unwrap();
    process_due(&mut f.store, &src, t0()).unwrap();
    let closes: Vec<Call> = src
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Close(_)))
        .collect();
    assert_eq!(closes, vec![Call::Close("TB".into())]);
}

#[test]
fn comment_404_gives_up_whole_session() {
    let mut f = fixture();
    let a = confirmed_session(&f.store, "TA");
    let b = confirmed_session(&f.store, "TB");
    enqueue(&mut f.store, &f.clock, a, "TA", 10, true).unwrap();
    enqueue(&mut f.store, &f.clock, b, "TB", 20, false).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(SourceError::NotFound)); // A의 댓글
    let report = process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(report.gave_up_sessions, vec![a]);
    assert!(
        !src.calls().contains(&Call::Close("TA".into())),
        "{:?}",
        src.calls()
    );
    assert!(rows(&f.store).iter().all(|r| r.session_id != a));
    // 다른 세션은 계속 처리된다.
    assert_eq!(src.add_calls(), 2);
    assert!(rows(&f.store).is_empty());
}

// ---- 기준 7 ----

#[test]
fn pending_count_tracks_remaining_rows() {
    let mut f = fixture();
    assert_eq!(pending_count(&f.store).unwrap(), 0);
    let a = confirmed_session(&f.store, "TA");
    let b = confirmed_session(&f.store, "TB");
    enqueue(&mut f.store, &f.clock, a, "TA", 10, true).unwrap();
    enqueue(&mut f.store, &f.clock, b, "TB", 20, false).unwrap();
    assert_eq!(pending_count(&f.store).unwrap(), 3);
    let src = FakeSource::default();
    src.push_add(Err(retryable())); // A 댓글 실패 → A 두 행 남음
    process_due(&mut f.store, &src, t0()).unwrap();
    assert_eq!(pending_count(&f.store).unwrap(), 2);
    let later = comment_row(&f.store).next_try_at;
    process_due(&mut f.store, &src, later).unwrap();
    process_due(&mut f.store, &src, later).unwrap();
    assert_eq!(pending_count(&f.store).unwrap(), 0);
}
