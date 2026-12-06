//! 작업 카드 13 테스트 1: 할 일 목록 캐시 (기준 1·2·3·4·7). 가짜 TaskSource와 FakeClock만 쓴다.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, TimeZone, Utc};
use focus_timer::task_cache::{CacheStatus, RefreshOutcome, TaskCache};
use pkm_core::clock::FakeClock;
use pkm_core::source::{Comment, Priority, Result as SrcResult, SourceError, Task, TaskSource};

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap()
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("할 일 {id}"),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

/// 미리 넣어 둔 응답을 차례로 돌려주는 가짜 소스. 큐가 비면 마지막 성공 응답을 되풀이한다.
#[derive(Default)]
struct FakeSource {
    today: Mutex<VecDeque<SrcResult<Vec<Task>>>>,
    overdue: Mutex<VecDeque<SrcResult<Vec<Task>>>>,
    today_calls: AtomicUsize,
    overdue_calls: AtomicUsize,
}

impl FakeSource {
    fn push(&self, today: SrcResult<Vec<Task>>, overdue: SrcResult<Vec<Task>>) {
        self.today.lock().unwrap().push_back(today);
        self.overdue.lock().unwrap().push_back(overdue);
    }
    fn calls(&self) -> (usize, usize) {
        (
            self.today_calls.load(Ordering::SeqCst),
            self.overdue_calls.load(Ordering::SeqCst),
        )
    }
}

impl TaskSource for FakeSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        self.today_calls.fetch_add(1, Ordering::SeqCst);
        self.today.lock().unwrap().pop_front().unwrap_or(Ok(vec![]))
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
        self.overdue_calls.fetch_add(1, Ordering::SeqCst);
        self.overdue
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(vec![]))
    }
    fn add_comment(&self, _: &str, _: &str, _: &str) -> SrcResult<()> {
        unreachable!("캐시는 댓글을 달지 않는다")
    }
    fn comments(&self, _: &str) -> SrcResult<Vec<Comment>> {
        unreachable!("캐시는 댓글을 읽지 않는다")
    }
    fn close_task(&self, _: &str) -> SrcResult<()> {
        unreachable!("캐시는 완료 처리하지 않는다")
    }
}

fn cache() -> (TaskCache, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t0()));
    (TaskCache::new(clock.clone()), clock)
}

fn ids(list: &[Task]) -> Vec<&str> {
    list.iter().map(|t| t.id.as_str()).collect()
}

// ---- 기준 1: 즉시 돌려줌, 처음에는 빈 목록 + 불러오는 중 ----

#[test]
fn first_snapshot_is_empty_and_loading() {
    let (c, _) = cache();
    let s = c.snapshot();
    assert!(s.today.is_empty() && s.overdue.is_empty());
    assert_eq!(s.status, CacheStatus::Loading);
    assert!(s.needs_refresh);
}

#[test]
fn snapshot_never_calls_source() {
    let (c, _) = cache();
    let src = FakeSource::default();
    src.push(Ok(vec![task("a")]), Ok(vec![]));
    let _ = c.snapshot();
    let _ = c.snapshot();
    assert_eq!(src.calls(), (0, 0));
}

// ---- 기준 2: 5분 규칙, 갱신 결과는 다음 요청부터 ----

#[test]
fn refresh_loads_lists_and_next_snapshot_shows_them() {
    let (c, _) = cache();
    let src = FakeSource::default();
    src.push(Ok(vec![task("t1"), task("t2")]), Ok(vec![task("o1")]));
    assert_eq!(c.refresh(&src), RefreshOutcome::Updated);
    let s = c.snapshot();
    assert_eq!(ids(&s.today), vec!["t1", "t2"]);
    assert_eq!(ids(&s.overdue), vec!["o1"]);
    assert_eq!(s.status, CacheStatus::Ready);
    assert!(!s.needs_refresh);
    assert_eq!(src.calls(), (1, 1));
}

