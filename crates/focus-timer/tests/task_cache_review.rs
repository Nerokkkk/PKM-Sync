//! 작업 카드 13 회귀 테스트 (PR #15 리뷰 지적 1): 갱신 도중 토큰이 바뀌면 이전 토큰의 늦은 응답을 버린다.
//! 정한 동작: 토큰 세대 번호를 두어 호출 시작과 끝의 세대가 다르면 결과를 반영하지 않는다.

use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, TimeZone, Utc};
use focus_timer::task_cache::{CacheStatus, TaskCache};
use pkm_core::clock::FakeClock;
use pkm_core::source::{Comment, Priority, Result as SrcResult, SourceError, Task, TaskSource};

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap()
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: id.into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

/// today()에서 신호를 받을 때까지 멈췄다가, 받은 결과를 돌려주는 소스.
struct GatedSource {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<SrcResult<Vec<Task>>>>,
}

impl TaskSource for GatedSource {
    fn today(&self) -> SrcResult<Vec<Task>> {
        self.entered.lock().unwrap().send(()).ok();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(StdDuration::from_secs(10))
            .unwrap_or(Ok(vec![]))
    }
    fn overdue(&self) -> SrcResult<Vec<Task>> {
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

/// 소스 안에서 멈춘 갱신 도중 `token_changed()`를 부르고, 그 뒤 이전 요청의 결과(`late`)를 흘려보낸다.
fn token_changes_during_refresh(cache: &Arc<TaskCache>, late: SrcResult<Vec<Task>>) {
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let src = Arc::new(GatedSource {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
    });
    let worker = {
        let (cache, src) = (cache.clone(), src.clone());
        std::thread::spawn(move || cache.refresh(src.as_ref()))
    };
    entered_rx
        .recv_timeout(StdDuration::from_secs(10))
        .expect("갱신이 소스를 부르지 않음");
    cache.token_changed(); // 새 토큰 저장
    release_tx.send(late).unwrap();
    worker.join().unwrap();
}

#[test]
fn late_auth_error_from_old_token_is_discarded() {
    let clock = Arc::new(FakeClock::new(t0()));
    let cache = Arc::new(TaskCache::new(clock));
    token_changes_during_refresh(&cache, Err(SourceError::Auth));
    let s = cache.snapshot();
    assert_ne!(
        s.status,
        CacheStatus::AuthRequired,
        "이전 토큰의 401이 상태를 덮어씀"
    );
    assert!(
        cache.should_refresh(),
        "새 토큰을 저장했는데 다시 불러오지 않음"
    );
    assert!(s.needs_refresh);
}

#[test]
fn late_success_from_old_token_does_not_overwrite_lists() {
    let clock = Arc::new(FakeClock::new(t0()));
    let cache = Arc::new(TaskCache::new(clock.clone()));
    // 처음 목록
    let (entered_tx, _entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    release_tx.send(Ok(vec![task("old")])).unwrap();
    let first = GatedSource {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
    };
    cache.refresh(&first);
    assert_eq!(cache.snapshot().today, vec![task("old")]);

    // 5분이 지나 다시 불러오는 도중 토큰이 바뀌고, 이전 토큰의 성공 응답이 늦게 온다.
    clock.set(t0() + Duration::minutes(10));
    token_changes_during_refresh(&cache, Ok(vec![task("from-old-token")]));
    let s = cache.snapshot();
    assert_eq!(
        s.today,
        vec![task("old")],
        "이전 토큰의 늦은 응답이 목록을 덮어씀"
    );
    assert!(cache.should_refresh(), "새 토큰으로 다시 불러와야 함");
}

#[test]
fn late_retryable_error_from_old_token_is_discarded() {
    let clock = Arc::new(FakeClock::new(t0()));
    let cache = Arc::new(TaskCache::new(clock));
    token_changes_during_refresh(&cache, Err(SourceError::Retryable("HTTP 503".into())));
    assert_ne!(cache.snapshot().status, CacheStatus::RetryLater);
    assert!(
        cache.should_refresh(),
        "이전 토큰의 실패가 재시도 대기(60초)를 걸어 버림"
    );
}

#[test]
fn refresh_without_token_change_still_applies_result() {
    // 회귀 방지: 토큰이 바뀌지 않았으면 결과를 그대로 반영한다.
    let clock = Arc::new(FakeClock::new(t0()));
    let cache = Arc::new(TaskCache::new(clock));
    let (entered_tx, _rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    release_tx.send(Err(SourceError::Auth)).unwrap();
    let src = GatedSource {
        entered: Mutex::new(entered_tx),
        release: Mutex::new(release_rx),
    };
    cache.refresh(&src);
    assert_eq!(cache.snapshot().status, CacheStatus::AuthRequired);
    assert!(!cache.should_refresh());
}
