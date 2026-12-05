//! 단축키 문자열 해석과 단축키 동작 이름·등록 실패 알림 문구. 윈도우와 무관한 순수 로직. (작업 카드 11 기준 2·4)

use std::fmt;

/// 수식키.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// 주 키.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A~Z (대문자로 담는다).
    Letter(char),
    /// 0~9.
    Digit(u8),
    /// F1~F24.
    Function(u8),
    /// 백틱(`) 키. 미국 자판에서 숫자 1 왼쪽, 윈도우 가상 키 VK_OEM_3.
    Backtick,
}

/// 해석된 단축키.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: Modifiers,
    pub key: Key,
}

/// 단축키 해석 오류.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyParseError {
    /// 빈 문자열(공백만 포함).
    Empty,
    /// 수식키(Ctrl·Alt·Shift·Win)가 하나도 없음.
    NoModifier,
    /// 주 키가 없거나 둘 이상, 빈 조각(`Ctrl++F`) 등 모양이 잘못됨.
    Malformed,
    /// 모르는 키 이름. 입력한 조각을 담는다.
    UnknownKey(String),
}

impl fmt::Display for HotkeyParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("단축키가 비어 있음"),
            Self::NoModifier => {
                f.write_str("단축키에는 Ctrl, Alt, Shift, Win 중 하나 이상이 필요함")
            }
            Self::Malformed => f.write_str("단축키 모양이 잘못됨 (예: Ctrl+Alt+F)"),
            Self::UnknownKey(name) => write!(f, "모르는 키 이름: {name}"),
        }
    }
}

impl std::error::Error for HotkeyParseError {}

/// `Ctrl+Alt+F` 같은 문자열을 해석한다. 대소문자와 공백을 무시한다.
pub fn parse_hotkey(text: &str) -> Result<Hotkey, HotkeyParseError> {
    if text.trim().is_empty() {
        return Err(HotkeyParseError::Empty);
    }
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(HotkeyParseError::Malformed);
    }
    let mut modifiers = Modifiers::default();
    let mut keys = Vec::new();
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers.ctrl = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "win" => modifiers.win = true,
            _ => keys.push(parse_key(part)?),
        }
    }
    let key = match keys.as_slice() {
        [key] => *key,
        _ => return Err(HotkeyParseError::Malformed),
    };
    if modifiers == Modifiers::default() {
        return Err(HotkeyParseError::NoModifier);
    }
    Ok(Hotkey { modifiers, key })
}

/// 주 키 한 조각: 글자 한 자, 숫자 한 자, 백틱, F1~F24.
fn parse_key(part: &str) -> Result<Key, HotkeyParseError> {
    let unknown = || HotkeyParseError::UnknownKey(part.to_string());
    let mut chars = part.chars();
    let (Some(first), rest) = (chars.next(), chars.as_str()) else {
        return Err(unknown());
    };
    if rest.is_empty() {
        return match first {
            'a'..='z' | 'A'..='Z' => Ok(Key::Letter(first.to_ascii_uppercase())),
            '0'..='9' => Ok(Key::Digit(first as u8 - b'0')),
            '`' => Ok(Key::Backtick),
            _ => Err(unknown()),
        };
    }
    let number = match first {
        'f' | 'F' if rest.bytes().all(|b| b.is_ascii_digit()) => rest.parse::<u8>().ok(),
        _ => None,
    };
    match number {
        Some(n) if (1..=24).contains(&n) => Ok(Key::Function(n)),
        _ => Err(unknown()),
    }
}

/// 단축키로 하는 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    Start,
    PauseResume,
    Stop,
}

impl HotkeyAction {
    /// 로그와 알림에 쓰는 동작 이름: 시작, 일시정지/재개, 종료.
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "시작",
            Self::PauseResume => "일시정지/재개",
            Self::Stop => "종료",
        }
    }
}

