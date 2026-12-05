//! 작업 카드 9 테스트 1: 설정 파일 읽기·쓰기 (기준 1~5, 7의 설정 부분). 임시 디렉터리를 쓴다.

use std::fs;
use std::path::PathBuf;

use chrono::{NaiveTime, Weekday};
use pkm_core::config::{load, save, Config, ConfigError};
use tempfile::TempDir;

const FAKE_TOKEN: &str = "fake0token0SECRET0abc123";

fn temp_path() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("임시 디렉터리");
    let path = dir.path().join("config.toml");
    (dir, path)
}

fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

fn invalid_field(err: ConfigError) -> String {
    match err {
        ConfigError::Invalid { field, .. } => field,
        other => panic!("Invalid가 아님: {other:?}"),
    }
}

// ---- 기준 1: 기본값 (SDD 9장) ----

#[test]
fn default_matches_sdd() {
    let c = Config::default();
    assert!(c.general.autostart);
    // 기본 단축키 (Master 결정, 작업 카드 11): Ctrl+Alt+P가 다른 프로그램과 충돌해 바꿈
    assert_eq!(c.hotkeys.start, "Ctrl+Alt+`");
    assert_eq!(c.hotkeys.pause_resume, "Ctrl+Alt+1");
    assert_eq!(c.hotkeys.stop, "Ctrl+Alt+2");
    assert_eq!(c.timer.idle_pause_minutes, 10);
    assert_eq!(c.timer.heartbeat_seconds, 30);
    assert!(!c.timer.pomodoro_enabled);
    assert_eq!(c.timer.pomodoro_minutes, 25);
    assert!(!c.picker.show_overdue);
    assert_eq!(c.retro.week_start, Weekday::Sun);

    let w = &c.retro.weekly;
    assert!(w.enabled);
    assert_eq!(w.rule, None);
    assert_eq!(w.weekday, Weekday::Sat);
    assert_eq!(w.time, hm(21, 50));
    assert_eq!(w.path, "");
    assert_eq!(w.title_format, "{YYYY}-W{WW}");

    let m = &c.retro.monthly;
    assert!(m.enabled);
    assert_eq!(m.rule.as_deref(), Some("last_weekday_of_month"));
    assert_eq!(m.weekday, Weekday::Fri);
    assert_eq!(m.time, hm(15, 0));
    assert_eq!(m.path, "");
    assert_eq!(m.title_format, "TBD");

    let q = &c.retro.quarterly;
    assert!(q.enabled);
    assert_eq!(q.rule.as_deref(), Some("last_weekday_of_quarter"));
    assert_eq!(q.weekday, Weekday::Fri);
    assert_eq!(q.time, hm(15, 0));
    assert_eq!(q.title_format, "TBD");
}

#[test]
fn missing_file_loads_defaults() {
    let (_dir, path) = temp_path();
    assert_eq!(load(&path).unwrap(), Config::default());
}

#[test]
fn empty_file_loads_defaults() {
    let (_dir, path) = temp_path();
    fs::write(&path, "").unwrap();
    assert_eq!(load(&path).unwrap(), Config::default());
}

// ---- 기준 2: 일부 항목만 있으면 나머지는 기본값 ----

#[test]
fn partial_file_fills_defaults() {
    let (_dir, path) = temp_path();
    fs::write(
        &path,
        "[timer]\nidle_pause_minutes = 0\n\n[retro.weekly]\ntime = \"20:00\"\nweekday = \"Fri\"\n",
    )
    .unwrap();
    let c = load(&path).unwrap();
    let mut expected = Config::default();
    expected.timer.idle_pause_minutes = 0;
    expected.retro.weekly.time = hm(20, 0);
    expected.retro.weekly.weekday = Weekday::Fri;
    assert_eq!(c, expected);
}

// ---- 기준 3: 잘못된 값은 항목을 담은 오류, 파일은 그대로 ----

