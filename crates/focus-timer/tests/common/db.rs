//! 세션 기록 저장 테스트 도우미: 임시 DB, 전이+반영, 행 읽기. (작업 카드 7)

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use focus_timer::persist::apply;
use focus_timer::state_machine::{transition, Session, State, TimerEvent};
use pkm_core::source::{Due, Priority, Task};
use pkm_core::store::Store;
use tempfile::TempDir;

use super::t;

pub struct Db {
    pub _dir: TempDir,
    pub path: PathBuf,
    pub store: Store,
}

pub fn db() -> Db {
    let dir = tempfile::tempdir().expect("임시 디렉터리");
    let path = dir.path().join("pkm.db");
    let store = Store::open(&path).unwrap();
    Db {
        _dir: dir,
        path,
        store,
    }
}

/// DB에 저장되는 필드를 모두 채운 할 일 (반복, 회차 날짜, 계획 25분).
pub fn stored_task(id: &str) -> Task {
    Task {
        id: id.into(),
        title: format!("할 일 {id}"),
        project_id: format!("proj-{id}"),
        priority: Priority::P2,
        due: Some(Due {
            date: NaiveDate::from_ymd_opt(2031, 3, 9).unwrap(),
            time: None,
            is_recurring: true,
        }),
        planned_minutes: Some(25),
    }
}

/// 전이 후 효과를 반영하고 새 상태를 돌려준다. 반영 실패는 패닉.
pub fn step(d: &mut Db, s: &State, e: TimerEvent, at: i64) -> State {
    let (next, fx) = transition(s, e, t(at));
    apply(&mut d.store, &fx, t(at)).unwrap_or_else(|err| panic!("반영 실패: {err} / {fx:?}"));
    next
}

/// 여러 단계를 Idle부터 반영한 최종 상태.
pub fn steps(d: &mut Db, list: Vec<(TimerEvent, i64)>) -> State {
    list.into_iter()
        .fold(State::Idle, |s, (e, at)| step(d, &s, e, at))
}

pub fn time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .unwrap_or_else(|e| panic!("RFC 3339 시각이 아님: {s} ({e})"))
        .with_timezone(&Utc)
}

#[derive(Debug)]
pub struct SessionRow {
    pub id: i64,
    pub task_id: String,
    pub task_title: String,
    pub project_name: String,
    pub planned_minutes: Option<i64>,
    pub due_date: Option<String>,
    pub is_recurring: i64,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub status: String,
    pub computed_seconds: i64,
    pub confirmed_minutes: i64,
    pub completed_task: i64,
}

pub fn sessions(store: &Store) -> Vec<SessionRow> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT id, task_id, task_title, project_name, planned_minutes, due_date, is_recurring,
                    started_at, ended_at, status, computed_seconds, confirmed_minutes, completed_task
             FROM sessions ORDER BY id",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok(SessionRow {
                id: r.get(0)?,
                task_id: r.get(1)?,
                task_title: r.get(2)?,
                project_name: r.get(3)?,
                planned_minutes: r.get(4)?,
                due_date: r.get(5)?,
                is_recurring: r.get(6)?,
                started_at: r.get(7)?,
                ended_at: r.get(8)?,
                status: r.get(9)?,
                computed_seconds: r.get(10)?,
                confirmed_minutes: r.get(11)?,
                completed_task: r.get(12)?,
            })
        })
        .unwrap();
    rows.map(Result::unwrap).collect()
}

pub fn only_session(store: &Store) -> SessionRow {
    let mut all = sessions(store);
    assert_eq!(all.len(), 1, "세션 행 수: {all:?}");
    all.remove(0)
}

#[derive(Debug, PartialEq, Eq)]
pub struct PauseRow {
    pub session_id: i64,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub reason: String,
}

pub fn pauses(store: &Store) -> Vec<PauseRow> {
    let mut stmt = store
        .conn()
        .prepare("SELECT session_id, started_at, ended_at, reason FROM pauses ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .unwrap();
    rows.map(|r| {
        let (session_id, s, e, reason) = r.unwrap();
        PauseRow {
            session_id,
            started_at: time(&s),
            ended_at: e.as_deref().map(time),
            reason,
        }
    })
    .collect()
}

/// `active_session`의 (세션 id, 하트비트). 행이 없으면 None.
pub fn active(store: &Store) -> Option<(i64, DateTime<Utc>)> {
    store
        .conn()
        .query_row(
            "SELECT session_id, last_heartbeat FROM active_session",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .ok()
        .map(|(id, hb)| (id, time(&hb)))
}

#[derive(Debug)]
pub struct OutboxRow {
    pub session_id: i64,
    pub kind: String,
    pub payload: String,
    pub created_at: DateTime<Utc>,
    pub attempts: i64,
}

pub fn outbox(store: &Store) -> Vec<OutboxRow> {
    let mut stmt = store
        .conn()
        .prepare("SELECT session_id, kind, payload, created_at, attempts FROM outbox ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })
        .unwrap();
    rows.map(|r| {
        let (session_id, kind, payload, c, attempts) = r.unwrap();
        OutboxRow {
            session_id,
            kind,
            payload,
            created_at: time(&c),
            attempts,
        }
    })
    .collect()
}

/// DB에 저장되는 값만 비교한다. 중요도(priority)와 예정 시각(due.time)은
/// sessions 테이블에 열이 없어 비교에서 뺀다 (설계자 확인 필요 항목).
/// `last_resume`은 진행 중(Running·Paused)일 때만 비교한다. 마감된 세션에서는 이후 동작에 쓰이지 않는다.
pub fn assert_same_session(loaded: &Session, memory: &Session, active: bool) {
    let (l, m) = (&loaded.task, &memory.task);
    assert_eq!(l.id, m.id);
    assert_eq!(l.title, m.title);
    assert_eq!(l.project_id, m.project_id);
    assert_eq!(l.planned_minutes, m.planned_minutes);
    assert_eq!(
        l.due.as_ref().map(|d| (d.date, d.is_recurring)),
        m.due.as_ref().map(|d| (d.date, d.is_recurring))
    );
    assert_eq!(loaded.started_at, memory.started_at);
    assert_eq!(loaded.pauses, memory.pauses);
    if active {
        assert_eq!(loaded.last_resume, memory.last_resume);
    }
}

/// 상태 종류와 DB에 저장되는 값이 같은지 본다.
pub fn assert_same_state(loaded: &State, memory: &State) {
    match (loaded, memory) {
        (State::Idle, State::Idle) => {}
        (State::Running(l), State::Running(m)) | (State::Paused(l), State::Paused(m)) => {
            assert_same_session(l, m, true)
        }
        (State::Confirming(l), State::Confirming(m)) => {
            assert_same_session(&l.session, &m.session, false);
            assert_eq!(l.ended_at, m.ended_at);
            assert_eq!(l.active_seconds, m.active_seconds);
            assert_eq!(l.minutes, m.minutes);
        }
        (
            State::Closed {
                session: ls,
                ended_at: le,
            },
            State::Closed {
                session: ms,
                ended_at: me,
            },
        ) => {
            assert_same_session(ls, ms, false);
            assert_eq!(le, me);
        }
        _ => panic!("상태 종류가 다름\n읽음: {loaded:?}\n메모리: {memory:?}"),
    }
}
