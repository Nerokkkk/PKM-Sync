//! UI 스레드의 창 상태와 명령 처리. egui와 윈도우에 기대지 않는 순수 로직이라 테스트할 수 있다. (작업 카드 11 리뷰 수정)

use std::sync::mpsc::Receiver;

use focus_timer::service::TimerStatus;

use crate::confirm_state::ConfirmDialog;
use crate::pause_gate::NoticeTag;
use crate::screen::SwitchQuestion;

/// 창을 닫은 뒤 egui가 닫힌 창을 정리하도록 더 그려야 하는 횟수.
/// 닫는 쪽 프레임에서는 창을 보여 주는 호출이 빠진 채 한 번은 더 그려야 운영체제 창이 사라진다.
pub const CLEANUP_FRAMES: u8 = 3;

/// UI 스레드에 보내는 요청.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiCommand {
    OpenPicker,
    OpenTokenSettings,
    /// 기록 확인 팝업 열기 (이미 떠 있으면 새 내용으로 바꾼다).
    OpenConfirm(ConfirmDialog),
    /// 기록 확인 팝업을 앞으로 (떠 있을 때만).
    FocusConfirm,
    /// "현재 작업을 종료하고 [새 할 일]을 시작할까요?" 질문 창 열기.
    AskSwitch(SwitchQuestion),
    Fallback {
        title: String,
        text: String,
    },
    /// 대체 창과 같고, 닫으면 번호표에 알린다 (일시정지·재개 알림).
    TrackedFallback {
        title: String,
        text: String,
        tag: NoticeTag,
    },
    /// 워커가 알린 타이머 상태. 확인 팝업은 상태가 Confirming을 벗어날 때 닫는다 (PR #16 리뷰 지적 3).
    Status(TimerStatus),
    Quit,
}

/// 명령을 처리한 결과. 로그에 남길 때 쓴다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    PickerOpened,
    PickerFocused,
    TokenSettingsOpened,
    TokenSettingsFocused,
    ConfirmOpened,
    ConfirmFocused,
    SwitchAsked,
    StatusUpdated,
    FallbackOpened(String),
    QuitRequested,
}

/// 토스트 대체 창 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackWindow {
    pub id: u64,
    pub title: String,
    pub text: String,
    /// 닫을 때 알릴 번호표 (일시정지·재개 알림만).
    pub tag: Option<NoticeTag>,
}

#[derive(Debug, Default)]
pub struct UiState {
    pub picker_open: bool,
    pub focus_picker: bool,
    pub token_open: bool,
    pub focus_token: bool,
    pub confirm: Option<ConfirmDialog>,
    pub focus_confirm: bool,
    pub switch: Option<SwitchQuestion>,
    /// 질문 창이 열릴 때 한 번만 앞으로 가져오게 하는 표시.
    pub focus_switch: bool,
    pub fallbacks: Vec<FallbackWindow>,
    pub quit_requested: bool,
    next_id: u64,
    cleanup_frames: u8,
}

impl UiState {
    pub fn apply(&mut self, command: UiCommand) -> Applied {
        match command {
            UiCommand::OpenPicker => {
                let already_open = self.picker_open;
                self.focus_picker = already_open;
                self.picker_open = true;
                if already_open {
                    Applied::PickerFocused
                } else {
                    Applied::PickerOpened
                }
            }
            UiCommand::OpenTokenSettings => {
                let already_open = self.token_open;
                self.focus_token = already_open;
                self.token_open = true;
                if already_open {
                    Applied::TokenSettingsFocused
                } else {
                    Applied::TokenSettingsOpened
                }
            }
            UiCommand::OpenConfirm(dialog) => {
                self.confirm = Some(dialog);
                self.focus_confirm = true;
                Applied::ConfirmOpened
            }
            UiCommand::FocusConfirm => {
                self.focus_confirm = self.confirm.is_some();
                Applied::ConfirmFocused
            }
            UiCommand::AskSwitch(question) => {
                self.switch = Some(question);
                self.focus_switch = true;
                Applied::SwitchAsked
            }
            UiCommand::Fallback { title, text } => self.open_fallback(title, text, None),
            UiCommand::TrackedFallback { title, text, tag } => {
                self.open_fallback(title, text, Some(tag))
            }
            UiCommand::Status(status) => {
                // 확인 팝업은 [기록]·[버리기]가 받아들여져 상태가 확인 대기를 벗어날 때 닫는다.
                // 기록이 실패하면 상태가 그대로라 팝업이 남아 다시 누를 수 있다.
                if !matches!(status, TimerStatus::Confirming { .. }) {
                    self.close_confirm();
                }
                Applied::StatusUpdated
            }
            UiCommand::Quit => {
                self.quit_requested = true;
                Applied::QuitRequested
            }
        }
    }

    fn open_fallback(&mut self, title: String, text: String, tag: Option<NoticeTag>) -> Applied {
        self.next_id += 1;
        self.fallbacks.push(FallbackWindow {
            id: self.next_id,
            title: title.clone(),
            text,
            tag,
        });
        Applied::FallbackOpened(title)
    }

    /// 채널에 밀려 있는 명령을 도착한 순서대로 모두 처리한다.
    /// UI 스레드가 막 시작해 아직 그릴 준비가 안 됐을 때 온 명령도 여기서 빠짐없이 처리된다.
    pub fn apply_pending(&mut self, rx: &Receiver<UiCommand>) -> Vec<Applied> {
        let mut applied = Vec::new();
        while let Ok(command) = rx.try_recv() {
            applied.push(self.apply(command));
        }
        applied
    }

    pub fn has_windows(&self) -> bool {
        self.picker_open
            || self.token_open
            || self.confirm.is_some()
            || self.switch.is_some()
            || !self.fallbacks.is_empty()
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
    }

    pub fn close_confirm(&mut self) {
        self.confirm = None;
        self.focus_confirm = false;
    }

    pub fn close_switch(&mut self) {
        self.switch = None;
    }

    pub fn close_token(&mut self) {
        self.token_open = false;
    }

    pub fn close_fallbacks(&mut self, ids: &[u64]) {
        for tag in self
            .fallbacks
            .iter()
            .filter(|w| ids.contains(&w.id))
            .filter_map(|w| w.tag.as_ref())
        {
            tag.close();
        }
        self.fallbacks.retain(|w| !ids.contains(&w.id));
    }

    /// 숨긴 루트 창이 다음 프레임을 그려야 하는지. 프레임마다 한 번 부른다.
    /// 창이 열려 있는 동안은 계속 `true`이고, 마지막 창을 닫은 뒤에도 정리가 끝날 때까지 몇 번 더 `true`다.
    pub fn keep_painting(&mut self) -> bool {
        if self.has_windows() {
            self.cleanup_frames = CLEANUP_FRAMES;
            true
        } else if self.cleanup_frames > 0 {
            self.cleanup_frames -= 1;
            true
        } else {
            false
        }
    }
}
