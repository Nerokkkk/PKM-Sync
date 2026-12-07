//! 일시정지/재개 단축키 잠금: 한 번 실행되면 그때 뜬 알림이 닫힐 때까지 같은 단축키를 다시 받지 않는다.
//! 닫힘 신호가 오지 않아도 최대 10초 뒤에는 저절로 풀린다. 순수 로직, 시각은 인자로 받는다. (Master 요청, 작업 카드 14)
//! 시작·종료 단축키와 자동 일시정지, 지속 알림의 [재개] 버튼에는 영향이 없다.

use chrono::{DateTime, Duration, Utc};

use crate::hotkey::HotkeyAction;

/// 닫힘 신호가 없을 때 잠금이 저절로 풀리기까지의 최대 시간.
pub const MAX_LOCK: Duration = Duration::seconds(10);

/// 일시정지/재개 단축키 잠금 상태.
#[derive(Debug, Default)]
pub struct PauseHotkeyGate {
    #[allow(dead_code)] // 구현 시 이 줄 제거
    locked_at: Option<DateTime<Utc>>,
}

impl PauseHotkeyGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// 단축키 `action`을 `now`에 처리해도 되면 true.
    /// 일시정지/재개는 잠겨 있지 않으면 통과하고 잠근다. 잠긴 동안에는 false(무시, 알림 없음).
    /// 다른 단축키는 언제나 통과하고 잠금을 바꾸지 않는다.
    pub fn try_pass(&mut self, _action: HotkeyAction, _now: DateTime<Utc>) -> bool {
        todo!("구현: 개발자 (Master 요청: 일시정지/재개 단축키 잠금)")
    }

    /// 잠금 때 뜬 알림이 닫혔다 (사용자 닫기·시간 초과·숨김). 잠금을 푼다.
    pub fn notice_closed(&mut self) {
        todo!("구현: 개발자 (Master 요청: 일시정지/재개 단축키 잠금)")
    }

    /// 지금 잠겨 있는지 (`now` 기준, 10초가 지났으면 풀린 것으로 본다).
    pub fn is_locked(&self, _now: DateTime<Utc>) -> bool {
        todo!("구현: 개발자 (Master 요청: 일시정지/재개 단축키 잠금)")
    }
}
