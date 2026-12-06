//! 알림 반복 제한: 같은 문구의 알림은 일정 시간(기본 5초)에 한 번만 띄운다. 순수 로직. (Master 요청 C, 작업 카드 14)
//! 시각은 인자로 받는다.

use chrono::{DateTime, Duration, Utc};

/// 같은 알림을 다시 띄우기까지의 최소 간격.
pub const DEFAULT_WINDOW: Duration = Duration::seconds(5);

/// 알림 문구별로 마지막으로 띄운 시각을 기억한다.
pub struct NoticeThrottle {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    window: Duration,
}

impl NoticeThrottle {
    pub fn new(window: Duration) -> Self {
        Self { window }
    }

    /// `text` 알림을 `now`에 띄워도 되면 true를 돌려주고 띄운 것으로 기록한다.
    /// 마지막으로 띄운 뒤 `window`가 지나지 않은 같은 문구는 false. 다른 문구는 막지 않는다.
    pub fn allow(&mut self, _text: &str, _now: DateTime<Utc>) -> bool {
        todo!("구현: 개발자 (Master 요청 C)")
    }
}
