//! 작업 카드 17 테스트: Todoist 댓글 전송 스레드 (기준 1~7). 가짜 TaskSource, FakeClock, 임시 DB만 쓴다.
//! 실제 Todoist에는 접속하지 않는다. 토큰은 가짜 문자열이다.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone, Utc};
use pkm_core::clock::FakeClock;
use pkm_core::outbox::enqueue;
use pkm_core::source::{Comment, Result as SrcResult, SourceError, Task, TaskSource};
use pkm_core::store::Store;
use pkm_core::token::{MemoryTokenStore, TokenStore};
use pkm_tray::comment_sender::{
    pending_label, tooltip_with_pending, CommentSender, SenderConfig, SenderEvent, SenderNotice,
    SenderSignal, SourceFactory, SEND_INTERVAL, SHUTDOWN_WAIT,
};
use pkm_tray::tooltip::MAX_TOOLTIP_UNITS;
use rusqlite::params;
use tempfile::TempDir;

const FAKE_TOKEN: &str = "fake0token0abc";
const LONG: Duration = Duration::from_secs(3600);
const WAIT: Duration = Duration::from_secs(5);

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap()
}

// ---- 가짜 Todoist ----

#[derive(Default)]
struct Fake {
    add_results: Mutex<VecDeque<SrcResult<()>>>,
    add_calls: AtomicUsize,
    tokens_seen: Mutex<Vec<String>>,
    /// Some이면 add_comment가 이 신호를 받을 때까지 멈춘다.
    block: Mutex<Option<mpsc::Receiver<()>>>,
    entered: Mutex<Option<mpsc::Sender<()>>>,
}

struct FakeSource(Arc<Fake>);

impl TaskSource for FakeSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        Ok(vec![])
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
        Ok(vec![])
    }
    fn add_comment(&self, _: &str, _: &str, _: &str) -> SrcResult<()> {
        self.0.add_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.0.entered.lock().unwrap().as_ref() {
            tx.send(()).ok();
        }
        let block = self.0.block.lock().unwrap().take();
        if let Some(rx) = block {
            rx.recv_timeout(Duration::from_secs(20)).ok();
        }
        self.0
            .add_results
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(()))
    }
    fn comments(&self, _: &str) -> SrcResult<Vec<Comment>> {
        Ok(vec![])
    }
    fn close_task(&self, _: &str) -> SrcResult<()> {
        Ok(())
    }
}

fn factory(fake: &Arc<Fake>) -> SourceFactory {
    let fake = fake.clone();
    Arc::new(move |token: &str| {
        fake.tokens_seen.lock().unwrap().push(token.to_string());
        Box::new(FakeSource(fake.clone())) as Box<dyn TaskSource>
    })
}

// ---- 준비 ----

struct Setup {
    dir: TempDir,
    clock: Arc<FakeClock>,
    tokens: Arc<MemoryTokenStore>,
    fake: Arc<Fake>,
}

fn setup(with_token: bool) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    Store::open(&dir.path().join("pkm.db")).unwrap();
    let tokens = Arc::new(MemoryTokenStore::default());
    if with_token {
        tokens.set(FAKE_TOKEN).unwrap();
    }
    Setup {
        dir,
        clock: Arc::new(FakeClock::new(t0())),
        tokens,
        fake: Arc::new(Fake::default()),
    }
}

fn db(s: &Setup) -> PathBuf {
    s.dir.path().join("pkm.db")
}

fn spawn(s: &Setup, interval: Duration) -> CommentSender {
    CommentSender::spawn(
        SenderConfig {
            db_path: db(s),
            interval,
        },
        s.tokens.clone(),
        factory(&s.fake),
        s.clock.clone(),
    )
}

/// 확정한 세션 하나와 그 댓글 대기열 행을 넣는다. 세션 id를 돌려준다.
fn confirmed_record(path: &Path, clock: &FakeClock, title: &str) -> i64 {
    let mut store = Store::open(path).unwrap();
    store
        .conn()
        .execute(
            "INSERT INTO sessions (source, task_id, task_title, project_name, planned_minutes,
                 due_date, is_recurring, started_at, ended_at, status,
                 computed_seconds, confirmed_minutes, completed_task)
             VALUES ('todoist', ?1, ?2, 'p', NULL, NULL, 0,
                 '2031-03-09T07:00:00Z', '2031-03-09T07:30:00Z', 'confirmed', 1800, 30, 0)",
            params![format!("task-{title}"), title],
        )
        .unwrap();
    let sid = store.conn().last_insert_rowid();
    enqueue(&mut store, clock, sid, &format!("task-{title}"), 30, false).unwrap();
    sid
}

