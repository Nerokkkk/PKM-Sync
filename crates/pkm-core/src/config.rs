//! 설정 파일(`config.toml`) 읽기·쓰기. (작업 카드 9, SDD 9장, TRD 9장, PRD 5-9)
//! 경로는 인자로 받는다. 토큰은 설정 파일에 읽지도 쓰지도 않는다 (`token` 모듈 참고).

use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{NaiveTime, Weekday};
use serde::Serialize;
use toml::{Table, Value};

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
        let time = |h, m| NaiveTime::from_hms_opt(h, m, 0).expect("올바른 시각");
        let schedule = |rule: Option<&str>, weekday, at, title_format: &str| RetroSchedule {
            enabled: true,
            rule: rule.map(str::to_string),
            weekday,
            time: at,
            path: String::new(),
            title_format: title_format.to_string(),
        };
        Self {
            general: General { autostart: true },
            hotkeys: Hotkeys {
                start: "Ctrl+Alt+F".into(),
                pause_resume: "Ctrl+Alt+P".into(),
                stop: "Ctrl+Alt+S".into(),
            },
            timer: Timer {
                idle_pause_minutes: 10,
                heartbeat_seconds: 30,
                pomodoro_enabled: false,
                pomodoro_minutes: 25,
            },
            picker: Picker {
                show_overdue: false,
            },
            retro: Retro {
                week_start: Weekday::Sun,
                weekly: schedule(None, Weekday::Sat, time(21, 50), "{YYYY}-W{WW}"),
                monthly: schedule(
                    Some("last_weekday_of_month"),
                    Weekday::Fri,
                    time(15, 0),
                    "TBD",
                ),
                quarterly: schedule(
                    Some("last_weekday_of_quarter"),
                    Weekday::Fri,
                    time(15, 0),
                    "TBD",
                ),
            },
        }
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
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) | Self::Parse(message) => f.write_str(message),
            Self::Invalid { field, message } => write!(f, "설정 값이 잘못됨 ({field}): {message}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// 설정을 읽는다. 파일이 없으면 기본값, 빠진 항목은 기본값으로 채운다. 파일은 바꾸지 않는다.
/// 모르는 키(토큰 비슷한 항목 포함)는 읽지 않고 무시한다.
/// 오류에는 항목 이름과 줄 번호만 담는다. 문제 줄의 내용은 토큰이 섞여 있을 수 있어 싣지 않는다.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(ConfigError::Io(format!("설정 파일 읽기 실패: {e}"))),
    };
    let table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| ConfigError::Parse(syntax_message(&text, &e)))?;
    from_table(&table)
}

/// "TOML 문법 오류 (줄 N)". 오류 본문은 문제 줄을 인용하므로 쓰지 않는다.
fn syntax_message(text: &str, error: &toml::de::Error) -> String {
    match error.span() {
        Some(span) => {
            // 글자 경계에 기대지 않도록 바이트로 센다.
            let end = span.start.min(text.len());
            let line = text.as_bytes()[..end]
                .iter()
                .filter(|b| **b == b'\n')
                .count()
                + 1;
            format!("설정 파일 문법 오류 (줄 {line})")
        }
        None => "설정 파일 문법 오류".to_string(),
    }
}

fn invalid(field: &str, message: &str) -> ConfigError {
    ConfigError::Invalid {
        field: field.to_string(),
        message: message.to_string(),
    }
}

/// 점으로 이은 경로로 값을 찾는 읽기 도우미. 값 자체는 오류 메시지에 싣지 않는다.
struct Reader<'a> {
    root: &'a Table,
}

