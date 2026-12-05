//! 화면 보호기 감지: 시작 이벤트가 전면 창에만 가므로 2초 간격으로 폴링한다. (작업 카드 11 기준 5, TRD 4장)
//! 전환이 있을 때만 로그에 남긴다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETSCREENSAVERRUNNING, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::log::log_event;

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const STOP_CHECK: Duration = Duration::from_millis(100);

/// 폴링 스레드. 떨어뜨리면 멈추고 기다린다.
pub struct ScreenSaverWatcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ScreenSaverWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// 화면 보호기가 지금 돌고 있는지. 조회에 실패하면 `None`.
fn screensaver_running() -> Option<bool> {
    let mut running = BOOL(0);
    unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVERRUNNING,
            0,
            Some(&mut running as *mut BOOL as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    Some(running.as_bool())
}

pub fn start() -> ScreenSaverWatcher {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::spawn(move || {
        let mut previous = false;
        while !flag.load(Ordering::SeqCst) {
            if let Some(now) = screensaver_running() {
                if now != previous {
                    log_event(if now {
                        "화면 보호기 시작"
                    } else {
                        "화면 보호기 끝"
                    });
                    previous = now;
                }
            }
            // 멈춤 요청에 빨리 반응하도록 잘게 쉰다.
            let mut waited = Duration::ZERO;
            while waited < POLL_INTERVAL && !flag.load(Ordering::SeqCst) {
                std::thread::sleep(STOP_CHECK);
                waited += STOP_CHECK;
            }
        }
    });
    ScreenSaverWatcher {
        stop,
        thread: Some(thread),
    }
}