fn pending_rows(path: &Path) -> i64 {
    Store::open(path)
        .unwrap()
        .conn()
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
        .unwrap()
}

/// 조건이 맞을 때까지 사건을 받는다. 받은 사건을 모두 돌려준다.
fn events_until(sender: &CommentSender, done: impl Fn(&[SenderEvent]) -> bool) -> Vec<SenderEvent> {
    let mut got = Vec::new();
    let until = Instant::now() + WAIT;
    while Instant::now() < until {
        if let Some(e) = sender.recv_timeout(Duration::from_millis(100)) {
            got.push(e);
            if done(&got) {
                return got;
            }
        }
    }
    panic!("기대한 사건이 오지 않음: {got:?}");
}

/// 잠깐 동안 오는 사건을 모두 모은다.
fn drain_for(sender: &CommentSender, d: Duration) -> Vec<SenderEvent> {
    let mut got = Vec::new();
    let until = Instant::now() + d;
    while Instant::now() < until {
        if let Some(e) = sender.recv_timeout(Duration::from_millis(50)) {
            got.push(e);
        }
    }
    got
}

fn last_pending(events: &[SenderEvent]) -> Option<i64> {
    events.iter().rev().find_map(|e| match e {
        SenderEvent::Pending(n) => Some(*n),
        _ => None,
    })
}

fn notices(events: &[SenderEvent]) -> Vec<SenderNotice> {
    events
        .iter()
        .filter_map(|e| match e {
            SenderEvent::Notice(n) => Some(n.clone()),
            _ => None,
        })
        .collect()
}

// ---- 기준 1: 주기와 즉시 실행 신호 ----

#[test]
fn defaults() {
    assert_eq!(SEND_INTERVAL, Duration::from_secs(60));
    assert_eq!(SHUTDOWN_WAIT, Duration::from_secs(3));
}

#[test]
fn record_confirmed_signal_sends_immediately() {
    let s = setup(true);
    let sender = spawn(&s, LONG); // 주기로는 1시간 뒤에야 돈다
    drain_for(&sender, Duration::from_millis(200));
    confirmed_record(&db(&s), &s.clock, "보고서");
    sender.signal(SenderSignal::RecordConfirmed);
    let ev = events_until(&sender, |e| last_pending(e) == Some(0));
    assert_eq!(s.fake.add_calls.load(Ordering::SeqCst), 1, "{ev:?}");
    assert_eq!(pending_rows(&db(&s)), 0);
    assert_eq!(
        s.fake
            .tokens_seen
            .lock()
            .unwrap()
            .last()
            .map(String::as_str),
        Some(FAKE_TOKEN)
    );
    sender.stop();
}

#[test]
fn interval_sends_without_signal() {
    let s = setup(true);
    let sender = spawn(&s, Duration::from_millis(50));
    // 시작 직후 회차(빈 대기열)가 끝난 뒤에 기록을 넣는다.
    drain_for(&sender, Duration::from_millis(200));
    confirmed_record(&db(&s), &s.clock, "보고서");
    let until = Instant::now() + WAIT;
    while s.fake.add_calls.load(Ordering::SeqCst) == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        s.fake.add_calls.load(Ordering::SeqCst),
        1,
        "신호 없이 주기로 보내지 않음"
    );
    events_until(&sender, |e| last_pending(e) == Some(0));
    sender.stop();
}

#[test]
fn records_waiting_at_startup_are_sent() {
    // 작업 카드 14 시험 때 이미 쌓인 기록도 보낸다.
    let s = setup(true);
    confirmed_record(&db(&s), &s.clock, "예전 기록 1");
    confirmed_record(&db(&s), &s.clock, "예전 기록 2");
    let sender = spawn(&s, Duration::from_millis(50));
    events_until(&sender, |e| last_pending(e) == Some(0));
    assert_eq!(s.fake.add_calls.load(Ordering::SeqCst), 2);
    sender.stop();
}

