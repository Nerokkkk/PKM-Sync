//! 트레이 툴팁 "마지막 이벤트" 문구 테스트. (작업 카드 11, Master 수동 점검 결과 반영)

use pkm_tray::tooltip::{build_tooltip, BASE_TOOLTIP, MAX_TOOLTIP_UNITS};

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

#[test]
fn without_event_shows_only_program_name() {
    assert_eq!(build_tooltip(None), BASE_TOOLTIP);
}

#[test]
fn with_event_shows_message_and_time_under_name() {
    let text = build_tooltip(Some(("단축키: 시작", "09:05:03")));
    assert_eq!(
        text,
        format!("{BASE_TOOLTIP}\n마지막 이벤트: 단축키: 시작 (09:05:03)")
    );
}

#[test]
fn typical_events_fit_without_shortening() {
    for message in [
        "단축키: 일시정지/재개",
        "세션: 잠금(WTS_SESSION_LOCK)",
        "전원: 복귀(PBT_APMRESUMEAUTOMATIC)",
        "화면 보호기 시작",
        "트레이 메뉴: 끝내기",
    ] {
        let text = build_tooltip(Some((message, "23:59:59")));
        assert!(text.contains(message), "{message}가 줄어듦: {text}");
        assert!(units(&text) <= MAX_TOOLTIP_UNITS);
    }
}

#[test]
fn long_message_is_shortened_within_limit() {
    let long = "가".repeat(300);
    let text = build_tooltip(Some((&long, "12:00:00")));
    assert!(units(&text) <= MAX_TOOLTIP_UNITS, "{}", units(&text));
    assert!(text.contains('…'));
    assert!(text.ends_with(" (12:00:00)"), "시각이 잘림: {text}");
}

#[test]
fn shortening_never_splits_a_surrogate_pair() {
    // 이모지는 UTF-16으로 두 단위다. 어디서 잘려도 올바른 문자열이어야 한다.
    for count in 1..120 {
        let message = "😀".repeat(count);
        let text = build_tooltip(Some((&message, "01:02:03")));
        assert!(
            units(&text) <= MAX_TOOLTIP_UNITS,
            "{count}개: {}",
            units(&text)
        );
    }
}

#[test]
fn control_characters_become_spaces() {
    let text = build_tooltip(Some(("가\n나\t다", "01:02:03")));
    assert!(text.contains("가 나 다"));
    // 첫 줄과 둘째 줄 사이의 줄바꿈 하나만 남는다.
    assert_eq!(text.matches('\n').count(), 1);
}