impl Reader<'_> {
    fn get(&self, path: &str) -> Result<Option<&Value>, ConfigError> {
        let mut table = self.root;
        let mut walked = String::new();
        let mut parts = path.split('.').peekable();
        while let Some(key) = parts.next() {
            if parts.peek().is_none() {
                return Ok(table.get(key));
            }
            if !walked.is_empty() {
                walked.push('.');
            }
            walked.push_str(key);
            match table.get(key) {
                None => return Ok(None),
                Some(Value::Table(inner)) => table = inner,
                Some(_) => return Err(invalid(&walked, "표(table)여야 함")),
            }
        }
        Ok(None)
    }

    fn bool(&self, path: &str, default: bool) -> Result<bool, ConfigError> {
        match self.get(path)? {
            None => Ok(default),
            Some(Value::Boolean(b)) => Ok(*b),
            Some(_) => Err(invalid(path, "true 또는 false여야 함")),
        }
    }

    fn uint(&self, path: &str, default: u32, min: u32) -> Result<u32, ConfigError> {
        let message = min_message(min);
        match self.get(path)? {
            None => Ok(default),
            Some(Value::Integer(i)) => u32::try_from(*i)
                .ok()
                .filter(|n| *n >= min)
                .ok_or_else(|| invalid(path, &message)),
            Some(_) => Err(invalid(path, &message)),
        }
    }

    fn string(&self, path: &str) -> Result<Option<String>, ConfigError> {
        match self.get(path)? {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(invalid(path, "문자열이어야 함")),
        }
    }

    fn text(&self, path: &str, default: &str) -> Result<String, ConfigError> {
        Ok(self.string(path)?.unwrap_or_else(|| default.to_string()))
    }

    fn weekday(&self, path: &str, default: Weekday) -> Result<Weekday, ConfigError> {
        match self.string(path)? {
            None => Ok(default),
            Some(s) => s.parse().map_err(|_| {
                invalid(
                    path,
                    "요일은 Mon, Tue, Wed, Thu, Fri, Sat, Sun 중 하나여야 함",
                )
            }),
        }
    }

    fn time(&self, path: &str, default: NaiveTime) -> Result<NaiveTime, ConfigError> {
        match self.string(path)? {
            None => Ok(default),
            Some(s) => NaiveTime::parse_from_str(&s, TIME_FORMAT)
                .map_err(|_| invalid(path, "시각은 00:00부터 23:59까지 HH:MM 형식이어야 함")),
        }
    }
}

const TIME_FORMAT: &str = "%H:%M";

/// 0이면 동작하지 않는 항목의 최솟값. `load`와 `save`가 같은 값을 쓴다.
const HEARTBEAT_MIN: u32 = 1;
const POMODORO_MIN: u32 = 1;

fn min_message(min: u32) -> String {
    format!("{min} 이상의 정수여야 함")
}

/// `load`가 거부하는 값을 `save`도 거부한다. 저장한 파일은 항상 다시 읽힌다.
fn validate(config: &Config) -> Result<(), ConfigError> {
    let checks = [
        (
            "timer.heartbeat_seconds",
            config.timer.heartbeat_seconds,
            HEARTBEAT_MIN,
        ),
        (
            "timer.pomodoro_minutes",
            config.timer.pomodoro_minutes,
            POMODORO_MIN,
        ),
    ];
    for (field, value, min) in checks {
        if value < min {
            return Err(invalid(field, &min_message(min)));
        }
    }
    Ok(())
}

fn from_table(table: &Table) -> Result<Config, ConfigError> {
    let d = Config::default();
    let r = Reader { root: table };
    Ok(Config {
        general: General {
            autostart: r.bool("general.autostart", d.general.autostart)?,
        },
        hotkeys: Hotkeys {
            start: r.text("hotkeys.start", &d.hotkeys.start)?,
            pause_resume: r.text("hotkeys.pause_resume", &d.hotkeys.pause_resume)?,
            stop: r.text("hotkeys.stop", &d.hotkeys.stop)?,
        },
        timer: Timer {
            idle_pause_minutes: r.uint(
                "timer.idle_pause_minutes",
                d.timer.idle_pause_minutes,
                0,
            )?,
            heartbeat_seconds: r.uint(
                "timer.heartbeat_seconds",
                d.timer.heartbeat_seconds,
                HEARTBEAT_MIN,
            )?,
            pomodoro_enabled: r.bool("timer.pomodoro_enabled", d.timer.pomodoro_enabled)?,
            pomodoro_minutes: r.uint(
                "timer.pomodoro_minutes",
                d.timer.pomodoro_minutes,
                POMODORO_MIN,
            )?,
        },
        picker: Picker {
            show_overdue: r.bool("picker.show_overdue", d.picker.show_overdue)?,
        },
        retro: Retro {
            week_start: r.weekday("retro.week_start", d.retro.week_start)?,
            weekly: schedule(&r, "retro.weekly", &d.retro.weekly)?,
            monthly: schedule(&r, "retro.monthly", &d.retro.monthly)?,
            quarterly: schedule(&r, "retro.quarterly", &d.retro.quarterly)?,
        },
    })
}

/// 회고 한 종류의 일정을 읽는다. 기본값에 `rule`이 없는 주간은 파일의 `rule`을 읽지 않는다.
fn schedule(r: &Reader, prefix: &str, d: &RetroSchedule) -> Result<RetroSchedule, ConfigError> {
    let key = |name: &str| format!("{prefix}.{name}");
    let rule = match &d.rule {
        Some(default) => Some(r.text(&key("rule"), default)?),
        None => None,
    };
    Ok(RetroSchedule {
        enabled: r.bool(&key("enabled"), d.enabled)?,
        rule,
        weekday: r.weekday(&key("weekday"), d.weekday)?,
        time: r.time(&key("time"), d.time)?,
        path: r.text(&key("path"), &d.path)?,
        title_format: r.text(&key("title_format"), &d.title_format)?,
    })
}

