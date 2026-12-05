//! 지속(reminder) 토스트와 대체 창. (작업 카드 11 기준 6, TRD 4장 알림 요구사항)
//! 토스트는 닫거나 버튼을 누를 때까지 남는다(`scenario = reminder`, 버튼 [재개] [확인]).
//! 토스트를 띄울 수 없으면(알림 꺼짐, 집중 모드, 바로가기 없음 등) 같은 내용을 egui 항상 위 창으로 보여 준다.

use tauri_winrt_notification::{Scenario, Toast, ToastDismissalReason};
use windows::core::HSTRING;
use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};

use crate::log::{display_path, log};
use crate::shortcut;
use crate::ui::UiHandle;

/// 앱 사용자 모델 ID. 시작 메뉴 바로가기에 같은 값을 넣는다.
pub const AUMID: &str = "PKMSync.FocusTimer.TraySpike";
const SHORTCUT_NAME: &str = "PKM Sync 포커스 타이머 (시험)";

/// 시작 메뉴 바로가기를 준비한다. 실패해도 프로그램은 계속 돈다(토스트가 안 뜰 수 있어 대체 창을 쓴다).
pub fn prepare() {
    match shortcut::ensure(AUMID, SHORTCUT_NAME) {
        Ok(path) => log(format!("토스트용 바로가기 준비: {}", display_path(&path))),
        Err(e) => log(format!("토스트용 바로가기 준비 실패: {e}")),
    }
}

/// 알림을 띄운다. 토스트가 실패하면 대체 창을 쓴다.
pub fn show_reminder(ui: &UiHandle, title: &str, text: &str) {
    match try_toast(title, text) {
        Ok(()) => log(format!("토스트 표시: {title}")),
        Err(reason) => {
            log(format!("토스트 실패({reason}): 대체 창 사용"));
            ui.show_fallback(title, text);
        }
    }
}

fn try_toast(title: &str, text: &str) -> Result<(), String> {
    // 설정을 읽지 못하는 경우(처음 등록되는 앱 등)에는 일단 표시를 시도하고, 표시가 실패하면 대체 창을 쓴다.
    match ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
        .and_then(|notifier| notifier.Setting())
    {
        Ok(NotificationSetting::Enabled) => {}
        Ok(setting) => return Err(format!("알림이 꺼져 있음: {}", setting_name(setting))),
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
        .map_err(|e| format!("토스트 표시 실패: {e}"))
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
