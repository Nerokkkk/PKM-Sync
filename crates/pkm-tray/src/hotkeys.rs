//! 설정의 단축키 3개를 숨김 창에 `RegisterHotKey`로 등록한다. (작업 카드 11 기준 4)
//! 등록에 실패한 단축키(다른 프로그램이 먼저 잡음, 잘못된 문자열)는 동작 이름과 함께 알릴 문구를 돌려준다.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VK_OEM_3,
};

use crate::hotkey::{parse_hotkey, registration_failed_message, Hotkey, HotkeyAction, Key};
use crate::log::log;

const ACTIONS: [HotkeyAction; 3] = [
    HotkeyAction::Start,
    HotkeyAction::PauseResume,
    HotkeyAction::Stop,
];

fn id_of(action: HotkeyAction) -> i32 {
    match action {
        HotkeyAction::Start => 1,
        HotkeyAction::PauseResume => 2,
        HotkeyAction::Stop => 3,
    }
}

/// `WM_HOTKEY`의 단축키 id에 해당하는 동작.
pub fn action_from_id(id: i32) -> Option<HotkeyAction> {
    ACTIONS.into_iter().find(|a| id_of(*a) == id)
}

fn modifiers(hotkey: &Hotkey) -> HOT_KEY_MODIFIERS {
    let m = hotkey.modifiers;
    let mut flags = MOD_NOREPEAT; // 누르고 있어도 한 번만
    for (on, flag) in [
        (m.ctrl, MOD_CONTROL),
        (m.alt, MOD_ALT),
        (m.shift, MOD_SHIFT),
        (m.win, MOD_WIN),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

/// 가상 키 코드: 글자는 ASCII 대문자, 숫자는 '0'~'9', 백틱은 VK_OEM_3(0xC0), F1은 0x70.
fn virtual_key(key: Key) -> u32 {
    match key {
        Key::Letter(c) => c as u32,
        Key::Digit(d) => 0x30 + u32::from(d),
        Key::Function(n) => 0x70 + u32::from(n) - 1,
        Key::Backtick => u32::from(VK_OEM_3.0),
    }
}

/// 등록한 단축키. 떨어뜨리면 등록을 푼다.
pub struct RegisteredHotkeys {
    hwnd: HWND,
    ids: Vec<i32>,
}

impl Drop for RegisteredHotkeys {
    fn drop(&mut self) {
        for id in &self.ids {
            let _ = unsafe { UnregisterHotKey(Some(self.hwnd), *id) };
        }
    }
}

/// 단축키 3개를 등록한다. 돌려주는 값: (등록한 단축키, 실패한 단축키별 알림 문구).
/// 한 개가 실패해도 나머지는 계속 등록한다.
pub fn register_all(
    hwnd: HWND,
    start: &str,
    pause_resume: &str,
    stop: &str,
) -> (RegisteredHotkeys, Vec<String>) {
    let mut registered = RegisteredHotkeys {
        hwnd,
        ids: Vec::new(),
    };
    let mut failures = Vec::new();
    for (action, text) in [
        (HotkeyAction::Start, start),
        (HotkeyAction::PauseResume, pause_resume),
        (HotkeyAction::Stop, stop),
    ] {
        match register_one(hwnd, action, text) {
            Ok(()) => {
                registered.ids.push(id_of(action));
                log(format!("단축키 등록 성공: {}({text})", action.label()));
            }
            Err(message) => {
                log(&message);
                failures.push(message);
            }
        }
    }
    (registered, failures)
}

fn register_one(hwnd: HWND, action: HotkeyAction, text: &str) -> Result<(), String> {
    let hotkey = parse_hotkey(text).map_err(|e| {
        format!(
            "단축키 해석 실패: {}({text}): {e}. 설정에서 고쳐 주세요.",
            action.label()
        )
    })?;
    unsafe {
        RegisterHotKey(
            Some(hwnd),
            id_of(action),
            modifiers(&hotkey),
            virtual_key(hotkey.key),
        )
    }
    .map_err(|_| registration_failed_message(action, text))
}
