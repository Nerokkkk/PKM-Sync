//! 일시정지/재개 단축키 잠금: 한 번 실행되면 그때 뜬 알림이 닫힐 때까지 같은 단축키를 다시 받지 않는다.
//! 닫힘 신호가 오지 않아도 최대 10초 뒤에는 저절로 풀린다. 순수 로직, 시각은 인자로 받는다. (Master 요청, 작업 카드 14)
//! 시작·종료 단축키와 자동 일시정지, 지속 알림의 [재개] 버튼에는 영향이 없다.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};

use crate::hotkey::HotkeyAction;

/// 닫힘 신호가 없을 때 잠금이 저절로 풀리기까지의 최대 시간.
pub const MAX_LOCK: Duration = Duration::seconds(10);

/// 일시정지/재개 단축키 잠금 상태.
#[derive(Debug, Default)]
pub struct PauseHotkeyGate {
    locked_at: Option<DateTime<Utc>>,
}

impl PauseHotkeyGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// 단축키 `action`을 `now`에 처리해도 되면 true.
    /// 일시정지/재개는 잠겨 있지 않으면 통과하고 잠근다. 잠긴 동안에는 false(무시, 알림 없음).
    /// 다른 단축키는 언제나 통과하고 잠금을 바꾸지 않는다.
    pub fn try_pass(&mut self, action: HotkeyAction, now: DateTime<Utc>) -> bool {
        if action != HotkeyAction::PauseResume {
            return true;
        }
        if self.is_locked(now) {
            return false;
        }
        self.locked_at = Some(now);
        true
    }

    /// 잠금 때 뜬 알림이 닫혔다 (사용자 닫기·시간 초과·숨김). 잠금을 푼다.
    pub fn notice_closed(&mut self) {
        self.locked_at = None;
    }

    /// 지금 잠겨 있는지 (`now` 기준, 10초가 지났으면 풀린 것으로 본다).
    pub fn is_locked(&self, now: DateTime<Utc>) -> bool {
        // 시계가 뒤로 밀렸으면 풀린 것으로 본다 (잠긴 채 남지 않게).
        self.locked_at
            .is_some_and(|at| now >= at && now - at < MAX_LOCK)
    }
}

/// 알림 하나에 붙이는 번호표. 그 알림이 닫히면 `close`를 부른다. 다른 스레드(토스트 이벤트, UI)에서 불러도 된다.
#[derive(Debug, Clone)]
pub struct NoticeTag {
    seq: u64,
    closed: Arc<AtomicU64>,
}

impl NoticeTag {
    pub fn close(&self) {
        self.closed.fetch_max(self.seq, Ordering::SeqCst);
    }
}

impl PartialEq for NoticeTag {
    fn eq(&self, other: &Self) -> bool {
        self.seq == other.seq && Arc::ptr_eq(&self.closed, &other.closed)
    }
}

impl Eq for NoticeTag {}

/// 게이트와 번호표를 묶은 것: 마지막으로 통과한 누름의 알림이 닫힐 때만 풀린다.
#[derive(Debug, Default)]
pub struct TrackedPauseGate {
    gate: PauseHotkeyGate,
    /// 마지막으로 통과한 누름의 번호.
    seq: u64,
    /// 닫힌 알림 번호 중 가장 큰 것.
    closed: Arc<AtomicU64>,
}

impl TrackedPauseGate {
    /// 일시정지/재개 단축키를 `now`에 처리해도 되면 true.
    pub fn press(&mut self, now: DateTime<Utc>) -> bool {
        if self.closed.load(Ordering::SeqCst) == self.seq {
            self.gate.notice_closed();
        }
        let pass = self.gate.try_pass(HotkeyAction::PauseResume, now);
        if pass {
            self.seq += 1;
        }
        pass
    }

    /// 마지막으로 통과한 누름의 알림에 붙일 번호표.
    pub fn tag(&self) -> NoticeTag {
        NoticeTag {
            seq: self.seq,
            closed: self.closed.clone(),
        }
    }
}