#[test]
fn sending_does_not_block_other_db_writers() {
    // 전송이 Todoist 응답을 기다리는 동안에도 타이머 쪽(다른 연결)은 DB에 쓸 수 있다.
    let s = setup(true);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *s.fake.entered.lock().unwrap() = Some(entered_tx);
    *s.fake.block.lock().unwrap() = Some(release_rx);
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, LONG);
    sender.signal(SenderSignal::RecordConfirmed);
    entered_rx.recv_timeout(WAIT).expect("전송이 시작되지 않음");
    let started = Instant::now();
    confirmed_record(&db(&s), &s.clock, "다른 기록"); // 다른 연결로 쓰기
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "전송 중에 다른 연결의 쓰기가 막힘 ({:?})",
        started.elapsed()
    );
    release_tx.send(()).unwrap();
    sender.stop();
}

// ---- 기준 2: 토큰 없음 ----

#[test]
fn without_token_nothing_is_sent_and_queue_stays() {
    let s = setup(false);
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, Duration::from_millis(50));
    sender.signal(SenderSignal::RecordConfirmed);
    let ev = drain_for(&sender, Duration::from_millis(400));
    assert_eq!(s.fake.add_calls.load(Ordering::SeqCst), 0, "토큰 없이 보냄");
    assert_eq!(pending_rows(&db(&s)), 1);
    assert_eq!(
        last_pending(&ev),
        Some(1),
        "토큰이 없어도 미전송 건수는 알려야 함: {ev:?}"
    );
    sender.stop();
}

#[test]
fn saving_token_sends_right_away() {
    let s = setup(false);
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, LONG);
    drain_for(&sender, Duration::from_millis(200));
    s.tokens.set(FAKE_TOKEN).unwrap();
    sender.signal(SenderSignal::TokenSaved);
    events_until(&sender, |e| last_pending(e) == Some(0));
    assert_eq!(s.fake.add_calls.load(Ordering::SeqCst), 1);
    sender.stop();
}

// ---- 기준 3: 401 알림은 토큰을 다시 저장할 때까지 한 번 ----

#[test]
fn auth_error_notifies_once_until_token_saved() {
    let s = setup(true);
    // 회차가 여러 번 돌아도 계속 401이 나오게 넉넉히 넣는다.
    for _ in 0..10_000 {
        s.fake
            .add_results
            .lock()
            .unwrap()
            .push_back(Err(SourceError::Auth));
    }
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, Duration::from_millis(50));
    let ev = drain_for(&sender, Duration::from_millis(600));
    assert!(
        s.fake.add_calls.load(Ordering::SeqCst) >= 2,
        "여러 회차가 돌지 않음"
    );
    assert_eq!(notices(&ev), vec![SenderNotice::TokenNeeded], "{ev:?}");
    assert_eq!(pending_rows(&db(&s)), 1, "401인데 대기열이 줄어듦");

    // 토큰을 다시 저장하면 기억을 지우므로, 여전히 401이면 다시 한 번 알린다.
    s.tokens.set("fake0token0new").unwrap();
    sender.signal(SenderSignal::TokenSaved);
    let ev = drain_for(&sender, Duration::from_millis(600));
    assert_eq!(notices(&ev), vec![SenderNotice::TokenNeeded], "{ev:?}");
    sender.stop();
}

#[test]
fn token_needed_notice_text_and_persistence() {
    assert_eq!(
        SenderNotice::TokenNeeded.text(),
        "Todoist 토큰을 다시 입력해 주세요"
    );
    assert!(SenderNotice::TokenNeeded.persistent());
}

// ---- 기준 4: 404 포기는 세션마다 한 번, 로컬 기록은 남음 ----

