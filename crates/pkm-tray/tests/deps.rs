//! 작업 카드 11 기준 1: 윈도우 전용 의존성은 pkm-tray의 `cfg(windows)`에만 있고,
//! pkm-core·focus-timer는 트레이·단축키·UI·알림 같은 윈도우 전용 크레이트에 의존하지 않는다.
//! (pkm-core는 카드 9 결정대로 `cfg(windows)` 아래에서 keyring을 쓰므로 windows-sys 같은 저수준 크레이트는 허용한다.)

use std::process::Command;

/// pkm-tray 밖에 들어오면 안 되는 윈도우 전용 크레이트 (TRD 3장 후보).
const WINDOWS_ONLY: [&str; 9] = [
    "windows",
    "tray-icon",
    "global-hotkey",
    "egui",
    "eframe",
    "winit",
    "tauri-winrt-notification",
    "winrt-notification",
    "muda",
];

fn manifest() -> toml::Table {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    text.parse().unwrap()
}

/// `cargo tree`로 패키지의 일반 의존성 이름 목록 (모든 대상 플랫폼).
fn dep_names(package: &str) -> Vec<String> {
    let out = Command::new(env!("CARGO"))
        .args([
            "tree",
            "-p",
            package,
            "-e",
            "normal",
            "--prefix",
            "none",
            "--target",
            "all",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree 실행");
    assert!(
        out.status.success(),
        "cargo tree 실패: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect()
}

#[test]
fn core_and_timer_have_no_windows_only_crates() {
    for package in ["pkm-core", "focus-timer"] {
        let names = dep_names(package);
        let bad: Vec<&String> = names
            .iter()
            .filter(|n| WINDOWS_ONLY.contains(&n.as_str()))
            .collect();
        assert!(
            bad.is_empty(),
            "{package}가 윈도우 전용 크레이트에 의존: {bad:?}"
        );
    }
}

#[test]
fn tray_plain_dependencies_have_no_windows_only_crates() {
    let m = manifest();
    let deps = m
        .get("dependencies")
        .and_then(|d| d.as_table())
        .cloned()
        .unwrap_or_default();
    for name in deps.keys() {
        assert!(
            !WINDOWS_ONLY.contains(&name.as_str()),
            "{name}이(가) cfg(windows) 밖 [dependencies]에 있음"
        );
    }
}

#[test]
fn tray_windows_dependencies_live_under_cfg_windows() {
    let m = manifest();
    let windows_deps = m
        .get("target")
        .and_then(|t| t.get("cfg(windows)"))
        .and_then(|t| t.get("dependencies"))
        .and_then(|d| d.as_table())
        .cloned()
        .unwrap_or_default();
    // 시험 구현에 필요한 윈도우 연동(트레이·단축키·창)이 cfg(windows) 아래에 있어야 한다.
    let used: Vec<&String> = windows_deps
        .keys()
        .filter(|k| WINDOWS_ONLY.contains(&k.as_str()))
        .collect();
    assert!(
        used.len() >= 2,
        "cfg(windows) 아래 윈도우 연동 크레이트가 부족함: {used:?}"
    );
}
