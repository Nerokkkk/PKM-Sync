//! 시험 구현용 로그: 콘솔과 `%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log`에 시각과 함께 남긴다.
//! 토큰은 다루지 않으므로 로그에 남지 않는다. 파일을 못 열어도 프로그램은 계속 돈다.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Local;

/// 로그 파일 경로. `LOCALAPPDATA`가 없으면 `None`.
pub fn log_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("PKM Sync")
            .join("logs")
            .join("pkm-tray.log"),
    )
}

/// 설정 파일 경로: `%APPDATA%\PKM Sync\config.toml`. `APPDATA`가 없으면 `None`.
pub fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("PKM Sync").join("config.toml"))
}

/// 사용자 계정 이름이 든 절대 경로를 로그에 그대로 남기지 않도록 환경 변수 이름 기준으로 줄여 쓴다.
/// `roots`는 (표기, 폴더) 쌍이고 앞에서부터 처음 맞는 것을 쓴다. 어느 폴더에도 안 맞으면 파일 이름만 남긴다.
pub fn redact_path(path: &Path, roots: &[(&str, &Path)]) -> String {
    for (label, root) in roots {
        if let Ok(rest) = path.strip_prefix(root) {
            return if rest.as_os_str().is_empty() {
                (*label).to_string()
            } else {
                format!("{label}\\{}", rest.display())
            };
        }
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 로그에 남길 경로 표기. 예: `%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log`.
pub fn display_path(path: &Path) -> String {
    let vars = [
        ("%LOCALAPPDATA%", std::env::var_os("LOCALAPPDATA")),
        ("%APPDATA%", std::env::var_os("APPDATA")),
        ("%USERPROFILE%", std::env::var_os("USERPROFILE")),
    ];
    let owned: Vec<(&str, PathBuf)> = vars
        .into_iter()
        .filter_map(|(label, value)| value.map(|v| (label, PathBuf::from(v))))
        .collect();
    let roots: Vec<(&str, &Path)> = owned.iter().map(|(l, p)| (*l, p.as_path())).collect();
    redact_path(path, &roots)
}

/// 한 줄을 남긴다.
pub fn log(message: impl AsRef<str>) {
    let line = format!(
        "{} {}",
        Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        message.as_ref()
    );
    println!("{line}");
    let Some(path) = log_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}