#[test]
fn not_found_notifies_once_per_session_with_title() {
    let s = setup(true);
    for _ in 0..2 {
        s.fake
            .add_results
            .lock()
            .unwrap()
            .push_back(Err(SourceError::NotFound));
    }
    let a = confirmed_record(&db(&s), &s.clock, "지운 할 일 A");
    let b = confirmed_record(&db(&s), &s.clock, "지운 할 일 B");
    let sender = spawn(&s, Duration::from_millis(50));
    let ev = drain_for(&sender, Duration::from_millis(600));
    let mut got = notices(&ev);
    got.sort_by_key(|n| match n {
        SenderNotice::GaveUp { session_id, .. } => *session_id,
        _ => 0,
    });
    assert_eq!(
        got,
        vec![
            SenderNotice::GaveUp {
                session_id: a,
                task_title: "지운 할 일 A".into()
            },
            SenderNotice::GaveUp {
                session_id: b,
                task_title: "지운 할 일 B".into()
            },
        ],
        "{ev:?}"
    );
    assert_eq!(pending_rows(&db(&s)), 0);
    // 로컬 기록(세션)은 그대로 남는다.
    let sessions: i64 = Store::open(&db(&s))
        .unwrap()
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM sessions WHERE status = 'confirmed'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sessions, 2);
    sender.stop();
}

#[test]
fn gave_up_notice_text() {
    let n = SenderNotice::GaveUp {
        session_id: 7,
        task_title: "보고서 쓰기".into(),
    };
    assert_eq!(
        n.text(),
        "할 일이 없어 기록을 보내지 못했습니다: 보고서 쓰기"
    );
}

// ---- 기준 5: 미전송 건수 ----

#[test]
fn pending_count_reported_after_retryable_failure_and_cleared_after_success() {
    let s = setup(true);
    s.fake
        .add_results
        .lock()
        .unwrap()
        .push_back(Err(SourceError::Retryable("연결 실패".into())));
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, LONG);
    sender.signal(SenderSignal::RecordConfirmed);
    events_until(&sender, |e| last_pending(e) == Some(1));
    // 재시도 시각(1분 뒤)이 되면 다음 회차에 보낸다.
    s.clock.set(t0() + chrono::Duration::minutes(2));
    sender.signal(SenderSignal::RecordConfirmed);
    events_until(&sender, |e| last_pending(e) == Some(0));
    sender.stop();
}

#[test]
fn pending_label_text() {
    assert_eq!(pending_label(0), None);
    assert_eq!(pending_label(1).as_deref(), Some("미전송 1건"));
    assert_eq!(pending_label(12).as_deref(), Some("미전송 12건"));
}

#[test]
fn tooltip_keeps_pending_label_within_limit() {
    assert_eq!(
        tooltip_with_pending("진행 중: 보고서 (3분)", 0),
        "진행 중: 보고서 (3분)"
    );
    let tip = tooltip_with_pending("진행 중: 보고서 (3분)", 2);
    assert!(tip.starts_with("진행 중: 보고서"), "{tip}");
    assert!(tip.contains("미전송 2건"), "{tip}");
    let long = format!("진행 중: {} (3분)", "긴 제목 ".repeat(40));
    let tip = tooltip_with_pending(&long, 5);
    assert!(
        tip.encode_utf16().count() <= MAX_TOOLTIP_UNITS,
        "{}",
        tip.encode_utf16().count()
    );
    assert!(
        tip.contains("미전송 5건"),
        "줄여도 미전송 표시는 남아야 함: {tip}"
    );
}

// ---- 기준 6: 끝낼 때 최대 3초 ----

#[test]
fn stop_returns_quickly_when_idle() {
    let s = setup(true);
    let sender = spawn(&s, LONG);
    let started = Instant::now();
    assert!(sender.stop(), "쉬는 중인데 제때 끝나지 않음");
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn stop_waits_at_most_three_seconds_while_sending() {
    let s = setup(true);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (_release_tx, release_rx) = mpsc::channel::<()>(); // 풀어 주지 않는다 (응답이 오지 않는 Todoist)
    *s.fake.entered.lock().unwrap() = Some(entered_tx);
    *s.fake.block.lock().unwrap() = Some(release_rx);
    confirmed_record(&db(&s), &s.clock, "보고서");
    let sender = spawn(&s, LONG);
    sender.signal(SenderSignal::RecordConfirmed);
    entered_rx.recv_timeout(WAIT).expect("전송이 시작되지 않음");
    let started = Instant::now();
    let finished = sender.stop();
    let took = started.elapsed();
    assert!(!finished, "전송 중인데 끝났다고 함");
    assert!(
        took >= Duration::from_millis(2500) && took < Duration::from_millis(4500),
        "3초 안팎이 아님: {took:?}"
    );
    // 보내던 행은 남아 있어 다음 실행에서 이어 보낸다.
    assert_eq!(pending_rows(&db(&s)), 1);
}
