//! 설정 파일(`config.toml`) 읽기·쓰기. (작업 카드 9, SDD 9장, TRD 9장, PRD 5-9)
//! 경로는 인자로 받는다. 토큰은 설정 파일에 읽지도 쓰지도 않는다 (`token` 모듈 참고).

use std::fmt;
use std::path::Path;

use chrono::{NaiveTime, Weekday};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct General {
    pub autostart: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hotkeys {
    pub start: String,
    pub pause_resume: String,
    pub stop: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    /// 0 = 사용 안 함.
    pub idle_pause_minutes: u32,
    pub heartbeat_seconds: u32,
    pub pomodoro_enabled: bool,
    pub pomodoro_minutes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picker {
    pub show_overdue: bool,
}

/// 회고 한 종류의 일정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetroSchedule {
    pub enabled: bool,
    /// 월간 `last_weekday_of_month`, 분기 `last_weekday_of_quarter`. 주간은 `None`.
    pub rule: Option<String>,
    pub weekday: Weekday,
    pub time: NaiveTime,
    pub path: String,
    pub title_format: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retro {
    /// 주간 기준 요일.
    pub week_start: Weekday,
    pub weekly: RetroSchedule,
    pub monthly: RetroSchedule,
    pub quarterly: RetroSchedule,
}

/// 전체 설정. 토큰 항목은 없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub general: General,
    pub hotkeys: Hotkeys,
    pub timer: Timer,
    pub picker: Picker,
    pub retro: Retro,
}

impl Default for Config {
    /// SDD 9장의 기본값.
    fn default() -> Self {
        todo!("구현: 개발자")
    }
}

/// 설정 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// 파일 읽기·쓰기 실패.
    Io(String),
    /// TOML 문법 오류.
    Parse(String),
    /// 값이 잘못됨. `field`는 점으로 이은 경로 (예: `retro.weekly.time`).
    Invalid { field: String, message: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

impl std::error::Error for ConfigError {}

/// 설정을 읽는다. 파일이 없으면 기본값, 빠진 항목은 기본값으로 채운다. 파일은 바꾸지 않는다.
pub fn load(_path: &Path) -> Result<Config, ConfigError> {
    todo!("구현: 개발자")
}

/// 설정을 저장한다. 임시 파일에 쓴 뒤 바꿔치기해, 도중에 실패해도 기존 파일이 망가지지 않는다.
pub fn save(_path: &Path, _config: &Config) -> Result<(), ConfigError> {
    todo!("구현: 개발자")
}
