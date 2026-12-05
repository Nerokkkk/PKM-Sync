//! 작업 카드 9 회귀 테스트 (PR #11 리뷰 지적). 임시 디렉터리를 쓴다.
//! 1) 같은 프로세스의 여러 스레드가 동시에 save해도 설정 파일이 비거나 잘리지 않는다 (호출마다 고유한 임시 파일).
//! 2) 한글이 든 파일의 문법 오류에서 패닉 없이 줄 번호를 돌려준다.
//! 3) load가 거부하는 값(heartbeat_seconds·pomodoro_minutes 0)은 save도 거부한다.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use pkm_core::config::{load, save, Config, ConfigError};
use tempfile::TempDir;

fn temp_path() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("임시 디렉터리");
    let path = dir.path().join("config.toml");
    (dir, path)
}

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

// ---- 1) 동시 저장 ----

/// 스레드마다 다르고 기본값과도 다른 설정. 경로를 길게 해 파일이 잘리면 드러나게 한다.
fn variant(i: u32) -> Config {
    let mut c = Config::default();
    c.timer.idle_pause_minutes = 100 + i;
    c.hotkeys.start = format!("Ctrl+Alt+F{i}");
    c.retro.weekly.path = format!("회고/주간/{}", "긴경로".repeat(200 + i as usize));
    c.retro.monthly.path = format!("회고/월간/{i}");
    c
}

const THREADS: u32 = 8;
const ROUNDS: u32 = 40;

#[test]
fn concurrent_saves_never_leave_partial_file() {
    let (dir, path) = temp_path();
    save(&path, &variant(0)).unwrap();
    let variants: Arc<Vec<Config>> = Arc::new((0..THREADS).map(variant).collect());
    let done = Arc::new(AtomicBool::new(false));

    // 저장 중에 계속 읽는 스레드: 빈 파일·잘린 파일(기본값이나 문법 오류)을 보면 안 된다.
    let reader = {
        let (path, variants, done) = (path.clone(), variants.clone(), done.clone());
        std::thread::spawn(move || {
            let mut bad = Vec::new();
            while !done.load(Ordering::SeqCst) {
                match load(&path) {
                    Ok(c) if variants.contains(&c) => {}
                    // 바꿔치기 순간의 공유 위반 등 입출력 오류는 일시적이라 허용한다.
                    Err(ConfigError::Io(_)) => {}
                    Ok(_) => bad.push("목록에 없는 설정(빈 파일·잘린 파일)".to_string()),
                    Err(e) => bad.push(format!("{e:?}")),
                }
            }
            bad
        })
    };

    let writers: Vec<_> = (0..THREADS)
        .map(|i| {
            let (path, variants) = (path.clone(), variants.clone());
            std::thread::spawn(move || {
                for _ in 0..ROUNDS {
                    // 같은 파일로의 동시 바꿔치기는 OS가 거절할 수 있다. 실패는 허용하되 파일은 온전해야 한다.
                    let _ = save(&path, &variants[i as usize]);
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    done.store(true, Ordering::SeqCst);
    let bad = reader.join().unwrap();

    assert!(
        bad.is_empty(),
        "읽기 중 깨진 설정 {}건: {:?}",
        bad.len(),
        &bad[..bad.len().min(3)]
    );
    let last = load(&path).unwrap();
    assert!(
        variants.contains(&last),
        "최종 설정이 어느 저장과도 같지 않음"
    );
    assert_eq!(
        dir_names(dir.path()),
        vec!["config.toml".to_string()],
        "임시 파일이 남음"
    );
}

// ---- 2) 한글이 든 파일의 문법 오류 ----

#[test]
fn syntax_error_in_korean_file_reports_line_without_panic() {
    let base = [
        "# 설정 파일 — 한글 주석입니다",
        "[retro.weekly]",
        "path = \"회고/주간 리포트\"  # 볼트 안 폴더",
        "title_format = \"{YYYY}-W{WW}\"",
        "# 마지막 줄 한글",
    ];
    // 여러 줄 위치에 깨진 줄을 끼워 넣는다. 한글 바로 뒤, 줄 중간, 파일 끝 등.
    let broken = [
        "경로 = 값",
        "path = \"닫히지 않은 한글 문자열",
        "[회고",
        "time = 21시 50분 # 따옴표 없는 한글 값",
        "가나다라마바사 ===",
    ];
    for insert_at in 0..=base.len() {
        for bad in broken {
            let mut lines: Vec<&str> = base.to_vec();
            lines.insert(insert_at, bad);
            let text = lines.join("\n") + "\n";
            let (_dir, path) = temp_path();
            fs::write(&path, &text).unwrap();
            let result = std::panic::catch_unwind(|| load(&path));
            let result = result.unwrap_or_else(|_| panic!("패닉: 줄 {} 「{bad}」", insert_at + 1));
            match result {
                Err(ConfigError::Parse(msg)) => {
                    assert!(
                        msg.chars().any(|c| c.is_ascii_digit()),
                        "줄 번호가 없음: {msg} / 줄 {} 「{bad}」",
                        insert_at + 1
                    );
                }
                other => panic!(
                    "Parse 오류가 아님: {other:?} / 줄 {} 「{bad}」",
                    insert_at + 1
                ),
            }
        }
    }
}

#[test]
fn syntax_error_line_number_is_correct_after_korean_lines() {
    let (_dir, path) = temp_path();
    // 3번째 줄이 깨짐 (앞 두 줄에 여러 바이트 글자)
    fs::write(
        &path,
        "# 한글 주석 하나\n# 한글 주석 둘 — 길게 써서 바이트 수를 늘림\n가나다 ===\n",
    )
    .unwrap();
    match load(&path) {
        Err(ConfigError::Parse(msg)) => assert!(msg.contains('3'), "줄 번호가 3이 아님: {msg}"),
        other => panic!("Parse 오류가 아님: {other:?}"),
    }
}

// ---- 3) save도 load와 같은 범위 검사 ----

#[test]
fn save_rejects_values_that_load_would_reject() {
    let cases = [
        ("timer.heartbeat_seconds", {
            let mut c = Config::default();
            c.timer.heartbeat_seconds = 0;
            c
        }),
        ("timer.pomodoro_minutes", {
            let mut c = Config::default();
            c.timer.pomodoro_minutes = 0;
            c
        }),
    ];
    for (field, bad) in cases {
        let (dir, path) = temp_path();
        save(&path, &Config::default()).unwrap();
        let before = fs::read(&path).unwrap();
        match save(&path, &bad) {
            Err(ConfigError::Invalid { field: f, .. }) => assert_eq!(f, field),
            other => panic!("{field}: Invalid가 아님: {other:?}"),
        }
        assert_eq!(
            fs::read(&path).unwrap(),
            before,
            "{field}: 기존 파일이 바뀜"
        );
        assert_eq!(
            dir_names(dir.path()),
            vec!["config.toml".to_string()],
            "{field}: 임시 파일이 남음"
        );
    }
}

#[test]
fn saved_config_always_loads_back() {
    // 0이 허용되는 idle_pause_minutes는 저장·읽기 모두 된다.
    let (_dir, path) = temp_path();
    let mut c = Config::default();
    c.timer.idle_pause_minutes = 0;
    save(&path, &c).unwrap();
    assert_eq!(load(&path).unwrap(), c);
}
