//! 할 일 목록 캐시: 선택 팝업이 바로 뜨도록 지금 가진 목록을 즉시 주고, 5분이 지나면 갱신을 알린다.
//! (작업 카드 13, TRD 5장: 메모리 캐시 5분, 캐시로 즉시 띄우고 백그라운드 갱신, 401은 토큰 재입력 안내)
//! 시계와 할 일 소스를 주입받는다. 실제 갱신을 어느 스레드에서 돌릴지는 트레이 쪽이 정한다.

use std::sync::Arc;

use chrono::Duration;
use pkm_core::clock::Clock;
use pkm_core::source::{Task, TaskSource};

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
}

/// 할 일 목록 캐시. 여러 스레드에서 함께 쓸 수 있다.
pub struct TaskCache {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    clock: Arc<dyn Clock>,
}

impl TaskCache {
    /// 갱신 주기.
    pub const MAX_AGE: Duration = Duration::minutes(5);

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }

    /// 지금 가진 목록과 상태. 할 일 소스를 부르지 않는다.
    pub fn snapshot(&self) -> Snapshot {
        todo!("구현: 개발자")
    }

    /// 필요하면(처음이거나 5분이 지났으면) 오늘·기한 지난 목록을 새로 불러온다.
    /// 다른 갱신이 진행 중이면 기다리지 않고 `AlreadyRunning`을 돌려준다. 실패해도 이전 목록은 남는다.
    pub fn refresh(&self, _source: &dyn TaskSource) -> RefreshOutcome {
        todo!("구현: 개발자")
    }
}
