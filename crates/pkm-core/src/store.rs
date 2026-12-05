//! SQLite 저장소: 연결 설정(WAL, synchronous=FULL)과 스키마 마이그레이션.
//! (작업 카드 1, SDD 5장, TRD 6장)
//! 경로는 인자로 받는다. 실제 위치(%LOCALAPPDATA%) 계산은 이후 카드.

use std::path::Path;

use rusqlite::{Connection, TransactionBehavior};

/// 현재 스키마 버전 (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i32 = 1;

const SCHEMA_V1: &str = include_str!("schema_v1.sql");

/// 열린 저장소.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// `path`의 DB를 열고 연결을 설정한 뒤, 필요하면 마이그레이션한다.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let mut conn = Connection::open(path)?;
        configure(&conn)?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// 내부 연결. 테스트와 이후 카드의 저장 연산이 쓴다.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// 쓰기용 연결 (트랜잭션 시작 등).
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

/// 연결 설정: WAL, `synchronous=FULL`, 외래 키 검사.
/// `synchronous=NORMAL`은 정전 때 마지막 체크포인트 뒤 커밋이 되돌려질 수 있어 쓰지 않는다 (TRD 6장).
fn configure(conn: &Connection) -> rusqlite::Result<()> {
    // 파일 시스템이 WAL을 지원하지 않거나 :memory: 이면 다른 모드로 남는다. 그대로 쓰면
    // 내구성 전제가 깨지므로 돌려받은 모드를 확인해 오류로 알린다.
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
            Some(format!("WAL 모드를 켜지 못했습니다 (journal_mode={mode})")),
        ));
    }
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

/// `user_version`이 현재 버전보다 낮으면 스키마를 만든다. 버전 확인과 생성은 한 트랜잭션이다.
fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    // IMMEDIATE: 두 프로세스가 동시에 열어도 마이그레이션이 한 번만 돈다.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version < 1 {
        tx.execute_batch(SCHEMA_V1)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    tx.commit()
}