/// 설정을 저장한다. 임시 파일에 쓴 뒤 바꿔치기해, 도중에 실패해도 기존 파일이 망가지지 않는다.
/// 저장하는 항목은 `Config`에 있는 것뿐이라 토큰은 파일에 들어갈 수 없다.
pub fn save(path: &Path, config: &Config) -> Result<(), ConfigError> {
    validate(config)?;
    let text = toml::to_string(&FileConfig::from(config))
        .map_err(|_| ConfigError::Io("설정 직렬화 실패".to_string()))?;
    let io = |what: &str| {
        let what = what.to_string();
        move |e: std::io::Error| ConfigError::Io(format!("{what}: {e}"))
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(io("설정 폴더 만들기 실패"))?;
    }
    // 호출마다 고유한 임시 파일이라 동시에 저장해도 서로의 임시 파일을 건드리지 않는다.
    let temp = temp_path(path);
    let written = write_synced(&temp, text.as_bytes()).map_err(io("임시 파일 쓰기 실패"));
    let result = written.and_then(|()| fs::rename(&temp, path).map_err(io("설정 파일 교체 실패")));
    if result.is_err() {
        // 실패해도 자기 임시 파일만 지운다. 기존 설정 파일은 건드리지 않았다.
        let _ = fs::remove_file(&temp);
    }
    result
}

/// 임시 파일 이름: 파일명, 프로세스 id, 프로세스 안의 호출 번호. 호출마다 다르다.
fn temp_path(path: &Path) -> PathBuf {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let name = path
        .file_name()
        .map_or_else(|| "config".into(), |n| n.to_string_lossy().into_owned());
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}.{call}.tmp", std::process::id()))
}

/// 새 파일로만 연다(`create_new`). 이미 있으면 다른 저장의 임시 파일이므로 덮어쓰지 않고 오류.
fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// 파일에 쓰는 모양 (SDD 9장 구조). 필드 순서가 파일의 항목 순서다.
#[derive(Serialize)]
struct FileConfig {
    general: FileGeneral,
    hotkeys: FileHotkeys,
    timer: FileTimer,
    picker: FilePicker,
    retro: FileRetro,
}

#[derive(Serialize)]
struct FileGeneral {
    autostart: bool,
}

#[derive(Serialize)]
struct FileHotkeys {
    start: String,
    pause_resume: String,
    stop: String,
}

#[derive(Serialize)]
struct FileTimer {
    idle_pause_minutes: u32,
    heartbeat_seconds: u32,
    pomodoro_enabled: bool,
    pomodoro_minutes: u32,
}

#[derive(Serialize)]
struct FilePicker {
    show_overdue: bool,
}

#[derive(Serialize)]
struct FileRetro {
    week_start: String,
    weekly: FileSchedule,
    monthly: FileSchedule,
    quarterly: FileSchedule,
}

#[derive(Serialize)]
struct FileSchedule {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    weekday: String,
    time: String,
    path: String,
    title_format: String,
}

impl From<&Config> for FileConfig {
    fn from(c: &Config) -> Self {
        let schedule = |s: &RetroSchedule| FileSchedule {
            enabled: s.enabled,
            rule: s.rule.clone(),
            weekday: s.weekday.to_string(),
            time: s.time.format(TIME_FORMAT).to_string(),
            path: s.path.clone(),
            title_format: s.title_format.clone(),
        };
        Self {
            general: FileGeneral {
                autostart: c.general.autostart,
            },
            hotkeys: FileHotkeys {
                start: c.hotkeys.start.clone(),
                pause_resume: c.hotkeys.pause_resume.clone(),
                stop: c.hotkeys.stop.clone(),
            },
            timer: FileTimer {
                idle_pause_minutes: c.timer.idle_pause_minutes,
                heartbeat_seconds: c.timer.heartbeat_seconds,
                pomodoro_enabled: c.timer.pomodoro_enabled,
                pomodoro_minutes: c.timer.pomodoro_minutes,
            },
            picker: FilePicker {
                show_overdue: c.picker.show_overdue,
            },
            retro: FileRetro {
                week_start: c.retro.week_start.to_string(),
                weekly: schedule(&c.retro.weekly),
                monthly: schedule(&c.retro.monthly),
                quarterly: schedule(&c.retro.quarterly),
            },
        }
    }
}
