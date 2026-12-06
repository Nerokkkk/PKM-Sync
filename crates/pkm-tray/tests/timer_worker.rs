//! 작업 카드 14 테스트 1: 타이머 워커와 명령 채널 (기준 2·3·6·7). 임시 DB와 FakeClock을 쓴다.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeZone, Utc};
use focus_timer::service::{TimerService, TimerStatus, UiRequest};
use focus_timer::state_machine::TimerEvent;
use pkm_core::clock::FakeClock;
use pkm_core::source::{Priority, Task};
use pkm_core::store::Store;
use pkm_tray::timer_worker::{TimerWorker, WorkerGone, WorkerRequest};
use tempfile::TempDir;

const WAIT: Duration = Duration::from_secs(5);

fn t(sec: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2031, 3, 9, 8, 0, 0).unwrap() + chrono::Duration::seconds(sec)
}

fn task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("할 일 {id}"),
        project_id: "p".into(),
        priority: Priority::P2,
        due: None,
        planned_minutes: None,
    }
}

struct Setup {
    dir: TempDir,
    clock: Arc<FakeClock>,
    worker: TimerWorker,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("pkm.db")).unwrap();
    let clock = Arc::new(FakeClock::new(t(0)));
    let (service, _) = TimerService::open(store, clock.clone()).unwrap();
    Setup {
        dir,
        clock,
        worker: TimerWorker::spawn(service),
    }
}

/// UI 요청을 `UpdateStatus`가 나올 때까지 모아 돌려준다.
fn until_status(w: &TimerWorker) -> Vec<UiRequest> {
    let mut got = Vec::new();
    while let Some(r) = w.recv_timeout(WAIT) {
        let done = matches!(r, UiRequest::UpdateStatus(_));
        got.push(r);
        if done {
            return got;
        }
    }
    panic!("UpdateStatus가 오지 않음: {got:?}");
}

fn db_sessions(dir: &TempDir) -> Vec<(String, String)> {
    let store = Store::open(&dir.path().join("pkm.db")).unwrap();
    let mut stmt = store
        .conn()
        .prepare("SELECT task_id, status FROM sessions ORDER BY id")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

// ---- 기준 2·6: 명령 채널로 Start를 보내면 워커가 서비스로 처리하고 DB에 기록 ----

#[test]
fn start_through_channel_records_session_and_reports_status() {
    let s = setup();
    s.worker
        .sender()
        .send(WorkerRequest::Event(TimerEvent::Start(task("A"))))
        .unwrap();
    let ui = until_status(&s.worker);
    assert_eq!(
        ui.last(),
        Some(&UiRequest::UpdateStatus(TimerStatus::Running {
            task_title: "할 일 A".into()
        }))
    );
    assert_eq!(db_sessions(&s.dir), vec![("A".into(), "running".into())]);
    s.worker.quit();
}

// ---- 기준 3: 일시정지·재개·종료가 순서대로 처리됨 ----

#[test]
fn pause_resume_stop_are_processed_in_order() {
    let s = setup();
    let tx = s.worker.sender();
    tx.send(WorkerRequest::Event(TimerEvent::Start(task("A"))))
        .unwrap();
    assert!(matches!(
        until_status(&s.worker).last(),
        Some(UiRequest::UpdateStatus(TimerStatus::Running { .. }))
    ));
    s.clock.set(t(100));
    tx.send(WorkerRequest::Event(TimerEvent::Pause)).unwrap();
    assert!(matches!(
        until_status(&s.worker).last(),
        Some(UiRequest::UpdateStatus(TimerStatus::Paused { .. }))
    ));
    s.clock.set(t(160));
    tx.send(WorkerRequest::Event(TimerEvent::Resume)).unwrap();
    assert!(matches!(
        until_status(&s.worker).last(),
        Some(UiRequest::UpdateStatus(TimerStatus::Running { .. }))
    ));
    s.clock.set(t(1500));
    tx.send(WorkerRequest::Event(TimerEvent::Stop)).unwrap();
    let ui = until_status(&s.worker);
    assert!(
        ui.iter()
            .any(|r| matches!(r, UiRequest::OpenConfirmDialog(req) if req.minutes == 24)),
        "{ui:?}"
    );
    assert_eq!(db_sessions(&s.dir), vec![("A".into(), "confirming".into())]);
    s.worker.quit();
}

#[test]
fn requests_sent_back_to_back_keep_their_order() {
    // 응답을 기다리지 않고 연달아 보내도 받은 순서대로 처리한다.
    let s = setup();
    let tx = s.worker.sender();
    for e in [
        TimerEvent::Start(task("A")),
        TimerEvent::Pause,
        TimerEvent::Resume,
        TimerEvent::Pause,
    ] {
        tx.send(WorkerRequest::Event(e)).unwrap();
    }
    let mut statuses = Vec::new();
    while statuses.len() < 4 {
        match s.worker.recv_timeout(WAIT) {
            Some(UiRequest::UpdateStatus(st)) => statuses.push(st),
            Some(_) => {}
            None => panic!("상태가 다 오지 않음: {statuses:?}"),
        }
    }
    let title = || "할 일 A".to_string();
    assert_eq!(
        statuses,
        vec![
            TimerStatus::Running {
                task_title: title()
            },
            TimerStatus::Paused {
                task_title: title()
            },
            TimerStatus::Running {
                task_title: title()
            },
            TimerStatus::Paused {
                task_title: title()
            },
        ]
    );
    s.worker.quit();
}

// ---- 기준 6: 여러 스레드가 복제한 손잡이로 보내도 워커 하나가 처리 ----

#[test]
fn senders_cloned_to_other_threads_reach_the_same_worker() {
    let s = setup();
    let tx = s.worker.sender();
    let from_ui = tx.clone();
    std::thread::spawn(move || {
        from_ui
            .send(WorkerRequest::Event(TimerEvent::Start(task("A"))))
            .unwrap();
    })
    .join()
    .unwrap();
    until_status(&s.worker);
    // 메인 스레드에서 같은 세션을 일시정지
    s.clock.set(t(50));
    tx.send(WorkerRequest::Event(TimerEvent::Pause)).unwrap();
    assert!(matches!(
        until_status(&s.worker).last(),
        Some(UiRequest::UpdateStatus(TimerStatus::Paused { .. }))
    ));
    assert_eq!(db_sessions(&s.dir), vec![("A".into(), "paused".into())]);
    s.worker.quit();
}

#[test]
fn idle_hotkey_reply_comes_back_through_channel() {
    let s = setup();
    s.worker
        .sender()
        .send(WorkerRequest::Event(TimerEvent::Stop))
        .unwrap();
    let r = s.worker.recv_timeout(WAIT).expect("응답 없음");
    assert!(matches!(r, UiRequest::ShowNotice { .. }), "{r:?}");
    assert_eq!(s.worker.try_recv(), None, "응답이 더 있음");
    s.worker.quit();
}

// ---- 기준 6: 끝내기 ----

#[test]
fn after_quit_senders_report_worker_gone() {
    let s = setup();
    let tx = s.worker.sender();
    s.worker.quit();
    assert_eq!(
        tx.send(WorkerRequest::Event(TimerEvent::Pause)),
        Err(WorkerGone)
    );
}

#[test]
fn try_recv_does_not_block_when_nothing_arrived() {
    let s = setup();
    let started = std::time::Instant::now();
    assert_eq!(s.worker.try_recv(), None);
    assert!(started.elapsed() < Duration::from_millis(500));
    s.worker.quit();
}
