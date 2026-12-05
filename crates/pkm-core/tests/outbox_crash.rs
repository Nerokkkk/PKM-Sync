//! 작업 카드 4 회귀 테스트 (PR #6 리뷰): 첫 전송 직후 강제 종료돼도 댓글이 두 번 달리지 않는다.
//! 정한 동작: comment 행을 처음 보내기 직전에 attempts=1을 먼저 커밋한다. 401이면 원래 값으로 되돌린다.
//! 서버를 흉내 내는 가짜 TaskSource가 댓글을 실제로 쌓고, 별도 연결로 DB를 들여다본다.

mod common;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use common::*;
use pkm_core::outbox::{enqueue, process_due};
use pkm_core::source::{Comment, Result as SrcResult, SourceError, Task, TaskSource};
use pkm_core::store::Store;
use rusqlite::Connection;

/// add_comment에서 할 일.
#[derive(Clone, Copy)]
enum OnAdd {
    /// 서버에 댓글을 만들고 성공을 돌려준다.
    Ok,
    /// 서버에 댓글을 만든 뒤 프로세스가 죽는다 (패닉으로 흉내).
    CreateThenCrash,
    /// 401을 돌려준다. 서버에는 아무것도 생기지 않는다.
    Auth,
}

/// 댓글을 실제로 쌓는 가짜 서버. add_comment 안에서 별도 연결로 그 행의 attempts를 읽어 둔다.
struct ServerSource {
    db: PathBuf,
    server_now: DateTime<Utc>,
    on_add: Mutex<OnAdd>,
    posted: Mutex<Vec<Comment>>,
    add_calls: Mutex<usize>,
    comments_calls: Mutex<usize>,
    attempts_seen_at_send: Mutex<Vec<i64>>,
}

impl ServerSource {
    fn new(db: &Path, on_add: OnAdd) -> Self {
        Self {
            db: db.to_path_buf(),
            server_now: t0(),
            on_add: Mutex::new(on_add),
            posted: Mutex::new(vec![]),
            add_calls: Mutex::new(0),
            comments_calls: Mutex::new(0),
            attempts_seen_at_send: Mutex::new(vec![]),
        }
    }
    fn set_on_add(&self, on_add: OnAdd) {
        *self.on_add.lock().unwrap() = on_add;
    }
    fn posted_count(&self) -> usize {
        self.posted.lock().unwrap().len()
    }
    fn add_calls(&self) -> usize {
        *self.add_calls.lock().unwrap()
    }
    fn comments_calls(&self) -> usize {
        *self.comments_calls.lock().unwrap()
    }
    fn attempts_seen(&self) -> Vec<i64> {
        self.attempts_seen_at_send.lock().unwrap().clone()
    }
}

impl TaskSource for ServerSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        unreachable!()
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
        unreachable!()
    }
    fn add_comment(&self, _task_id: &str, content: &str, request_id: &str) -> SrcResult<()> {
        *self.add_calls.lock().unwrap() += 1;
        // 보내는 순간 DB에 커밋된 attempts (별도 연결 = 다른 프로세스가 보는 값).
        let seen: i64 = Connection::open(&self.db)
            .unwrap()
            .query_row(
                "SELECT attempts FROM outbox WHERE request_id = ?1",
                [request_id],
                |r| r.get(0),
            )
            .unwrap();
        self.attempts_seen_at_send.lock().unwrap().push(seen);
        let on_add = *self.on_add.lock().unwrap();
        match on_add {
            OnAdd::Ok | OnAdd::CreateThenCrash => {
                self.posted.lock().unwrap().push(Comment {
                    content: content.into(),
                    posted_at: Some(self.server_now),
                });
                if matches!(on_add, OnAdd::CreateThenCrash) {
                    // 잠금을 모두 놓은 뒤 죽는다.
                    panic!("프로세스 강제 종료 흉내");
                }
                Ok(())
            }
            OnAdd::Auth => Err(SourceError::Auth),
        }
    }
    fn comments(&self, _task_id: &str) -> SrcResult<Vec<Comment>> {
        *self.comments_calls.lock().unwrap() += 1;
        Ok(self.posted.lock().unwrap().clone())
    }
    fn close_task(&self, _task_id: &str) -> SrcResult<()> {
        Ok(())
    }
}

fn db_path(f: &Fixture) -> PathBuf {
    f._dir.path().join("pkm.db")
}

/// 별도 연결로 읽은 comment 행의 attempts (없으면 None).
fn committed_attempts(db: &Path) -> Option<i64> {
    Connection::open(db)
        .unwrap()
        .query_row(
            "SELECT attempts FROM outbox WHERE kind = 'comment'",
            [],
            |r| r.get(0),
        )
        .ok()
}

