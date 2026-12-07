//! 시험 구현용 로그: 콘솔과 `%LOCALAPPDATA%\PKM Sync\logs\pkm-tray.log`에 시각과 함께 남긴다.
//! 토큰은 다루지 않으므로 로그에 남지 않는다. 파일을 못 열어도 프로그램은 계속 돈다.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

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

/// 기록 DB 경로: `%LOCALAPPDATA%\PKM Sync\pkm.db`. `LOCALAPPDATA`가 없으면 `None`.
pub fn db_file() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("PKM Sync").join("pkm.db"))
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

/// 트레이 툴팁에 보일 마지막 이벤트 (문구, 시각). 시험 구현 한정.
static LAST_EVENT: Mutex<Option<(String, String)>> = Mutex::new(None);
/// 이벤트가 생길 때마다 늘어난다. 메인 루프가 툴팁을 다시 만들어야 하는지 알아보는 데 쓴다.
static EVENT_SEQ: AtomicU64 = AtomicU64::new(0);

/// 이벤트(단축키, 잠금, 절전, 화면 보호기, 종료 등)를 로그에 남기고 툴팁용 "마지막 이벤트"로 기록한다.
/// 다른 스레드에서 불러도 메인 루프를 깨워 툴팁이 바로 갱신되게 한다. 문구에 경로나 토큰을 넣지 않는다.
pub fn log_event(message: impl AsRef<str>) {
    let message = message.as_ref();
    log(message);
    let time = Local::now().format("%H:%M:%S").to_string();
    if let Ok(mut last) = LAST_EVENT.lock() {
        *last = Some((message.to_string(), time));
    }
    EVENT_SEQ.fetch_add(1, Ordering::SeqCst);
    crate::win_events::wake();
}

/// 지금까지의 이벤트 번호와 마지막 이벤트 (문구, 시각).
pub fn last_event() -> (u64, Option<(String, String)>) {
    let seq = EVENT_SEQ.load(Ordering::SeqCst);
    let last = LAST_EVENT.lock().ok().and_then(|last| last.clone());
    (seq, last)
}

/// 로그 파일을 메모장으로 연다. 파일이 아직 없으면 빈 파일을 만들어 연다.
/// 기본 앱 연결(ShellExecute)은 연결된 앱이 패키지 앱이면 성공으로 돌아오고도 창이 안 뜨는 경우가 있어 쓰지 않는다.
pub fn open_log_file() -> Result<(), String> {
    let path = log_file().ok_or("LOCALAPPDATA가 없음")?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = OpenOptions::new().create(true).append(true).open(&path);
    std::process::Command::new("notepad.exe")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("로그 파일 열기 실패: {e}"))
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
