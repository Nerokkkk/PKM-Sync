//! 시험 구현용 로그: 콘솔과 `%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log`에 시각과 함께 남긴다.
//! 토큰은 다루지 않으므로 로그에 남지 않는다. 파일을 못 열어도 프로그램은 계속 돈다.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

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
