//! 숨김 최상위 창: 단축키, 세션(잠금), 전원, 윈도우 종료 메시지를 받아 로그에 남긴다. (작업 카드 11 기준 4·5, TRD 4장)
//! 메시지 전용 창(`HWND_MESSAGE`)은 `WM_QUERYENDSESSION`을 받지 못하므로 보이지 않는 일반 최상위 창을 쓴다.
//! 종료 확정은 `WM_ENDSESSION`의 `wParam`이 TRUE일 때만이다. 취소(FALSE)된 종료는 마감 신호로 보지 않는다.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::Sender;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, PostMessageW, PostQuitMessage, RegisterClassW,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, WM_APP, WM_CLOSE, WM_CREATE,
    WM_DESTROY, WM_ENDSESSION, WM_HOTKEY, WM_POWERBROADCAST, WM_QUERYENDSESSION,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};

use crate::hotkey::HotkeyAction;
use crate::hotkeys::action_from_id;
use crate::log::{log, log_event};

/// 다른 스레드가 메시지 루프를 깨우려고 보내는 메시지.
pub const WM_WAKE: u32 = WM_APP + 1;

/// 창 프로시저가 메시지 루프에 넘기는 이벤트.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEvent {
    Hotkey(HotkeyAction),
}

/// 숨김 창 핸들. 다른 스레드가 메시지 루프를 깨우는 데 쓴다. 창이 없으면 0.
static HIDDEN_RAW: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    /// 창 프로시저가 쓰는 이벤트 보내는 쪽. 창을 만든 스레드(메인 스레드)에서만 쓴다.
    static SENDER: RefCell<Option<Sender<AppEvent>>> = const { RefCell::new(None) };
}

/// 숨김 창을 만든다. 보여 주지 않는다.
pub fn create_hidden_window(events: Sender<AppEvent>) -> windows::core::Result<HWND> {
    SENDER.with(|s| *s.borrow_mut() = Some(events));
    HIDDEN_RAW.store(0, Ordering::SeqCst);
    let instance = unsafe { GetModuleHandleW(PCWSTR::null()) }?;
    let class = w!("PKMSyncTrayHiddenWindow");
    let attrs = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance.into(),
        lpszClassName: class,
        ..Default::default()
    };
    // 이미 등록돼 있어도(0 반환) 창 생성은 같은 클래스 이름으로 성공한다.
    unsafe { RegisterClassW(&attrs) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("PKM Sync (숨김)"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }?;
    HIDDEN_RAW.store(to_raw(hwnd), Ordering::SeqCst);
    Ok(hwnd)
}

/// 어느 스레드에서든 메시지 루프를 깨운다. 창이 없으면 아무 일도 하지 않는다.
pub fn wake() {
    let raw = HIDDEN_RAW.load(Ordering::SeqCst);
    if raw != 0 {
        let _ = unsafe { PostMessageW(Some(from_raw(raw)), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }
}

/// 숨김 창을 닫는다(정상 종료의 시작). 메시지 루프가 `WM_QUIT`을 받고 끝난다.
pub fn close(hwnd: HWND) {
    let _ = unsafe { DestroyWindow(hwnd) };
}

/// 다른 스레드에서 창에 `WM_CLOSE`를 보낸다 (Ctrl+C 처리용).
pub fn request_close(hwnd_raw: isize) {
    let _ = unsafe { PostMessageW(Some(from_raw(hwnd_raw)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn to_raw(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

pub fn from_raw(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

fn send(event: AppEvent) {
    SENDER.with(|s| {
        if let Some(tx) = s.borrow().as_ref() {
            let _ = tx.send(event);
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            if let Err(e) = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) }
            {
                log(format!("세션 알림 등록 실패(잠금 감지 불가): {e}"));
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if let Some(action) = action_from_id(wparam.0 as i32) {
                send(AppEvent::Hotkey(action));
            }
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            match wparam.0 as u32 {
                WTS_SESSION_LOCK => log_event("세션: 잠금(WTS_SESSION_LOCK)"),
                WTS_SESSION_UNLOCK => log_event("세션: 해제(WTS_SESSION_UNLOCK)"),
                other => log(format!("세션 변경: {other}")),
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            match wparam.0 as u32 {
                PBT_APMSUSPEND => log_event("전원: 절전 진입(PBT_APMSUSPEND)"),
                PBT_APMRESUMEAUTOMATIC => log_event("전원: 복귀(PBT_APMRESUMEAUTOMATIC)"),
                PBT_APMRESUMESUSPEND => log_event("전원: 복귀(PBT_APMRESUMESUSPEND)"),
                other => log(format!("전원 변경: {other}")),
            }
            LRESULT(1) // TRUE
        }
        WM_QUERYENDSESSION => {
            // 마감하지 않고 종료를 허용만 한다. 다른 프로그램이 종료를 취소할 수 있다.
            log_event("윈도우 종료 질문(WM_QUERYENDSESSION): 허용");
            LRESULT(1)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                log_event("윈도우 종료 확정(WM_ENDSESSION, 확정=true)");
            } else {
                log_event("윈도우 종료 취소됨(WM_ENDSESSION, 확정=false): 마감하지 않음");
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            HIDDEN_RAW.store(0, Ordering::SeqCst);
            let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
