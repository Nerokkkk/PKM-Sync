//! 트레이 툴팁 문구: 프로그램 이름 아래에 마지막 이벤트와 시각을 보여 준다. (작업 카드 11, 시험 구현 한정)
//! 윈도우 툴팁은 127글자(UTF-16)까지라 넘으면 이벤트 문구를 줄인다. 토큰이나 개인 경로는 넣지 않는다.

/// 트레이 툴팁 첫 줄.
pub const BASE_TOOLTIP: &str = "PKM Sync 포커스 타이머 (시험)";

/// 툴팁 최대 길이(UTF-16 단위). 윈도우 알림 영역 툴팁 한도.
pub const MAX_TOOLTIP_UNITS: usize = 127;

pub fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 툴팁 전체 문구를 만든다. `last`는 (이벤트 문구, 시각 "HH:MM:SS").
pub fn build_tooltip(last: Option<(&str, &str)>) -> String {
    let Some((message, time)) = last else {
        return BASE_TOOLTIP.to_string();
    };
    // 줄바꿈 같은 제어 문자는 툴팁 모양을 깨므로 공백으로 바꾼다.
    let message: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let prefix = format!("{BASE_TOOLTIP}\n마지막 이벤트: ");
    let suffix = format!(" ({time})");
    let room = MAX_TOOLTIP_UNITS.saturating_sub(units(&prefix) + units(&suffix));
    let message = shorten(&message, room);
    format!("{prefix}{message}{suffix}")
}

/// `text`를 UTF-16 기준 `max` 단위 안으로 줄인다. 줄이면 끝에 `…`를 붙인다.
pub fn shorten(text: &str, max: usize) -> String {
    if units(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    for c in text.chars() {
        if units(&out) + c.len_utf16() + 1 > max {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}
