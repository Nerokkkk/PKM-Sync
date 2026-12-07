//! 시험 구현의 실행 흐름: 단일 실행 확인 → 숨김 창 → 단축키 → 트레이 → UI 스레드 → 메시지 루프. (작업 카드 11)
//! 타이머 워커, 기록 DB, Todoist 전송 스레드를 만들고 메시지 루프에서 화면에 반영한다.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;

use focus_timer::service::TimerService;
use focus_timer::task_cache::TaskCache;
use pkm_core::clock::SystemClock;
use pkm_core::config;
use pkm_core::store::Store;
use windows::core::{BOOL, HSTRING};
use windows::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MessageBoxW, TranslateMessage, MB_ICONERROR, MB_OK, MSG,
};

use crate::comment_sender::SenderSignal;
use crate::hotkeys::register_all;
use crate::log::{config_file, db_file, display_path, log, log_event, log_file, open_log_file};
use crate::notify;
use crate::sender_ui::SenderUi;
use crate::single_instance::acquire_single_instance;
use crate::startup_error;
use crate::timer_ui::TimerUi;
use crate::tray::{self, TrayCommand};
use crate::ui;
use crate::watcher;
use crate::win_events::{self, AppEvent};

/// 이름 있는 뮤텍스. `Local\`은 같은 로그인 세션 안에서만 하나라는 뜻이다.
const MUTEX_NAME: &str = "Local\\PKM-Sync-Tray";

/// Ctrl+C 처리기가 창을 닫으려고 쓰는 숨김 창 핸들.
static HIDDEN_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// 프로그램을 실행한다. 돌려주는 값은 프로세스 종료 코드.
pub fn run() -> i32 {
    let Some(_instance) = acquire_single_instance(MUTEX_NAME) else {
        log("이미 실행 중입니다. 두 번째 프로그램을 끝냅니다.");
        return 0;
    };
    log("PKM Sync 트레이 시작");
    if let Some(path) = log_file() {
        log(format!("로그 파일: {}", display_path(&path)));
    }
    match run_loop() {
        Ok(()) => {
            log("정상 종료");
            0
        }
        Err(e) => {
            log(format!("오류로 종료: {e}"));
            show_error_box(&e);
            1
        }
    }
}

/// 시작 실패를 메시지 상자로 알린다. 원인과 로그 위치(`%LOCALAPPDATA%` 표기)를 담는다.
fn show_error_box(reason: &str) {
    let log_location = log_file().map(|path| display_path(&path));
    let text = startup_error::message(reason, log_location.as_deref());
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(startup_error::TITLE),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn run_loop() -> Result<(), String> {
    let (tx, rx) = channel();
    let hwnd =
        win_events::create_hidden_window(tx).map_err(|e| format!("숨김 창 만들기 실패: {e}"))?;
    HIDDEN_WINDOW.store(win_events::to_raw(hwnd), Ordering::SeqCst);
    install_ctrl_c_handler();

    // 타이머 서비스는 워커 스레드 하나에서만 돌고, 화면은 채널로만 요청한다.
    let (service, startup) = open_timer_service()?;
    // 전송 스레드는 타이머 워커와 따로 돌고 별도 DB 연결을 쓴다. DB는 위에서 이미 열어 준비했다.
    let mut sender = SenderUi::start(db_path()?);
    let signal = sender.handle();
    let (mut timer, worker) = TimerUi::start(service, startup, move || {
        signal.signal(SenderSignal::RecordConfirmed)
    });
    let cache = Arc::new(TaskCache::new(Arc::new(SystemClock)));
    let ui = ui::spawn(cache, worker, sender.handle());
    notify::prepare();
    let mut tray = tray::create()?;
    let _screensaver = watcher::start();

    let cfg = match config_file() {
        Some(path) => config::load(&path).unwrap_or_else(|e| {
            log(format!("설정 읽기 실패, 기본값을 씁니다: {e}"));
            config::Config::default()
        }),
        None => config::Config::default(),
    };
    let (_hotkeys, failures) = register_all(
        hwnd,
        &cfg.hotkeys.start,
        &cfg.hotkeys.pause_resume,
        &cfg.hotkeys.stop,
    );
    for message in &failures {
        notify::show_reminder(&ui, "단축키 등록 실패", message);
    }

    let mut msg = MSG::default();
    loop {
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            break; // WM_QUIT(0) 또는 오류(-1)
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for event in rx.try_iter() {
            match event {
                AppEvent::Hotkey(action) => timer.on_hotkey(&ui, action),
            }
        }
        timer.drain(&ui);
        sender.drain(&ui);
        tray.refresh_tooltip(timer.tooltip().as_deref(), sender.pending());
        for command in tray.poll() {
            match command {
                TrayCommand::OpenLog => match open_log_file() {
                    Ok(()) => log_event("트레이 메뉴: 로그 열기"),
                    Err(e) => log(e),
                },
                TrayCommand::OpenPicker => ui.open_picker(),
                TrayCommand::OpenTokenSettings => ui.open_token_settings(),
                TrayCommand::ToastTest => notify::show_reminder(
                    &ui,
                    "집중이 일시정지됐습니다",
                    "지속 알림 시험입니다. 닫거나 버튼을 누를 때까지 남습니다.",
                ),
                TrayCommand::Quit => {
                    log_event("트레이 메뉴: 끝내기");
                    win_events::close(hwnd);
                }
            }
        }
    }
    timer.quit();
    sender.stop();
    Ok(())
}

fn db_path() -> Result<std::path::PathBuf, String> {
    db_file().ok_or_else(|| "LOCALAPPDATA가 없어 기록 DB 위치를 정할 수 없음".to_string())
}

/// 기록 DB(`%LOCALAPPDATA%\PKM Sync\pkm.db`)를 열고 타이머 서비스를 만든다(시작 점검 포함).
fn open_timer_service() -> Result<(TimerService, Vec<focus_timer::service::UiRequest>), String> {
    let path = db_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("기록 DB 폴더 만들기 실패: {e}"))?;
    }
    // 라이브러리 오류에는 사용자 이름이 든 전체 경로가 들어 있어, 로그와 안내에는 `%LOCALAPPDATA%` 표기로 바꿔 싣는다.
    let store = Store::open(&path).map_err(|e| {
        let shown = e
            .to_string()
            .replace(&path.display().to_string(), &display_path(&path));
        format!("기록 DB 열기 실패: {shown}")
    })?;
    log(format!("기록 DB: {}", display_path(&path)));
    TimerService::open(store, Arc::new(SystemClock))
        .map_err(|e| format!("타이머 시작 점검 실패: {e}"))
}

/// Ctrl+C·Ctrl+Break를 받으면 트레이 [끝내기]와 같이 숨김 창을 닫는다.
fn install_ctrl_c_handler() {
    unsafe extern "system" fn handler(event: u32) -> BOOL {
        if event == CTRL_C_EVENT || event == CTRL_BREAK_EVENT {
            win_events::request_close(HIDDEN_WINDOW.load(Ordering::SeqCst));
            return BOOL(1);
        }
        BOOL(0)
    }
    if let Err(e) = unsafe { SetConsoleCtrlHandler(Some(handler), true) } {
        log(format!("Ctrl+C 처리기 등록 실패: {e}"));
    }
}
