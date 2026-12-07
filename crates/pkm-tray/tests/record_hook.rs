//! 작업 카드 17 연결: 확인 팝업의 [기록]이 성공한 뒤에만 전송 신호를 낸다 (버리기·취소에는 내지 않는다).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use focus_timer::service::{TimerService, UiRequest};
use focus_timer::state_machine::TimerEvent;
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::timer_worker::{TimerWorker, WorkerRequest};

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

/// 이벤트를 보내고 상태 갱신이 돌아올 때까지 기다린다.
fn step(worker: &TimerWorker, event: TimerEvent) {
    worker.sender().send(WorkerRequest::Event(event)).unwrap();
    while !matches!(
        worker.recv_timeout(Duration::from_secs(5)),
        Some(UiRequest::UpdateStatus(_))
    ) {}
}

#[test]
fn recorded_hook_runs_only_after_successful_confirm() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("pkm.db")).unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (service, _) = TimerService::open(store, clock.clone()).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let hook = count.clone();
    let worker = TimerWorker::spawn_with_hooks(
        service,
        || {},
        move || {
            hook.fetch_add(1, Ordering::SeqCst);
        },
    );

    step(&worker, TimerEvent::Start(task()));
    clock.set(t(120));
    step(&worker, TimerEvent::Stop);
    step(&worker, TimerEvent::Cancel);
    clock.set(t(240));
    step(&worker, TimerEvent::Stop);
    step(&worker, TimerEvent::Discard);
    assert_eq!(count.load(Ordering::SeqCst), 0, "취소·버리기에 신호를 냄");

    step(&worker, TimerEvent::Start(task()));
    clock.set(t(480));
    step(&worker, TimerEvent::Stop);
    step(
        &worker,
        TimerEvent::Confirm {
            minutes: 4,
            complete: false,
        },
    );
    worker.quit();
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
