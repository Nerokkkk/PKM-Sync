//! `UiRequest` → 화면 명령 변환, 툴팁 문구, 다른 할 일 시작 질문. 윈도우와 무관한 순수 로직. (작업 카드 14 기준 3·5·6·7)

use focus_timer::service::{TimerStatus, UiRequest};
use focus_timer::state_machine::{Notice, PauseReason, TimerEvent};
use pkm_core::source::Task;

use crate::confirm_state::ConfirmDialog;
use crate::tooltip::{shorten, units, MAX_TOOLTIP_UNITS};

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
        format!(
            "현재 작업을 종료하고 [{}]을(를) 시작할까요?",
            self.next.title
        )
    }

    /// [예]면 `StopAndStart(새 할 일)`, [아니오]면 아무것도 보내지 않는다.
    pub fn answer(&self, yes: bool) -> Option<TimerEvent> {
        yes.then(|| TimerEvent::StopAndStart(self.next.clone()))
    }
}

/// 서비스가 돌려준 UI 요청 하나를 화면 명령으로 바꾼다.
/// 시작 점검의 복구 확인(`ReviewRecovered`)은 다음 카드에서 다루므로 지금은 화면에 아무것도 하지 않는다.
pub fn to_screen(request: UiRequest) -> Vec<ScreenCommand> {
    let toast = |text: String, persistent: bool| vec![ScreenCommand::Toast { text, persistent }];
    match request {
        UiRequest::ShowNotice { notice, persistent } => toast(notice_text(&notice), persistent),
        UiRequest::OpenConfirmDialog(request) => {
            vec![ScreenCommand::OpenConfirm(ConfirmDialog::new(request))]
        }
        UiRequest::FocusConfirmDialog => vec![ScreenCommand::FocusConfirm],
        UiRequest::AskStopAndStart(next) => {
            vec![ScreenCommand::AskSwitch(SwitchQuestion { next })]
        }
        UiRequest::UpdateStatus(status) => vec![ScreenCommand::SetStatus(status)],
        UiRequest::ShortSessionsDiscarded(sessions) => toast(
            format!(
                "1분 미만이라 기록하지 않은 이전 세션이 {}건 있습니다",
                sessions.len()
            ),
            false,
        ),
        UiRequest::ReviewRecovered(_) => Vec::new(),
        UiRequest::RecoveryFirst { pending } => {
            toast(format!("이전 세션 {pending}건을 먼저 확인해 주세요"), true)
        }
        UiRequest::RecordFailed { message } => {
            toast(format!("기록하지 못했습니다: {message}"), true)
        }
    }
}

/// 지속 알림에 [재개] 버튼을 달아야 하는지: 일시정지를 알리는 지속 알림만 해당한다.
/// 다른 지속 알림(기록 실패, 이전 세션 먼저 확인 등)에서는 [재개]가 할 일이 없으므로 달지 않는다.
pub fn has_resume_button(request: &UiRequest) -> bool {
    matches!(
        request,
        UiRequest::ShowNotice {
            notice: Notice::AutoPaused { .. } | Notice::StillPaused { .. },
            persistent: true,
        }
    )
}

/// 일시정지·재개 상태 알림인지. 이 알림이 닫히면 일시정지/재개 단축키 잠금이 풀린다.
pub fn is_pause_resume_notice(request: &UiRequest) -> bool {
    matches!(
        request,
        UiRequest::ShowNotice {
            notice: Notice::Paused { .. } | Notice::Resumed { .. },
            persistent: false,
        }
    )
}

fn notice_text(notice: &Notice) -> String {
    match notice {
        Notice::NoActiveSession => "진행 중인 작업 없음".into(),
        Notice::ShortSessionDiscarded => "1분 미만이라 기록하지 않았습니다".into(),
        Notice::AutoPaused { reason, task_title } => {
            format!("{}: 일시정지됨 - {task_title}", pause_reason_text(*reason))
        }
        Notice::StillPaused { task_title } => format!("일시정지 중: {task_title}"),
        Notice::Started { task_title } => format!("{task_title} 시작"),
        Notice::Paused {
            task_title,
            minutes,
        } => format!("{task_title} 일시정지 (작업 {minutes}분)"),
        Notice::Resumed { task_title } => format!("{task_title} 재개"),
        Notice::Stopped { task_title } => format!("{task_title} 종료 - 기록을 확인해 주세요"),
    }
}

fn pause_reason_text(reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::Manual => "직접 일시정지",
        PauseReason::Lock => "화면 잠금",
        PauseReason::ScreenSaver => "화면 보호기",
        PauseReason::Sleep => "절전",
        PauseReason::Idle => "입력 없음",
    }
}

/// 트레이 툴팁 문구: 상태, 할 일 이름, 경과 시간(분). 윈도우 툴팁 한도(127글자, UTF-16)를 넘지 않는다.
/// `elapsed_seconds`는 일시정지를 뺀 경과 시간 (Idle이면 무시).
/// 한도를 넘으면 할 일 이름을 줄이고 상태와 경과 시간은 남긴다.
pub fn timer_tooltip(status: &TimerStatus, elapsed_seconds: i64) -> String {
    let (label, title) = match status {
        TimerStatus::Idle => return "PKM Sync: 진행 중인 작업 없음".into(),
        TimerStatus::Running { task_title } => ("진행 중", task_title),
        TimerStatus::Paused { task_title } => ("일시정지", task_title),
        TimerStatus::Confirming { task_title } => ("기록 확인 중", task_title),
    };
    let prefix = format!("{label}: ");
    let suffix = format!(" ({}분)", elapsed_seconds.max(0) / 60);
    // 줄바꿈 같은 제어 문자는 툴팁 모양을 깨므로 공백으로 바꾼다.
    let title: String = title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let room = MAX_TOOLTIP_UNITS.saturating_sub(units(&prefix) + units(&suffix));
    format!("{prefix}{}{suffix}", shorten(&title, room))
}
