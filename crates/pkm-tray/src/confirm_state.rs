//! 확인 팝업 상태: 질문 문구, 완료 체크박스, [기록] [수정] [버리기], 분 입력 검증. 순수 로직. (작업 카드 14 기준 4·7)

use std::fmt;

use focus_timer::state_machine::{ConfirmRequest, TimerEvent};

/// 수정한 분이 잘못됨.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinutesError {
    /// 빈 입력.
    Empty,
    /// 숫자가 아님 (음수, 소수 포함).
    NotNumber,
    /// 1분 미만이거나 하루(1440분)를 넘음.
    OutOfRange,
}

impl fmt::Display for MinutesError {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!("구현: 개발자")
    }
}

/// 수정 분의 최댓값 (하루).
pub const MAX_MINUTES: u32 = 1440;

/// 확인 팝업 하나의 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmDialog {
    pub request: ConfirmRequest,
    /// "Todoist 할 일도 완료 처리"(반복이면 "이번 회차 완료") 체크 여부.
    pub complete: bool,
    /// [수정]을 눌렀으면 분 입력칸의 글자.
    pub edit: Option<String>,
}

impl ConfirmDialog {
    pub fn new(request: ConfirmRequest) -> Self {
        Self {
            request,
            complete: false,
            edit: None,
        }
    }

    /// "[할 일] 실제 작업시간 N분을 기록할까요?"
    pub fn question(&self) -> String {
        todo!("구현: 개발자")
    }

    /// 완료 체크박스 문구.
    pub fn complete_label(&self) -> &'static str {
        todo!("구현: 개발자")
    }

    /// [기록]: 계산값으로 확정.
    pub fn record(&self) -> TimerEvent {
        todo!("구현: 개발자")
    }

    /// [버리기].
    pub fn discard(&self) -> TimerEvent {
        todo!("구현: 개발자")
    }

    /// [수정]: 계산값이 미리 채워진 분 입력칸을 연다.
    pub fn start_edit(&mut self) {
        todo!("구현: 개발자")
    }

    /// Enter: 수정 중이면 입력한 분으로, 아니면 [기록]과 같다. 입력이 잘못되면 오류(팝업은 그대로).
    pub fn enter(&self) -> Result<TimerEvent, MinutesError> {
        todo!("구현: 개발자")
    }
}

/// 분 입력칸의 글자를 검사한다. 앞뒤 공백은 무시한다.
pub fn parse_minutes(_text: &str) -> Result<u32, MinutesError> {
    todo!("구현: 개발자")
}
