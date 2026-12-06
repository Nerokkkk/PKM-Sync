//! 알림 반복 제한: 같은 문구의 알림은 일정 시간(기본 5초)에 한 번만 띄운다. 순수 로직. (Master 요청 C, 작업 카드 14)
//! 시각은 인자로 받는다.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};

/// 같은 알림을 다시 띄우기까지의 최소 간격.
pub const DEFAULT_WINDOW: Duration = Duration::seconds(5);

/// 알림 문구별로 마지막으로 띄운 시각을 기억한다.
pub struct NoticeThrottle {
    window: Duration,
    /// 문구별로 마지막에 띄운 시각. 막힌 요청은 기록하지 않아 창이 늘어나지 않는다.
    shown: HashMap<String, DateTime<Utc>>,
}

impl NoticeThrottle {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            shown: HashMap::new(),
        }
    }

    /// `text` 알림을 `now`에 띄워도 되면 true를 돌려주고 띄운 것으로 기록한다.
    /// 마지막으로 띄운 뒤 `window`가 지나지 않은 같은 문구는 false. 다른 문구는 막지 않는다.
    pub fn allow(&mut self, text: &str, now: DateTime<Utc>) -> bool {
        // 창이 지난 기록은 더 쓸모없으므로 지워 맵이 커지지 않게 한다.
        let window = self.window;
        // 시계가 뒤로 밀려 `last`가 지금보다 앞서면 막지 않고 지운다.
        self.shown
            .retain(|_, last| now >= *last && now - *last < window);
        if self.shown.contains_key(text) {
            return false;
        }
        self.shown.insert(text.to_string(), now);
        true
    }
}
