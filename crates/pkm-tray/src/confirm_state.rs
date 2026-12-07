//! 확인 팝업 상태: 질문 문구, 완료 체크박스, [기록] [수정] [버리기] [취소], 1분 미만 팝업, 분 입력 검증. 순수 로직. (작업 카드 14 기준 4·7)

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
    /// 1분 미만 팝업에서 [수정] 없이 확정하려 함.
    NeedsEdit,
}

impl fmt::Display for MinutesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("분을 입력해 주세요."),
            Self::NeedsEdit => f.write_str("기록하려면 [수정]을 눌러 분을 입력해 주세요."),
            Self::NotNumber => f.write_str("분은 1 이상의 정수로 입력해 주세요."),
            Self::OutOfRange => write!(
                f,
                "분은 1분 이상 {MAX_MINUTES}분(하루) 이하로 입력해 주세요."
            ),
        }
    }
}

/// 확인 팝업의 버튼 (작업 카드 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmButton {
    Record,
    Edit,
    /// 일반: [버리기], 1분 미만: [저장 안 하고 종료]. 둘 다 `discard()`.
    Discard,
    Cancel,
}

/// 수정 분의 최댓값 (하루).
pub const MAX_MINUTES: u32 = 1440;

/// 이 초 미만이면 "1분 미만" 팝업.
const SHORT_SECONDS: i64 = 60;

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

    /// "[할 일] 실제 작업시간 N분을 기록할까요?" 1분 미만이면 고쳐 기록할지 그냥 끝낼지 묻는다.
    pub fn question(&self) -> String {
        if self.is_short() {
            return format!(
                "{}: 작업시간이 1분 미만입니다. 시간을 고쳐 기록할까요, 저장하지 않고 끝낼까요?",
                self.request.task.title
            );
        }
        format!(
            "{}: 실제 작업시간 {}분을 기록할까요?",
            self.request.task.title, self.request.minutes
        )
    }

    /// 작업시간이 1분 미만인 종료인지 (작업 카드 20). 이때는 질문·버튼이 다르다.
    pub fn is_short(&self) -> bool {
        self.request.active_seconds < SHORT_SECONDS
    }

    /// 보여 줄 버튼과 순서. 일반: [기록] [수정] [버리기] [취소], 1분 미만: [수정] [저장 안 하고 종료] [취소].
    /// 1분 미만이라도 [수정]으로 분 입력칸을 연 뒤에는 그 분을 확정할 [기록]이 앞에 붙는다.
    pub fn buttons(&self) -> Vec<ConfirmButton> {
        use ConfirmButton::{Cancel, Discard, Edit, Record};
        if self.is_short() && self.edit.is_none() {
            vec![Edit, Discard, Cancel]
        } else {
            vec![Record, Edit, Discard, Cancel]
        }
    }

    /// 버튼 문구.
    pub fn button_label(&self, button: ConfirmButton) -> &'static str {
        match button {
            ConfirmButton::Record => "기록",
            ConfirmButton::Edit => "수정",
            ConfirmButton::Discard if self.is_short() => "저장 안 하고 종료",
            ConfirmButton::Discard => "버리기",
            ConfirmButton::Cancel => "취소",
        }
    }

    /// 완료 체크박스 문구.
    pub fn complete_label(&self) -> &'static str {
        if self.request.is_recurring {
            "이번 회차 완료"
        } else {
            "Todoist 할 일도 완료 처리"
        }
    }

    /// [기록]: 계산값으로 확정.
    pub fn record(&self) -> TimerEvent {
        self.confirm(self.request.minutes)
    }

    /// [기록] 클릭: Enter와 같은 경로 (수정 중이면 입력한 분, 아니면 계산값). 입력이 잘못되면 오류.
    pub fn record_button(&self) -> Result<TimerEvent, MinutesError> {
        self.enter()
    }

    /// [취소]: 종료를 취소하고 진행 중(또는 일시정지)으로 돌아간다.
    pub fn cancel(&self) -> TimerEvent {
        TimerEvent::Cancel
    }

    /// [버리기].
    pub fn discard(&self) -> TimerEvent {
        TimerEvent::Discard
    }

    /// [수정]: 계산값이 미리 채워진 분 입력칸을 연다.
    pub fn start_edit(&mut self) {
        self.edit = Some(self.request.minutes.to_string());
    }

    /// Enter: 수정 중이면 입력한 분으로, 아니면 [기록]과 같다. 입력이 잘못되면 오류(팝업은 그대로).
    /// 1분 미만 팝업은 [수정] 없이는 확정하지 않는다.
    pub fn enter(&self) -> Result<TimerEvent, MinutesError> {
        match &self.edit {
            Some(text) => parse_minutes(text).map(|minutes| self.confirm(minutes)),
            None if self.is_short() => Err(MinutesError::NeedsEdit),
            None => Ok(self.record()),
        }
    }

    fn confirm(&self, minutes: u32) -> TimerEvent {
        TimerEvent::Confirm {
            minutes,
            complete: self.complete,
        }
    }
}

/// 분 입력칸의 글자를 검사한다. 앞뒤 공백은 무시한다.
pub fn parse_minutes(text: &str) -> Result<u32, MinutesError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(MinutesError::Empty);
    }
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return Err(MinutesError::NotNumber);
    }
    // 숫자만 있으므로 실패는 너무 큰 값뿐이다.
    match text.parse::<u32>() {
        Ok(minutes) if (1..=MAX_MINUTES).contains(&minutes) => Ok(minutes),
        _ => Err(MinutesError::OutOfRange),
    }
}
