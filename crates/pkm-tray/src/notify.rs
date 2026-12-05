//! 지속(reminder) 토스트와 대체 창. (작업 카드 11 기준 6, TRD 4장 알림 요구사항)
//! 토스트는 닫거나 버튼을 누를 때까지 남는다(`scenario = reminder`, 버튼 [재개] [확인]).
//! 토스트를 띄울 수 없으면(알림 꺼짐, 집중 모드, 바로가기 없음 등) 같은 내용을 egui 항상 위 창으로 보여 준다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri_winrt_notification::{Scenario, Toast, ToastDismissalReason};
use windows::core::HSTRING;
use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};

use crate::log::{display_path, log, log_event};
use crate::shortcut;
use crate::ui::UiHandle;

/// 앱 사용자 모델 ID. 시작 메뉴 바로가기에 같은 값을 넣는다.
pub const AUMID: &str = "PKMSync.FocusTimer.TraySpike";
const SHORTCUT_NAME: &str = "PKM Sync 포커스 타이머 (시험)";

/// 이번 실행에서 바로가기를 처음 만들었는지. 그렇다면 첫 토스트 실패 때 잠깐 기다렸다가 다시 시도한다.
static SHORTCUT_NEW: AtomicBool = AtomicBool::new(false);
/// 바로가기를 처음 만든 실행에서 토스트 표시를 다시 시도하는 횟수와 간격.
const FIRST_RUN_RETRIES: u32 = 2;
const FIRST_RUN_RETRY_WAIT: Duration = Duration::from_secs(1);

/// 시작 메뉴 바로가기를 준비한다. 실패해도 프로그램은 계속 돈다(토스트가 안 뜰 수 있어 대체 창을 쓴다).
pub fn prepare() {
    match shortcut::ensure(AUMID, SHORTCUT_NAME) {
        Ok((path, newly_created)) => {
            SHORTCUT_NEW.store(newly_created, Ordering::SeqCst);
            let state = if newly_created {
                "새로 만듦"
            } else {
                "이미 있음"
            };
            log(format!(
                "토스트용 바로가기 준비({state}): {}",
                display_path(&path)
            ));
        }
        Err(e) => log(format!("토스트용 바로가기 준비 실패: {e}")),
    }
}

/// 알림을 띄운다. 토스트가 실패하면 대체 창을 쓴다.
pub fn show_reminder(ui: &UiHandle, title: &str, text: &str) {
    match try_toast_with_retry(title, text) {
        Ok(()) => log_event(format!("토스트 표시: {title}")),
        Err(reason) => {
            log_event(format!("토스트 실패, 대체 창 사용: {title}"));
            log(format!("토스트 실패 이유: {reason}"));
            ui.show_fallback(title, text);
        }
    }
}

/// 바로가기를 이번 실행에서 처음 만들었다면, 표시 호출이 실패해도 잠깐 기다렸다가 다시 시도한다.
/// 알림이 꺼져 있는 경우처럼 다시 해도 소용없는 실패는 바로 돌려준다.
fn try_toast_with_retry(title: &str, text: &str) -> Result<(), String> {
    let retries = if SHORTCUT_NEW.load(Ordering::SeqCst) {
        FIRST_RUN_RETRIES
    } else {
        0
    };
    let mut attempt = 0;
    loop {
        match try_toast(title, text) {
            Err(ToastError::Show(reason)) if attempt < retries => {
                attempt += 1;
                log(format!(
                    "토스트 표시 실패, 바로가기를 방금 만들어서 {}초 뒤 다시 시도({attempt}/{retries}): {reason}",
                    FIRST_RUN_RETRY_WAIT.as_secs()
                ));
                std::thread::sleep(FIRST_RUN_RETRY_WAIT);
            }
            Err(ToastError::Show(reason) | ToastError::Disabled(reason)) => return Err(reason),
            Ok(()) => return Ok(()),
        }
    }
}

/// 토스트를 못 띄운 이유의 갈래. 표시 호출 실패만 다시 시도할 가치가 있다.
enum ToastError {
    Disabled(String),
    Show(String),
}

fn try_toast(title: &str, text: &str) -> Result<(), ToastError> {
    // 설정을 읽지 못하는 경우(처음 등록되는 앱 등)에는 일단 표시를 시도하고, 표시가 실패하면 대체 창을 쓴다.
    match ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
        .and_then(|notifier| notifier.Setting())
    {
        Ok(NotificationSetting::Enabled) => {}
        Ok(setting) => {
            return Err(ToastError::Disabled(format!(
                "알림이 꺼져 있음: {}",
                setting_name(setting)
            )))
        }
        // windows 오류는 HRESULT(0x...)를 함께 보여 준다.
        Err(e) => log(format!("알림 설정 확인 실패, 표시를 시도합니다: {e}")),
    }
    Toast::new(AUMID)
        .title(title)
        .text1(text)
        .scenario(Scenario::Reminder)
        .add_button("재개", "resume")
        .add_button("확인", "ok")
        .on_activated(|action| {
            log(format!(
                "토스트 버튼: {}",
                action.as_deref().unwrap_or("(본문 클릭)")
            ));
            Ok(())
        })
        .on_dismissed(|reason| {
            let name = match reason {
                Some(ToastDismissalReason::UserCanceled) => "사용자가 닫음",
                Some(ToastDismissalReason::ApplicationHidden) => "프로그램이 숨김",
                Some(ToastDismissalReason::TimedOut) => "시간 초과",
                _ => "알 수 없음",
            };
            log(format!("토스트 닫힘: {name}"));
            Ok(())
        })
        .show()
        .map_err(|e| ToastError::Show(format!("토스트 표시 실패: {e} / {e:?}")))
}

fn setting_name(setting: NotificationSetting) -> &'static str {
    match setting {
        NotificationSetting::DisabledForApplication => "이 프로그램의 알림 끔",
        NotificationSetting::DisabledForUser => "사용자 설정으로 알림 끔",
        NotificationSetting::DisabledByGroupPolicy => "그룹 정책으로 알림 끔",
        NotificationSetting::DisabledByManifest => "매니페스트로 알림 끔",
        _ => "알 수 없음",
    }
}