/// 다른 프로그램이 먼저 잡아 등록에 실패했을 때의 알림 문구. 동작 이름과 단축키를 담는다.
pub fn registration_failed_message(action: HotkeyAction, hotkey_text: &str) -> String {
    format!(
        "단축키 등록 실패: {}({hotkey_text}). 다른 프로그램이 이미 쓰고 있을 수 있습니다. 설정에서 다른 조합으로 바꿔 주세요.",
        action.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(ctrl: bool, alt: bool, shift: bool, win: bool) -> Modifiers {
        Modifiers {
            ctrl,
            alt,
            shift,
            win,
        }
    }

    // ---- 기준 2: 해석 ----

    #[test]
    fn parses_default_hotkeys() {
        for (text, letter) in [
            ("Ctrl+Alt+F", 'F'),
            ("Ctrl+Alt+P", 'P'),
            ("Ctrl+Alt+S", 'S'),
        ] {
            assert_eq!(
                parse_hotkey(text).unwrap(),
                Hotkey {
                    modifiers: mods(true, true, false, false),
                    key: Key::Letter(letter)
                },
                "{text}"
            );
        }
    }

    #[test]
    fn ignores_case_and_spaces() {
        let expected = parse_hotkey("Ctrl+Alt+F").unwrap();
        for text in [
            " ctrl + alt + f ",
            "CTRL+ALT+F",
            "alt+ctrl+f",
            "Ctrl +Alt+ F",
        ] {
            assert_eq!(parse_hotkey(text).unwrap(), expected, "{text:?}");
        }
    }

    #[test]
    fn parses_shift_win_digits_and_function_keys() {
        assert_eq!(
            parse_hotkey("Ctrl+Shift+Win+1").unwrap(),
            Hotkey {
                modifiers: mods(true, false, true, true),
                key: Key::Digit(1)
            }
        );
        assert_eq!(
            parse_hotkey("Alt+F5").unwrap(),
            Hotkey {
                modifiers: mods(false, true, false, false),
                key: Key::Function(5)
            }
        );
        assert_eq!(parse_hotkey("Shift+f12").unwrap().key, Key::Function(12));
        assert_eq!(parse_hotkey("Win+F24").unwrap().key, Key::Function(24));
    }

    #[test]
    fn empty_is_error() {
        assert_eq!(parse_hotkey(""), Err(HotkeyParseError::Empty));
        assert_eq!(parse_hotkey("   "), Err(HotkeyParseError::Empty));
    }

    #[test]
    fn key_without_modifier_is_error() {
        assert_eq!(parse_hotkey("F"), Err(HotkeyParseError::NoModifier));
        assert_eq!(parse_hotkey("F5"), Err(HotkeyParseError::NoModifier));
        assert_eq!(parse_hotkey("7"), Err(HotkeyParseError::NoModifier));
    }

    #[test]
    fn unknown_key_is_error_naming_it() {
        assert_eq!(
            parse_hotkey("Ctrl+Alt+Foo"),
            Err(HotkeyParseError::UnknownKey("Foo".into()))
        );
        assert!(matches!(
            parse_hotkey("Ctrl+F25"),
            Err(HotkeyParseError::UnknownKey(_))
        ));
        assert!(matches!(
            parse_hotkey("Hyper+F"),
            Err(HotkeyParseError::UnknownKey(_))
        ));
        assert!(matches!(
            parse_hotkey("Ctrl+가"),
            Err(HotkeyParseError::UnknownKey(_))
        ));
    }

    #[test]
    fn malformed_shapes_are_errors() {
        for text in ["Ctrl+Alt", "Ctrl++F", "Ctrl+Alt+F+G", "+F", "Ctrl+"] {
            assert!(parse_hotkey(text).is_err(), "{text:?}가 오류가 아님");
        }
        assert_eq!(parse_hotkey("Ctrl+Alt"), Err(HotkeyParseError::Malformed));
        assert_eq!(
            parse_hotkey("Ctrl+Alt+F+G"),
            Err(HotkeyParseError::Malformed)
        );
    }

    #[test]
    fn parse_error_messages_are_not_empty() {
        for e in [
            HotkeyParseError::Empty,
            HotkeyParseError::NoModifier,
            HotkeyParseError::Malformed,
            HotkeyParseError::UnknownKey("Foo".into()),
        ] {
            assert!(!e.to_string().trim().is_empty(), "{e:?}");
        }
        assert!(HotkeyParseError::UnknownKey("Foo".into())
            .to_string()
            .contains("Foo"));
    }

    // ---- 기준 4: 동작 이름과 등록 실패 알림 문구 ----

    #[test]
    fn action_labels() {
        assert_eq!(HotkeyAction::Start.label(), "시작");
        assert_eq!(HotkeyAction::PauseResume.label(), "일시정지/재개");
        assert_eq!(HotkeyAction::Stop.label(), "종료");
    }

    #[test]
    fn registration_failure_message_names_action_and_hotkey() {
        let cases = [
            (HotkeyAction::Start, "Ctrl+Alt+F", "시작"),
            (HotkeyAction::PauseResume, "Ctrl+Alt+P", "일시정지/재개"),
            (HotkeyAction::Stop, "Ctrl+Alt+S", "종료"),
        ];
        for (action, text, label) in cases {
            let msg = registration_failed_message(action, text);
            assert!(msg.contains(text), "단축키 없음: {msg}");
            assert!(msg.contains(label), "동작 이름 없음: {msg}");
        }
    }

    // ---- 기본 단축키 변경 (Master 결정): 시작 Ctrl+Alt+`, 일시정지/재개 Ctrl+Alt+1, 종료 Ctrl+Alt+2 ----

    #[test]
    fn backtick_key_is_accepted_with_modifiers() {
        let hk = parse_hotkey("Ctrl+Alt+`").expect("백틱 단축키를 받아들여야 함");
        assert_eq!(hk.modifiers, mods(true, true, false, false));
        // 백틱은 글자·숫자·기능 키가 아닌 별도 키다.
        assert!(
            !matches!(hk.key, Key::Letter(_) | Key::Digit(_) | Key::Function(_)),
            "백틱이 다른 키로 해석됨: {:?}",
            hk.key
        );
        assert_ne!(Some(hk), parse_hotkey("Ctrl+Alt+1").ok());
    }

    #[test]
    fn backtick_ignores_case_and_spaces() {
        let expected = parse_hotkey("Ctrl+Alt+`").unwrap();
        for text in [
            " ctrl + alt + ` ",
            "CTRL+ALT+`",
            "alt+ctrl+`",
            "Ctrl +Alt+ `",
        ] {
            assert_eq!(parse_hotkey(text).unwrap(), expected, "{text:?}");
        }
    }

    #[test]
    fn backtick_alone_is_error() {
        assert_eq!(parse_hotkey("`"), Err(HotkeyParseError::NoModifier));
        assert_eq!(parse_hotkey("  `  "), Err(HotkeyParseError::NoModifier));
        assert_eq!(
            parse_hotkey("Ctrl+Alt+`+1"),
            Err(HotkeyParseError::Malformed)
        );
    }

    #[test]
    fn new_default_digit_hotkeys_parse() {
        assert_eq!(
            parse_hotkey("Ctrl+Alt+1").unwrap(),
            Hotkey {
                modifiers: mods(true, true, false, false),
                key: Key::Digit(1)
            }
        );
        assert_eq!(
            parse_hotkey("Ctrl+Alt+2").unwrap(),
            Hotkey {
                modifiers: mods(true, true, false, false),
                key: Key::Digit(2)
            }
        );
    }

    #[test]
    fn config_default_hotkeys_all_parse_and_differ() {
        let d = pkm_core::config::Config::default().hotkeys;
        let parsed: Vec<Hotkey> = [&d.start, &d.pause_resume, &d.stop]
            .into_iter()
            .map(|t| parse_hotkey(t).unwrap_or_else(|e| panic!("{t}: {e:?}")))
            .collect();
        assert_ne!(parsed[0], parsed[1]);
        assert_ne!(parsed[0], parsed[2]);
        assert_ne!(parsed[1], parsed[2]);
    }
}