#[test]
fn within_five_minutes_no_reload() {
    let (c, clock) = cache();
    let src = FakeSource::default();
    src.push(Ok(vec![task("t1")]), Ok(vec![]));
    c.refresh(&src);
    clock.advance(Duration::seconds(299));
    assert!(!c.snapshot().needs_refresh);
    assert_eq!(c.refresh(&src), RefreshOutcome::NotNeeded);
    clock.set(t0() + Duration::seconds(300));
    assert!(
        !c.snapshot().needs_refresh,
        "정확히 5분은 아직 '오래됨'이 아님"
    );
    assert_eq!(c.refresh(&src), RefreshOutcome::NotNeeded);
    assert_eq!(src.calls(), (1, 1));
}

#[test]
fn after_five_minutes_needs_refresh_and_reloads() {
    let (c, clock) = cache();
    let src = FakeSource::default();
    src.push(Ok(vec![task("old")]), Ok(vec![]));
    c.refresh(&src);
    clock.set(t0() + Duration::seconds(301));
    let s = c.snapshot();
    assert!(s.needs_refresh);
    assert_eq!(
        ids(&s.today),
        vec!["old"],
        "갱신 전에는 지금 목록을 그대로 줌"
    );
    src.push(Ok(vec![task("new")]), Ok(vec![task("o")]));
    assert_eq!(c.refresh(&src), RefreshOutcome::Updated);
    let s = c.snapshot();
    assert_eq!(ids(&s.today), vec!["new"]);
    assert_eq!(ids(&s.overdue), vec!["o"]);
    assert!(!s.needs_refresh);
    assert_eq!(src.calls(), (2, 2));
}

// ---- 기준 3: 실패하면 이전 목록 유지, 실패 종류를 상태로 ----

#[test]
fn failure_keeps_previous_lists_and_reports_kind() {
    let cases = [
        (SourceError::Auth, CacheStatus::AuthRequired),
        (
            SourceError::Retryable("HTTP 503".into()),
            CacheStatus::RetryLater,
        ),
        (
            SourceError::Other("응답 해석 실패".into()),
            CacheStatus::Failed,
        ),
    ];
    for (err, status) in cases {
        let (c, clock) = cache();
        let src = FakeSource::default();
        src.push(Ok(vec![task("keep")]), Ok(vec![task("o-keep")]));
        c.refresh(&src);
        clock.set(t0() + Duration::minutes(10));
        src.push(Err(err.clone()), Ok(vec![]));
        assert_eq!(
            c.refresh(&src),
            RefreshOutcome::Failed(status.clone()),
            "{err:?}"
        );
        let s = c.snapshot();
        assert_eq!(ids(&s.today), vec!["keep"], "{err:?}");
        assert_eq!(ids(&s.overdue), vec!["o-keep"], "{err:?}");
        assert_eq!(s.status, status, "{err:?}");
    }
}

#[test]
fn overdue_failure_also_keeps_both_previous_lists() {
    let (c, clock) = cache();
    let src = FakeSource::default();
    src.push(Ok(vec![task("keep")]), Ok(vec![task("o-keep")]));
    c.refresh(&src);
    clock.set(t0() + Duration::minutes(10));
    src.push(Ok(vec![task("half-new")]), Err(SourceError::Auth));
    assert_eq!(
        c.refresh(&src),
        RefreshOutcome::Failed(CacheStatus::AuthRequired)
    );
    let s = c.snapshot();
    assert_eq!(ids(&s.today), vec!["keep"], "반쪽 갱신이 섞임");
    assert_eq!(ids(&s.overdue), vec!["o-keep"]);
}

#[test]
fn first_load_failure_stays_empty_with_status() {
    let (c, _) = cache();
    let src = FakeSource::default();
    src.push(Err(SourceError::Auth), Ok(vec![]));
    c.refresh(&src);
    let s = c.snapshot();
    assert!(s.today.is_empty());
    assert_eq!(s.status, CacheStatus::AuthRequired);
    assert!(
        s.needs_refresh,
        "한 번도 성공하지 않았으면 여전히 갱신 필요"
    );
}

#[test]
fn success_after_auth_error_clears_status() {
    let (c, _) = cache();
    let src = FakeSource::default();
    src.push(Err(SourceError::Auth), Ok(vec![]));
    c.refresh(&src);
    src.push(Ok(vec![task("t")]), Ok(vec![]));
    assert_eq!(c.refresh(&src), RefreshOutcome::Updated);
    assert_eq!(c.snapshot().status, CacheStatus::Ready);
}

