//! 작업 카드 1 통합 테스트: SQLite 저장소 (기준 2~7).
//! 각 테스트는 자기 임시 디렉터리의 DB 파일을 쓰므로 서로 영향을 주지 않는다.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use pkm_core::store::{Store, SCHEMA_VERSION};
use rusqlite::{params, Connection};
use tempfile::TempDir;

const TABLES: [&str; 6] = [
    "active_session",
    "outbox",
    "pauses",
    "retro_runs",
    "retro_sessions",
    "sessions",
];

fn temp_db() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("임시 디렉터리");
    let path = dir.path().join("pkm.db");
    (dir, path)
}

fn user_version(conn: &Connection) -> i32 {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

fn user_tables(conn: &Connection) -> BTreeSet<String> {
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// 세션 1행을 넣고 id를 돌려준다. 열 이름은 SDD 5장.
fn insert_session(conn: &Connection, task_id: &str, status: &str) -> rusqlite::Result<i64> {
    let ended_at: Option<&str> = match status {
        "running" | "paused" => None,
        _ => Some("2026-12-05T01:00:00Z"),
    };
    conn.execute(
        "INSERT INTO sessions (source, task_id, task_title, project_name, planned_minutes,
             due_date, is_recurring, started_at, ended_at, status,
             computed_seconds, confirmed_minutes, completed_task)
         VALUES ('todoist', ?1, '제목', '프로젝트', NULL, NULL, 0,
             '2026-12-05T00:00:00Z', ?2, ?3, 0, 0, 0)",
        params![task_id, ended_at, status],
    )?;
    Ok(conn.last_insert_rowid())
}

fn insert_outbox(conn: &Connection, session_id: i64, request_id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO outbox (session_id, kind, request_id, payload, created_at,
             attempts, next_try_at, last_error)
         VALUES (?1, 'comment', ?2, '{}', '2026-12-05T01:00:00Z', 0,
             '2026-12-05T01:00:00Z', NULL)",
        params![session_id, request_id],
    )
}

fn insert_retro_run(conn: &Connection, kind: &str, period_start: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO retro_runs (kind, period_start, period_end, generated_at, path)
         VALUES (?1, ?2, '2026-12-05T12:50:00Z', '2026-12-05T12:50:00Z', 'x.md')",
        params![kind, period_start],
    )
}

fn insert_retro_session(conn: &Connection, kind: &str, session_id: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO retro_sessions (kind, session_id, period_start)
         VALUES (?1, ?2, '2026-11-29T00:00:00Z')",
        params![kind, session_id],
    )
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

// ---- 기준 2 ----

#[test]
fn open_empty_creates_six_tables_and_version_1() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    let expected: BTreeSet<String> = TABLES.iter().map(|s| s.to_string()).collect();
    assert_eq!(user_tables(store.conn()), expected);
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(user_version(store.conn()), 1);
}

// ---- 기준 3 ----

#[test]
fn connection_uses_wal_and_synchronous_full() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    let mode: String = store
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode.to_lowercase(), "wal");
    let sync: i64 = store
        .conn()
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sync, 2, "synchronous=FULL은 2");
}

// 리뷰 수정: WAL을 켜지 못하면 조용히 넘어가지 않고 오류를 돌려준다.
#[test]
fn open_fails_when_wal_unavailable() {
    // :memory: DB는 journal_mode가 memory로 남아 WAL이 될 수 없다.
    assert!(Store::open(Path::new(":memory:")).is_err());
}

// ---- 기준 4 ----

#[test]
fn second_running_session_rejected() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    insert_session(store.conn(), "t1", "running").unwrap();
    assert!(insert_session(store.conn(), "t2", "running").is_err());
    assert!(insert_session(store.conn(), "t2", "paused").is_err());
    assert_eq!(count(store.conn(), "sessions"), 1);
}

#[test]
fn second_paused_session_rejected() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    insert_session(store.conn(), "t1", "paused").unwrap();
    assert!(insert_session(store.conn(), "t2", "running").is_err());
    assert!(insert_session(store.conn(), "t2", "paused").is_err());
    assert_eq!(count(store.conn(), "sessions"), 1);
}

#[test]
fn finished_sessions_allow_many() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    for status in [
        "confirmed",
        "confirmed",
        "discarded",
        "discarded",
        "auto_closed",
        "auto_closed",
        "confirming",
    ] {
        insert_session(store.conn(), "t1", status).unwrap();
    }
    // 종료된 세션이 여럿 있어도 진행 중 1개는 넣을 수 있다.
    insert_session(store.conn(), "t2", "running").unwrap();
    assert_eq!(count(store.conn(), "sessions"), 8);
}

// ---- 기준 5 ----

#[test]
fn outbox_duplicate_request_id_rejected() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    let sid = insert_session(store.conn(), "t1", "confirmed").unwrap();
    insert_outbox(store.conn(), sid, "11111111-1111-4111-8111-111111111111").unwrap();
    assert!(insert_outbox(store.conn(), sid, "11111111-1111-4111-8111-111111111111").is_err());
    insert_outbox(store.conn(), sid, "22222222-2222-4222-8222-222222222222").unwrap();
    assert_eq!(count(store.conn(), "outbox"), 2);
}

