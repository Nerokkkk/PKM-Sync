//! 할 일 목록 캐시: 선택 팝업이 바로 뜨도록 지금 가진 목록을 즉시 주고, 5분이 지나면 갱신을 알린다.
//! (작업 카드 13, TRD 5장: 메모리 캐시 5분, 캐시로 즉시 띄우고 백그라운드 갱신, 401은 토큰 재입력 안내)
//! 시계와 할 일 소스를 주입받는다. 실제 갱신을 어느 스레드에서 돌릴지는 트레이 쪽이 정한다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Duration, Utc};
use pkm_core::clock::Clock;
use pkm_core::source::{SourceError, Task, TaskSource};

/// 캐시 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheStatus {
    /// 아직 한 번도 불러오지 못함 (처음): "불러오는 중".
    Loading,
    /// 마지막 갱신 성공.
    Ready,
    /// 401: 토큰 재입력 안내가 필요함.
    AuthRequired,
    /// 429·5xx·연결 실패: 나중에 다시 시도.
    RetryLater,
    /// 그 밖의 실패.
    Failed,
}

/// 지금 가진 목록. 갱신을 기다리지 않고 돌려준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub today: Vec<Task>,
    pub overdue: Vec<Task>,
    pub status: CacheStatus,
    /// 처음이거나 마지막 성공 갱신이 5분보다 오래됐으면 true.
    pub needs_refresh: bool,
}

/// `refresh` 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// 새 목록을 받았다.
    Updated,
    /// 갱신이 필요 없었다 (5분 안).
    NotNeeded,
    /// 다른 갱신이 진행 중이라 호출하지 않았다.
    AlreadyRunning,
    /// 실패했다. 이전 목록은 그대로다.
    Failed(CacheStatus),
    /// 갱신하는 동안 토큰이 바뀌어 이전 토큰의 결과(성공·실패 모두)를 버렸다. 캐시는 그대로다.
    Discarded,
}

/// 캐시 안쪽 상태. 목록 둘과 상태는 항상 함께 바뀐다(반쪽 갱신 없음).
struct State {
    today: Vec<Task>,
    overdue: Vec<Task>,
    status: CacheStatus,
    /// 마지막 성공 시각. 실패는 바꾸지 않는다.
    last_success: Option<DateTime<Utc>>,
    /// 마지막 시도(성공·실패) 시각.
    last_attempt: Option<DateTime<Utc>>,
    /// 토큰 세대 번호. `token_changed`마다 올라가며, 갱신 시작과 끝의 세대가 다르면 그 결과를 버린다.
    token_generation: u64,
}

/// 할 일 목록 캐시. 여러 스레드에서 함께 쓸 수 있다.
pub struct TaskCache {
    clock: Arc<dyn Clock>,
    state: Mutex<State>,
    /// 갱신이 진행 중인지. 소스를 부르는 동안 `state` 잠금은 잡지 않아 `snapshot`이 막히지 않는다.
    running: AtomicBool,
}

/// 진행 중 표시를 `refresh`가 끝나거나 패닉으로 빠져나갈 때 내린다.
struct RunningGuard<'a>(&'a AtomicBool);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn status_of(error: &SourceError) -> CacheStatus {
    match error {
        SourceError::Auth => CacheStatus::AuthRequired,
        SourceError::Retryable(_) => CacheStatus::RetryLater,
        SourceError::NotFound | SourceError::Other(_) => CacheStatus::Failed,
    }
}

impl TaskCache {
    /// 갱신 주기.
    pub const MAX_AGE: Duration = Duration::minutes(5);
    /// 재시도할 수 있는 실패 뒤, 팝업을 열 때 다시 부르기까지 기다리는 시간 (`should_refresh`).
    pub const RETRY_AFTER: Duration = Duration::seconds(60);

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            state: Mutex::new(State {
                today: Vec::new(),
                overdue: Vec::new(),
                status: CacheStatus::Loading,
                last_success: None,
                last_attempt: None,
                token_generation: 0,
            }),
            running: AtomicBool::new(false),
        }
    }

    /// 잠금이 오염돼도(다른 스레드 패닉) 값은 항상 한꺼번에 바뀌므로 그대로 쓴다.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_stale(&self, state: &State) -> bool {
        match state.last_success {
            None => true,
            Some(at) => self.clock.now() - at > Self::MAX_AGE,
        }
    }

    /// 지금 가진 목록과 상태. 할 일 소스를 부르지 않는다.
    pub fn snapshot(&self) -> Snapshot {
        let state = self.lock();
        Snapshot {
            today: state.today.clone(),
            overdue: state.overdue.clone(),
            status: state.status.clone(),
            needs_refresh: self.is_stale(&state),
        }
    }

    /// 팝업을 열 때 백그라운드 갱신을 시작해야 하는지. `needs_refresh`에 열기 재시도 규칙을 더한 값이다.
    /// - 401 뒤에는 새 토큰을 저장하기 전(`token_changed`)까지 부르지 않는다.
    /// - 재시도 가능·기타 실패 뒤에는 마지막 시도로부터 60초가 넘어야 다시 부른다(열 때마다 Todoist를 두드리지 않음).
    pub fn should_refresh(&self) -> bool {
        let state = self.lock();
        if !self.is_stale(&state) {
            return false;
        }
        match state.status {
            // 401 뒤에는 `token_changed`가 마지막 시도를 지우기 전까지 막는다.
            CacheStatus::AuthRequired => state.last_attempt.is_none(),
            CacheStatus::RetryLater | CacheStatus::Failed => state
                .last_attempt
                .is_none_or(|at| self.clock.now() - at > Self::RETRY_AFTER),
            CacheStatus::Loading | CacheStatus::Ready => true,
        }
    }

    /// 새 토큰을 저장했을 때 부른다. 목록은 두고 다음 `refresh`가 바로 다시 불러오게 한다.
    pub fn token_changed(&self) {
        let mut state = self.lock();
        state.last_success = None;
        state.last_attempt = None;
        state.token_generation += 1;
    }

    /// 필요하면(처음이거나 5분이 지났으면) 오늘·기한 지난 목록을 새로 불러온다.
    /// 다른 갱신이 진행 중이면 기다리지 않고 `AlreadyRunning`을 돌려준다. 실패해도 이전 목록은 남는다.
    pub fn refresh(&self, source: &dyn TaskSource) -> RefreshOutcome {
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return RefreshOutcome::AlreadyRunning;
        }
        let _running = RunningGuard(&self.running);
        let generation = {
            let state = self.lock();
            if !self.is_stale(&state) {
                return RefreshOutcome::NotNeeded;
            }
            state.token_generation
        };
        // 소스 호출 중에는 잠금을 잡지 않는다. 둘 다 성공했을 때만 한꺼번에 바꾼다.
        let result = source
            .today()
            .and_then(|t| source.overdue().map(|o| (t, o)));
        let now = self.clock.now();
        let mut state = self.lock();
        if state.token_generation != generation {
            // 이전 토큰으로 받은 결과다. 목록·상태·재시도 대기 어느 쪽에도 반영하지 않는다.
            return RefreshOutcome::Discarded;
        }
        state.last_attempt = Some(now);
        match result {
            Ok((today, overdue)) => {
                state.today = today;
                state.overdue = overdue;
                state.status = CacheStatus::Ready;
                state.last_success = Some(now);
                RefreshOutcome::Updated
            }
            Err(error) => {
                let status = status_of(&error);
                state.status = status.clone();
                RefreshOutcome::Failed(status)
            }
        }
    }
}
