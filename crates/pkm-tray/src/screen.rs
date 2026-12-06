//! `UiRequest` → 화면 명령 변환, 툴팁 문구, 다른 할 일 시작 질문. 윈도우와 무관한 순수 로직. (작업 카드 14 기준 3·5·6·7)

use focus_timer::service::{TimerStatus, UiRequest};
use focus_timer::state_machine::TimerEvent;
use pkm_core::source::Task;

use crate::confirm_state::ConfirmDialog;

/// 화면(트레이·팝업·알림)이 할 일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenCommand {
    /// 알림. `persistent`면 닫을 때까지 남는 알림.
    Toast { text: String, persistent: bool },
    /// 확인 팝업 열기.
    OpenConfirm(ConfirmDialog),
    /// 확인 팝업을 앞으로.
    FocusConfirm,
    /// "현재 작업을 종료하고 [새 할 일]을 시작할까요?" 질문 창.
    AskSwitch(SwitchQuestion),
    /// 트레이 툴팁·아이콘 상태.
    SetStatus(TimerStatus),
}

/// 진행 중에 다른 할 일을 골랐을 때의 질문.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchQuestion {
    pub next: Task,
}

impl SwitchQuestion {
    /// "현재 작업을 종료하고 [새 할 일]을 시작할까요?"
    pub fn text(&self) -> String {
        todo!("구현: 개발자")
    }

    /// [예]면 `StopAndStart(새 할 일)`, [아니오]면 아무것도 보내지 않는다.
    pub fn answer(&self, _yes: bool) -> Option<TimerEvent> {
        todo!("구현: 개발자")
    }
}

/// 서비스가 돌려준 UI 요청 하나를 화면 명령으로 바꾼다.
pub fn to_screen(_request: UiRequest) -> Vec<ScreenCommand> {
    todo!("구현: 개발자")
}

/// 트레이 툴팁 문구: 상태, 할 일 이름, 경과 시간(분). 윈도우 툴팁 한도(127글자, UTF-16)를 넘지 않는다.
/// `elapsed_seconds`는 일시정지를 뺀 경과 시간 (Idle이면 무시).
pub fn timer_tooltip(_status: &TimerStatus, _elapsed_seconds: i64) -> String {
    todo!("구현: 개발자")
}