#[test]
fn retro_runs_duplicate_kind_period_rejected() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    insert_retro_run(store.conn(), "weekly", "2026-11-29T00:00:00Z").unwrap();
    assert!(insert_retro_run(store.conn(), "weekly", "2026-11-29T00:00:00Z").is_err());
    // 종류나 시작이 다르면 허용
    insert_retro_run(store.conn(), "monthly", "2026-11-29T00:00:00Z").unwrap();
    insert_retro_run(store.conn(), "weekly", "2026-12-05T12:50:00Z").unwrap();
    assert_eq!(count(store.conn(), "retro_runs"), 3);
}

#[test]
fn retro_sessions_duplicate_kind_session_rejected() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    let s1 = insert_session(store.conn(), "t1", "confirmed").unwrap();
    let s2 = insert_session(store.conn(), "t2", "confirmed").unwrap();
    insert_retro_session(store.conn(), "weekly", s1).unwrap();
    assert!(insert_retro_session(store.conn(), "weekly", s1).is_err());
    // 종류나 세션이 다르면 허용
    insert_retro_session(store.conn(), "monthly", s1).unwrap();
    insert_retro_session(store.conn(), "weekly", s2).unwrap();
    assert_eq!(count(store.conn(), "retro_sessions"), 3);
}

// ---- 기준 6 ----

#[test]
fn reopen_keeps_existing_rows_and_version() {
    let (_dir, path) = temp_db();
    {
        let store = Store::open(&path).unwrap();
        let sid = insert_session(store.conn(), "t1", "confirmed").unwrap();
        insert_outbox(store.conn(), sid, "33333333-3333-4333-8333-333333333333").unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(user_version(store.conn()), 1);
    assert_eq!(count(store.conn(), "sessions"), 1);
    assert_eq!(count(store.conn(), "outbox"), 1);
}

#[test]
fn reopen_v1_does_not_rerun_migration() {
    // user_version=1인 DB를 직접 만들되 스키마 테이블은 두지 않는다.
    // 마이그레이션이 다시 돌면 sessions 등이 생기므로 재실행 여부가 드러난다.
    let (_dir, path) = temp_db();
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE marker (v TEXT); INSERT INTO marker VALUES ('keep'); PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(user_version(store.conn()), 1);
    let tables = user_tables(store.conn());
    assert!(
        !tables.contains("sessions"),
        "마이그레이션이 다시 돌았음: {tables:?}"
    );
    let v: String = store
        .conn()
        .query_row("SELECT v FROM marker", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, "keep");
}

// ---- 기준 7 ----

const CHILD_ENV: &str = "PKM_KILL_CHILD_DB";
const COMMITTED: &str = "PKM_COMMITTED";
const CHILD_TIMEOUT: Duration = Duration::from_secs(30);

/// 자식 프로세스 역할. 직접 실행하지 않는다 (`store_survives_kill_after_confirm`가 띄움).
/// 확정 세션과 outbox 행을 한 트랜잭션으로 커밋하고 표시를 출력한 뒤 죽을 때까지 기다린다.
#[test]
#[ignore = "store_survives_kill_after_confirm의 자식 프로세스용"]
fn kill_child_writer() {
    let Ok(db) = std::env::var(CHILD_ENV) else {
        return;
    };
    let mut store = Store::open(Path::new(&db)).unwrap();
    let tx = store.conn_mut().transaction().unwrap();
    let sid = insert_session(&tx, "t-kill", "confirmed").unwrap();
    insert_outbox(&tx, sid, "44444444-4444-4444-8444-444444444444").unwrap();
    tx.commit().unwrap();
    let mut out = std::io::stdout();
    writeln!(out, "\n{COMMITTED}").unwrap();
    out.flush().unwrap();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[test]
fn store_survives_kill_after_confirm() {
    let (_dir, path) = temp_db();
    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(exe)
        .args([
            "kill_child_writer",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, &path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("자식 프로세스 실행");

    // libtest가 "test kill_child_writer ... "를 줄바꿈 없이 먼저 찍으므로 contains로 찾는다.
    // 자식이 멈춰도 테스트 전체가 걸리지 않게 별도 스레드에서 읽고 제한 시간을 둔다.
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let found = BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains(COMMITTED));
        // 수신 측이 이미 시간 초과로 끝났으면 보낼 곳이 없어도 괜찮다.
        tx.send(found).ok();
    });
    let committed = rx.recv_timeout(CHILD_TIMEOUT).unwrap_or(false);
    // 커밋 직후 강제 종료. 이미 끝난 자식이면 kill이 실패할 수 있어 결과는 committed로 판단한다.
    child.kill().ok();
    child.wait().unwrap();
    assert!(committed, "자식이 제한 시간 안에 커밋 표시를 내지 못함");

    let store = Store::open(&path).unwrap();
    assert_eq!(count(store.conn(), "sessions"), 1);
    assert_eq!(count(store.conn(), "outbox"), 1);
    let status: String = store
        .conn()
        .query_row("SELECT status FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "confirmed");
}