#[test]
fn invalid_values_name_the_field_and_leave_file_untouched() {
    let cases = [
        ("[retro.weekly]\ntime = \"25:00\"\n", "retro.weekly.time"),
        (
            "[retro.monthly]\nweekday = \"Xyz\"\n",
            "retro.monthly.weekday",
        ),
        ("[retro]\nweek_start = \"Xyz\"\n", "retro.week_start"),
        (
            "[timer]\nidle_pause_minutes = -5\n",
            "timer.idle_pause_minutes",
        ),
    ];
    for (text, field) in cases {
        let (_dir, path) = temp_path();
        fs::write(&path, text).unwrap();
        let err = load(&path).unwrap_err();
        assert_eq!(invalid_field(err), field, "파일: {text}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "파일이 바뀜");
    }
}

#[test]
fn broken_toml_is_parse_error_and_file_untouched() {
    let (_dir, path) = temp_path();
    let text = "[timer\nidle_pause_minutes = 10\n";
    fs::write(&path, text).unwrap();
    assert!(matches!(load(&path), Err(ConfigError::Parse(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

// ---- 기준 4: 저장 후 다시 읽으면 같음, 임시 파일 후 바꿔치기 ----

fn changed_config() -> Config {
    let mut c = Config::default();
    c.general.autostart = false;
    c.hotkeys.start = "Ctrl+Shift+F".into();
    c.timer.idle_pause_minutes = 15;
    c.timer.pomodoro_enabled = true;
    c.timer.pomodoro_minutes = 50;
    c.picker.show_overdue = true;
    c.retro.week_start = Weekday::Mon;
    c.retro.weekly.time = hm(9, 5);
    c.retro.weekly.path = "Retro/주간".into();
    c.retro.monthly.enabled = false;
    c.retro.quarterly.weekday = Weekday::Thu;
    c
}

#[test]
fn save_then_load_round_trips() {
    let (_dir, path) = temp_path();
    let c = changed_config();
    save(&path, &c).unwrap();
    assert_eq!(load(&path).unwrap(), c);
    // 덮어써도 같다
    save(&path, &Config::default()).unwrap();
    assert_eq!(load(&path).unwrap(), Config::default());
}

#[test]
fn save_replaces_file_instead_of_rewriting_in_place() {
    // 기존 파일에 하드 링크를 걸어 두면, 제자리에 다시 쓰는 구현은 링크 쪽 내용도 바뀐다.
    // 임시 파일에 쓰고 바꿔치기하면 링크는 옛 내용을 그대로 가진다.
    let (dir, path) = temp_path();
    save(&path, &Config::default()).unwrap();
    let old = fs::read_to_string(&path).unwrap();
    let link = dir.path().join("old-link.toml");
    fs::hard_link(&path, &link).unwrap();
    save(&path, &changed_config()).unwrap();
    assert_eq!(
        fs::read_to_string(&link).unwrap(),
        old,
        "제자리에서 다시 씀"
    );
    assert_eq!(load(&path).unwrap(), changed_config());
}

#[test]
fn save_leaves_no_temp_files() {
    let (dir, path) = temp_path();
    save(&path, &changed_config()).unwrap();
    save(&path, &Config::default()).unwrap();
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["config.toml".to_string()]);
}

#[test]
fn failed_save_keeps_existing_file() {
    // 저장 대상이 디렉터리라 바꿔치기가 실패하는 경우: 기존 내용이 그대로여야 한다.
    let (dir, _path) = temp_path();
    let target = dir.path().join("config.toml");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), "x").unwrap();
    assert!(save(&target, &changed_config()).is_err());
    assert_eq!(fs::read_to_string(target.join("keep.txt")).unwrap(), "x");
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["config.toml".to_string()], "임시 파일이 남음");
}

// ---- 기준 5: 토큰 항목은 읽지 않고, 저장 파일에 절대 쓰지 않음 ----

#[test]
fn token_like_keys_are_ignored_and_never_saved() {
    let (_dir, path) = temp_path();
    fs::write(
        &path,
        format!(
            "api_token = \"{FAKE_TOKEN}\"\n\n[general]\nautostart = false\ntoken = \"{FAKE_TOKEN}\"\n"
        ),
    )
    .unwrap();
    let c = load(&path).unwrap();
    let mut expected = Config::default();
    expected.general.autostart = false;
    assert_eq!(c, expected);
    assert!(!format!("{c:?}").contains("SECRET"));

    save(&path, &c).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("SECRET"), "저장 파일에 토큰: {saved}");
    assert!(
        !saved.to_lowercase().contains("token"),
        "저장 파일에 토큰 항목: {saved}"
    );
}

// ---- 기준 7 (설정): 오류 메시지에 토큰이 나오지 않음 ----

#[test]
fn parse_error_does_not_echo_token() {
    // 닫히지 않은 문자열: TOML 오류는 보통 문제 줄을 인용한다.
    let (_dir, path) = temp_path();
    fs::write(&path, format!("[general]\ntoken = \"{FAKE_TOKEN}\n")).unwrap();
    let err = load(&path).unwrap_err();
    let shown = format!("{err} / {err:?}");
    assert!(!shown.contains("SECRET"), "오류에 토큰: {shown}");
}

#[test]
fn invalid_value_error_next_to_token_does_not_echo_token() {
    let (_dir, path) = temp_path();
    fs::write(
        &path,
        format!("[general]\ntoken = \"{FAKE_TOKEN}\"\n\n[retro.weekly]\ntime = \"25:00\"\n"),
    )
    .unwrap();
    let err = load(&path).unwrap_err();
    let shown = format!("{err} / {err:?}");
    assert!(!shown.contains("SECRET"), "오류에 토큰: {shown}");
}
