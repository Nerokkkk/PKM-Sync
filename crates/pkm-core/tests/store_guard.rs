//! 작업 카드 2 통합 테스트: 저장소 버전 보호와 잠금 대기 시간 (기준 1~6).
//! 각 테스트는 자기 임시 디렉터리의 DB 파일을 쓴다. 카드 1 테스트는 tests/store.rs.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use pkm_core::store::{Store, SCHEMA_VERSION};
use rusqlite::Connection;
use tempfile::TempDir;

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

/// 스키마 테이블 없이 marker 테이블 1행과 지정한 user_version을 가진 DB를 만든다.
/// 마이그레이션이 돌면 sessions 등이 생기므로 DB가 바뀌었는지 드러난다.
fn make_db_with_version(path: &Path, version: i32) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(&format!(
        "CREATE TABLE marker (v TEXT); INSERT INTO marker VALUES ('keep'); PRAGMA user_version = {version};"
    ))
    .unwrap();
}

/// open 실패 뒤 DB가 그대로인지 확인한다 (user_version, 테이블, 행).
fn assert_db_untouched(path: &Path, version: i32) {
    let conn = Connection::open(path).unwrap();
    assert_eq!(user_version(&conn), version, "user_version이 바뀜");
    let expected: BTreeSet<String> = ["marker".to_string()].into_iter().collect();
    assert_eq!(user_tables(&conn), expected, "테이블이 바뀜");
    let rows: Vec<String> = conn
        .prepare("SELECT v FROM marker")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows, vec!["keep".to_string()], "행이 바뀜");
}

/// open이 오류를 반환하는지 확인하고 오류 메시지를 돌려준다.
fn open_err_message(path: &Path) -> String {
    match Store::open(path) {
        Ok(_) => panic!("지원하지 않는 버전인데 열림"),
        Err(e) => e.to_string(),
    }
}

// ---- 기준 1 ----

#[test]
fn open_rejects_newer_version_and_keeps_db() {
    let (_dir, path) = temp_db();
    let newer = SCHEMA_VERSION + 1;
    make_db_with_version(&path, newer);
    open_err_message(&path);
    assert_db_untouched(&path, newer);
}

#[test]
fn open_rejects_much_newer_version_and_keeps_db() {
    let (_dir, path) = temp_db();
    make_db_with_version(&path, 77);
    open_err_message(&path);
    assert_db_untouched(&path, 77);
}

// ---- 기준 2 ----

#[test]
fn open_rejects_negative_version_and_keeps_db() {
    let (_dir, path) = temp_db();
    make_db_with_version(&path, -3);
    open_err_message(&path);
    assert_db_untouched(&path, -3);
}

// ---- 기준 3 ----

#[test]
fn newer_version_error_names_both_versions() {
    let (_dir, path) = temp_db();
    make_db_with_version(&path, 77);
    let msg = open_err_message(&path);
    assert!(msg.contains("77"), "DB 버전이 메시지에 없음: {msg}");
    assert!(
        msg.contains(&SCHEMA_VERSION.to_string()),
        "지원 버전이 메시지에 없음: {msg}"
    );
}

#[test]
fn negative_version_error_names_both_versions() {
    let (_dir, path) = temp_db();
    make_db_with_version(&path, -3);
    let msg = open_err_message(&path);
    assert!(msg.contains("-3"), "DB 버전이 메시지에 없음: {msg}");
    assert!(
        msg.contains(&SCHEMA_VERSION.to_string()),
        "지원 버전이 메시지에 없음: {msg}"
    );
}

// ---- 기준 4 (카드 1 tests/store.rs 전체 통과와 함께) ----

#[test]
fn open_accepts_new_and_current_version() {
    let (_dir, path) = temp_db();
    // 새 DB (user_version 0)
    {
        let store = Store::open(&path).unwrap();
        assert_eq!(user_version(store.conn()), SCHEMA_VERSION);
    }
    // 현재 버전 DB 다시 열기
    let store = Store::open(&path).unwrap();
    assert_eq!(user_version(store.conn()), SCHEMA_VERSION);
}

// ---- 기준 5 ----

#[test]
fn connection_busy_timeout_is_5000ms() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();
    let ms: i64 = store
        .conn()
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ms, 5000);
}

// ---- 기준 6 ----

#[test]
fn write_waits_for_lock_released_within_timeout() {
    let (_dir, path) = temp_db();
    let store = Store::open(&path).unwrap();

    // 다른 연결이 쓰기 잠금을 잡고 1초 뒤 커밋해 푼다.
    let (locked_tx, locked_rx) = mpsc::channel();
    let holder_path = path.clone();
    let holder = std::thread::spawn(move || {
        let conn = Connection::open(&holder_path).unwrap();
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             INSERT INTO retro_runs (kind, period_start, period_end, generated_at, path)
             VALUES ('weekly', '2026-11-29T00:00:00Z', '2026-12-05T12:50:00Z',
                     '2026-12-05T12:50:00Z', 'a.md');",
        )
        .unwrap();
        locked_tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(1000));
        conn.execute_batch("COMMIT;").unwrap();
    });
    locked_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("잠금 스레드 준비");

    // 잠금이 잡힌 동안 저장소 연결로 쓰기: 대기 후 성공해야 한다 (SQLITE_BUSY 금지).
    let result = store.conn().execute(
        "INSERT INTO retro_runs (kind, period_start, period_end, generated_at, path)
         VALUES ('monthly', '2026-11-01T00:00:00Z', '2026-11-27T12:50:00Z',
                 '2026-11-27T12:50:00Z', 'b.md')",
        [],
    );
    holder.join().unwrap();
    assert!(result.is_ok(), "잠금 대기 중 쓰기 실패: {result:?}");
    let n: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM retro_runs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}