// 요구 1: 첫 전송에서 서버는 댓글을 만들었지만 결과 기록 전에 죽었다.
// 다시 열어 돌리면 조회로 이미 달린 것을 알고 다시 보내지 않는다. 서버 댓글은 1개.
#[test]
fn crash_after_server_created_comment_does_not_post_twice() {
    let mut f = fixture();
    let db = db_path(&f);
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, true).unwrap();
    let server = ServerSource::new(&db, OnAdd::CreateThenCrash);

    let crashed = catch_unwind(AssertUnwindSafe(|| {
        let _ = process_due(&mut f.store, &server, t0());
    }));
    assert!(crashed.is_err(), "강제 종료 흉내가 일어나지 않음");
    assert_eq!(server.posted_count(), 1);
    // 죽은 프로세스의 연결을 버린다 (열린 트랜잭션은 롤백된다).
    let Fixture { _dir, store, clock } = f;
    drop(store);

    // 다음 실행: 새 Store로 다시 연다.
    let mut store = Store::open(&db).unwrap();
    assert_eq!(
        committed_attempts(&db),
        Some(1),
        "보내기 직전에 attempts=1이 커밋되지 않음"
    );
    server.set_on_add(OnAdd::Ok);
    // 재시도 시각이 되기 전이어도 정한 동작상 행은 남아 있다. 백오프와 무관하게 충분히 뒤에 돌린다.
    let later = t0() + chrono::Duration::hours(1);
    process_due(&mut store, &server, later).unwrap();
    process_due(&mut store, &server, later).unwrap();

    assert_eq!(server.comments_calls(), 1, "재시도 전 조회가 없음");
    assert_eq!(server.add_calls(), 1, "댓글을 다시 보냄");
    assert_eq!(server.posted_count(), 1, "서버 댓글이 2개");
    let left: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        left, 0,
        "중복 확인 뒤 comment·close_task 행이 지워지지 않음"
    );
    drop((_dir, clock));
}

// 요구 2: add_comment가 불리는 순간 DB(별도 연결)에는 attempts=1이 커밋되어 있다.
#[test]
fn attempts_is_committed_as_1_before_first_send() {
    let mut f = fixture();
    let db = db_path(&f);
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let server = ServerSource::new(&db, OnAdd::Ok);
    process_due(&mut f.store, &server, t0()).unwrap();
    assert_eq!(server.attempts_seen(), vec![1]);
    // 첫 시도이므로 이번 회차에는 조회하지 않는다 (기존 기준 6 유지).
    assert_eq!(server.comments_calls(), 0);
    assert_eq!(server.posted_count(), 1);
    assert_eq!(committed_attempts(&db), None, "성공한 행이 남음");
}

// 요구 2 보충: 첫 실패의 백오프는 원래 값(0) 기준 그대로 1분, attempts는 1.
#[test]
fn first_failure_after_precommit_still_backs_off_one_minute() {
    let mut f = fixture();
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let src = FakeSource::default();
    src.push_add(Err(SourceError::Retryable("HTTP 503".into())));
    process_due(&mut f.store, &src, t0()).unwrap();
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    assert_eq!(r.next_try_at, t0() + mins(1));
}

// 요구 3: 첫 전송이 401이면 attempts는 0으로 돌아와 있다.
#[test]
fn auth_error_on_first_send_restores_attempts_to_0() {
    let mut f = fixture();
    let db = db_path(&f);
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let server = ServerSource::new(&db, OnAdd::Auth);
    let report = process_due(&mut f.store, &server, t0()).unwrap();
    assert!(report.auth_required);
    assert_eq!(server.attempts_seen(), vec![1], "보내기 직전 커밋");
    assert_eq!(
        committed_attempts(&db),
        Some(0),
        "401 뒤 attempts가 0으로 돌아오지 않음"
    );
    let r = comment_row(&f.store);
    assert_eq!(r.next_try_at, t0());
}

// 요구 3 보충: 재시도(이미 attempts=1) 중 add_comment가 401이면 원래 값 1을 지킨다 (0으로 내리지 않음).
#[test]
fn auth_error_on_retry_send_keeps_attempts() {
    let mut f = fixture();
    let db = db_path(&f);
    let sid = confirmed_session(&f.store, "T1");
    enqueue(&mut f.store, &f.clock, sid, "T1", 25, false).unwrap();
    let retry_at = fail_once(&mut f, &FakeSource::default());
    let server = ServerSource::new(&db, OnAdd::Auth);
    let report = process_due(&mut f.store, &server, retry_at).unwrap();
    assert!(report.auth_required);
    assert_eq!(server.comments_calls(), 1);
    assert_eq!(server.add_calls(), 1);
    let r = comment_row(&f.store);
    assert_eq!(r.attempts, 1);
    assert_eq!(r.next_try_at, retry_at);
}