// ---- 기준 4: 동시에 여러 번 요청해도 호출은 한 번 ----

/// today()에서 신호를 받을 때까지 멈추는 소스.
struct BlockingSource {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
    today_calls: AtomicUsize,
    overdue_calls: AtomicUsize,
}

impl TaskSource for BlockingSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        self.today_calls.fetch_add(1, Ordering::SeqCst);
        self.entered.lock().unwrap().send(()).ok();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(StdDuration::from_secs(10))
            .ok();
        Ok(vec![task("t")])
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
        self.overdue_calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![])
    }
    fn add_comment(&self, _: &str, _: &str, _: &str) -> SrcResult<()> {
        unreachable!()
    }
    fn comments(&self, _: &str) -> SrcResult<Vec<Comment>> {
        unreachable!()
    }
    fn close_task(&self, _: &str) -> SrcResult<()> {
        unreachable!()
    }
}

#[test]
fn concurrent_refreshes_call_source_once() {
    let (c, _) = cache();
    let c = Arc::new(c);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let src = Arc::new(BlockingSource {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
        today_calls: AtomicUsize::new(0),
        overdue_calls: AtomicUsize::new(0),
    });

    // 첫 갱신이 today() 안에서 멈춘 동안 다른 요청 3개를 보낸다.
    let first = {
        let (c, src) = (c.clone(), src.clone());
        std::thread::spawn(move || c.refresh(src.as_ref()))
    };
    entered_rx
        .recv_timeout(StdDuration::from_secs(10))
        .expect("첫 갱신이 소스를 부르지 않음");
    let others: Vec<_> = (0..3)
        .map(|_| {
            let (c, src) = (c.clone(), src.clone());
            std::thread::spawn(move || c.refresh(src.as_ref()))
        })
        .collect();
    let other_results: Vec<RefreshOutcome> =
        others.into_iter().map(|h| h.join().unwrap()).collect();
    release_tx.send(()).unwrap();
    let first_result = first.join().unwrap();

    assert_eq!(first_result, RefreshOutcome::Updated);
    assert!(
        other_results
            .iter()
            .all(|r| *r == RefreshOutcome::AlreadyRunning),
        "{other_results:?}"
    );
    assert_eq!(src.today_calls.load(Ordering::SeqCst), 1);
    assert_eq!(src.overdue_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn snapshot_is_immediate_while_refresh_is_running() {
    let (c, _) = cache();
    let c = Arc::new(c);
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let src = Arc::new(BlockingSource {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
        today_calls: AtomicUsize::new(0),
        overdue_calls: AtomicUsize::new(0),
    });
    let worker = {
        let (c, src) = (c.clone(), src.clone());
        std::thread::spawn(move || c.refresh(src.as_ref()))
    };
    entered_rx.recv_timeout(StdDuration::from_secs(10)).unwrap();
    // 갱신이 멈춰 있어도 snapshot은 바로 돌아온다 (스레드로 재고 1초 안).
    let (tx, rx) = mpsc::channel();
    {
        let c = c.clone();
        std::thread::spawn(move || {
            tx.send(c.snapshot()).ok();
        });
    }
    let snap = rx
        .recv_timeout(StdDuration::from_secs(1))
        .expect("갱신 중에 snapshot이 막힘");
    assert_eq!(snap.status, CacheStatus::Loading);
    release_tx.send(()).unwrap();
    worker.join().unwrap();
}

// ---- 기준 7: 순수 로직 (주입한 시계·소스만) ----

#[test]
fn age_is_measured_with_injected_clock_only() {
    // 시계가 2031년이다. 실제 현재 시각으로 나이를 재면 결과가 달라진다.
    let (c, clock) = cache();
    let src = FakeSource::default();
    c.refresh(&src);
    assert!(!c.snapshot().needs_refresh);
    clock.set(t0() + Duration::hours(1));
    assert!(c.snapshot().needs_refresh);
    clock.set(t0() + Duration::seconds(10));
    assert!(!c.snapshot().needs_refresh);
}
