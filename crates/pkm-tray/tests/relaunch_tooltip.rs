//! 작업 카드 14 보고된 문제 D(2): 프로그램을 끄고 다시 켠 뒤(이전 세션 미확인) 툴팁 작업 시간이 계속 늘어나던 문제의 회귀 테스트.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::TimerEvent;
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::screen::timer_tooltip;
use pkm_tray::timer_worker::{TimerWorker, WorkerRequest};

const WAIT: Duration = Duration::from_secs(5);

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + chrono::Duration::seconds(sec)
}

fn task() -> Task {
    Task {
        id: "A".into(),
        title: "보고서".into(),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

fn open(path: &std::path::Path, now: i64) -> (TimerService, Arc<FakeClock>, Vec<UiRequest>) {
    let clock = Arc::new(FakeClock::new(t(now)));
    let (svc, ui) = TimerService::open(Store::open(path).unwrap(), clock.clone()).unwrap();
    (svc, clock, ui)
}

/// 3분 돌린 뒤 [끝내기]로 끈다. 세션은 확인 대기 복구 대상으로 남는다.
fn run_and_quit(path: &std::path::Path) {
    let (svc, clock, _) = open(path, 0);
    let worker = TimerWorker::spawn(svc);
    worker
        .sender()
        .send(WorkerRequest::Event(TimerEvent::Start(task())))
        .unwrap();
    while !matches!(worker.recv_timeout(WAIT), Some(UiRequest::UpdateStatus(_))) {}
    clock.set(t(180));
    worker.quit();
}

#[test]
fn relaunch_with_unconfirmed_session_shows_idle_and_no_growing_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pkm.db");
    run_and_quit(&path);

    let (svc, clock, startup) = open(&path, 600);
    assert_eq!(
        svc.status(),
        TimerStatus::Idle,
        "이전 세션이 현재 상태로 올라옴"
    );
    assert!(
        startup
            .iter()
            .any(|r| matches!(r, UiRequest::ReviewRecovered(v) if v[0].active_seconds == 180)),
        "이전 세션이 복구 대상으로 남아야 함: {startup:?}"
    );
    let worker = TimerWorker::spawn(svc);
    clock.set(t(900));
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(worker.elapsed_seconds(), 0, "다시 켠 뒤 작업 시간이 늘어남");
    worker.quit();
}

#[test]
fn tooltip_ignores_elapsed_seconds_when_idle() {
    assert_eq!(
        timer_tooltip(&TimerStatus::Idle, 5000),
        timer_tooltip(&TimerStatus::Idle, 0)
    );
}
