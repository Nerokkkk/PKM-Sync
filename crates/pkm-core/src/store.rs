//! SQLite 저장소: 연결 설정(WAL, synchronous=FULL)과 스키마 마이그레이션.
//! (작업 카드 1, SDD 5장, TRD 6장)
//! 경로는 인자로 받는다. 실제 위치(%LOCALAPPDATA%) 계산은 이후 카드.

use std::path::Path;

use rusqlite::Connection;

/// 현재 스키마 버전 (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i32 = 1;

/// 열린 저장소.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// `path`의 DB를 열고 연결을 설정한 뒤, 필요하면 마이그레이션한다.
    pub fn open(_path: &Path) -> rusqlite::Result<Self> {
        todo!("구현: 개발자")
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
