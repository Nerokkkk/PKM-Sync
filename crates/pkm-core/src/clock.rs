//! 시계 추상화. 시간 의존 로직은 `Clock`을 주입받아 결정적으로 테스트한다.
//! (작업 카드 1, SDD 6장)

use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Duration, Utc};

/// 현재 시각(UTC)을 돌려주는 시계.
pub trait Clock: Send + Sync {
    /// 현재 시각(UTC).
    fn now(&self) -> DateTime<Utc>;
}

/// 실제 시스템 시계.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// 테스트용 시계. 지정한 시각을 그대로 돌려주고, `set`/`advance`로만 바뀐다.
pub struct FakeClock {
    now: Mutex<DateTime<Utc>>,
}

impl FakeClock {
    /// `now`를 시작 시각으로 하는 시계를 만든다.
    pub fn new(now: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(now),
        }
    }

    /// 시각을 지정한다.
    pub fn set(&self, now: DateTime<Utc>) {
        *self.lock() = now;
    }

    /// 시각을 `by`만큼 전진시킨다.
    pub fn advance(&self, by: Duration) {
        let mut now = self.lock();
        *now += by;
    }

    /// 다른 스레드가 패닉해 락이 오염돼도 값은 유효하므로 그대로 쓴다.
    fn lock(&self) -> MutexGuard<'_, DateTime<Utc>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.lock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 5, 9, 30, 0).unwrap()
    }

    // 기준 1: FakeClock은 지정한 시각을 그대로 돌려준다.
    #[test]
    fn fake_clock_returns_given_time() {
        let clock = FakeClock::new(t0());
        assert_eq!(clock.now(), t0());
        // 여러 번 읽어도 저절로 흐르지 않는다.
        assert_eq!(clock.now(), t0());
    }

    // 기준 1: set으로 지정한 시각을 그대로 돌려준다.
    #[test]
    fn fake_clock_set_overrides_time() {
        let clock = FakeClock::new(t0());
        let later = Utc.with_ymd_and_hms(2027, 1, 2, 0, 0, 0).unwrap();
        clock.set(later);
        assert_eq!(clock.now(), later);
    }

    // 기준 1: advance는 정확히 그만큼 전진한다.
    #[test]
    fn fake_clock_advance_moves_forward_exactly() {
        let clock = FakeClock::new(t0());
        clock.advance(Duration::seconds(90));
        assert_eq!(clock.now(), t0() + Duration::seconds(90));
        clock.advance(Duration::minutes(30));
        assert_eq!(
            clock.now(),
            t0() + Duration::seconds(90) + Duration::minutes(30)
        );
    }

    // 기준 1: SystemClock은 실제 현재 시각을 돌려준다.
    #[test]
    fn system_clock_returns_current_time() {
        let before = Utc::now();
        let now = SystemClock.now();
        let after = Utc::now();
        assert!(
            before <= now && now <= after,
            "{before} <= {now} <= {after}"
        );
    }

    // 기준 1: 트레이트 객체로 주입할 수 있다 (Send + Sync).
    #[test]
    fn clock_is_object_safe_and_send_sync() {
        fn assert_send_sync<T: Send + Sync + ?Sized>() {}
        assert_send_sync::<dyn Clock>();
        let clock: Box<dyn Clock> = Box::new(FakeClock::new(t0()));
        assert_eq!(clock.now(), t0());
    }
}
