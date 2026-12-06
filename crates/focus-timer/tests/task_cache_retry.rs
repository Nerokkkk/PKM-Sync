//! 작업 카드 13 추가 테스트: 실패 뒤 팝업 열기 재시도 간격 (설계자 결정).
//! - 재시도 가능·기타 실패 뒤에는 마지막 시도로부터 60초가 넘어야 `should_refresh`가 true.
//! - 401 뒤에는 새 토큰을 저장하기 전(`token_changed`)까지 false.
//!
//! 기존 테스트(`needs_refresh`는 한 번도 성공하지 않았으면 true)는 그대로 두고, 열기 규칙은 `should_refresh`가 맡는다.

use std::sync::Arc;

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
        title: id.into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

/// 오늘 목록 호출 결과를 바꿔 끼울 수 있는 가짜 소스.
struct Source(std::sync::Mutex<SrcResult<Vec<Task>>>);

impl Source {
    fn new(result: SrcResult<Vec<Task>>) -> Self {
        Self(std::sync::Mutex::new(result))
    }
    fn set(&self, result: SrcResult<Vec<Task>>) {
        *self.0.lock().unwrap() = result;
    }
}

impl TaskSource for Source {
    fn today(&self) -> SrcResult<Vec<Task>> {
        self.0.lock().unwrap().clone()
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

fn cache() -> (TaskCache, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::new(t0()));
    (TaskCache::new(clock.clone()), clock)
}

#[test]
fn first_open_should_refresh() {
    let (c, _) = cache();
    assert!(c.should_refresh());
}

#[test]
fn fresh_cache_should_not_refresh() {
    let (c, clock) = cache();
    c.refresh(&Source::new(Ok(vec![task("a")])));
    clock.advance(Duration::seconds(300));
    assert!(!c.should_refresh());
    clock.advance(Duration::seconds(1));
    assert!(c.should_refresh());
}

#[test]
fn retryable_and_other_failures_wait_sixty_seconds() {
    for err in [
        SourceError::Retryable("HTTP 503".into()),
        SourceError::Other("응답 해석 실패".into()),
        SourceError::NotFound,
    ] {
        let (c, clock) = cache();
        let src = Source::new(Err(err.clone()));
        assert!(matches!(c.refresh(&src), RefreshOutcome::Failed(_)));
        assert!(c.snapshot().needs_refresh, "{err:?}: 목록은 여전히 오래됨");
        assert!(
            !c.should_refresh(),
            "{err:?}: 실패 직후에는 다시 부르지 않음"
        );
        clock.advance(Duration::seconds(59));
        assert!(!c.should_refresh(), "{err:?}");
        clock.advance(Duration::seconds(1));
        assert!(!c.should_refresh(), "{err:?}: 정확히 60초는 아직 아님");
        clock.advance(Duration::seconds(1));
        assert!(c.should_refresh(), "{err:?}: 60초가 넘으면 다시 부름");
    }
}

#[test]
fn second_failure_restarts_the_sixty_seconds() {
    let (c, clock) = cache();
    let src = Source::new(Err(SourceError::Retryable("연결 실패".into())));
    c.refresh(&src);
    clock.advance(Duration::seconds(61));
    assert!(c.should_refresh());
    c.refresh(&src);
    assert!(!c.should_refresh(), "두 번째 실패 시각부터 다시 센다");
    clock.advance(Duration::seconds(61));
    assert!(c.should_refresh());
}

#[test]
fn failure_after_success_waits_only_when_stale() {
    let (c, clock) = cache();
    let src = Source::new(Ok(vec![task("keep")]));
    c.refresh(&src);
    clock.advance(Duration::minutes(10));
    src.set(Err(SourceError::Retryable("503".into())));
    c.refresh(&src);
    assert_eq!(c.snapshot().status, CacheStatus::RetryLater);
    assert!(!c.should_refresh());
    clock.advance(Duration::seconds(61));
    assert!(c.should_refresh());
}

#[test]
fn auth_error_blocks_refresh_until_token_changes() {
    let (c, clock) = cache();
    let src = Source::new(Err(SourceError::Auth));
    c.refresh(&src);
    assert_eq!(c.snapshot().status, CacheStatus::AuthRequired);
    assert!(!c.should_refresh());
    clock.advance(Duration::hours(3));
    assert!(
        !c.should_refresh(),
        "시간이 지나도 토큰이 그대로면 부르지 않음"
    );
    c.token_changed();
    assert!(c.should_refresh(), "새 토큰을 저장하면 다시 불러옴");
}

#[test]
fn token_change_reload_keeps_lists_until_success() {
    let (c, _) = cache();
    let src = Source::new(Ok(vec![task("old")]));
    c.refresh(&src);
    src.set(Err(SourceError::Auth));
    c.token_changed();
    assert_eq!(
        c.refresh(&src),
        RefreshOutcome::Failed(CacheStatus::AuthRequired)
    );
    assert_eq!(c.snapshot().today[0].id, "old");
    src.set(Ok(vec![task("new")]));
    c.token_changed();
    assert_eq!(c.refresh(&src), RefreshOutcome::Updated);
    let s = c.snapshot();
    assert_eq!(s.today[0].id, "new");
    assert_eq!(s.status, CacheStatus::Ready);
    assert!(!c.should_refresh());
}
