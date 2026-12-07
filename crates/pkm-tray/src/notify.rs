//! 지속(reminder) 토스트와 대체 창. (작업 카드 11 기준 6, TRD 4장 알림 요구사항)
//! 토스트는 닫거나 버튼을 누를 때까지 남는다(`scenario = reminder`). 버튼은 [확인]이고,
//! 일시정지를 알리는 지속 알림에만 [재개]가 더해져 누르면 타이머를 재개한다.
//! 토스트를 띄울 수 없으면(알림 꺼짐, 집중 모드, 바로가기 없음 등) 같은 내용을 egui 항상 위 창으로 보여 준다.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri_winrt_notification::{Scenario, Toast, ToastDismissalReason};
use windows::core::HSTRING;
use windows::UI::Notifications::{NotificationSetting, ToastNotificationManager};

use crate::log::{display_path, log, log_event};
use crate::pause_gate::NoticeTag;
use crate::shortcut::{self, ComGuard};
use crate::timer_worker::{WorkerRequest, WorkerSender};
use crate::toast_policy::{
    next_step, retries_allowed, take_first_run, FailureKind, Step, RETRY_WAIT,
};
use crate::ui::{UiHandle, UiRemote};
use focus_timer::state_machine::TimerEvent;

/// 앱 사용자 모델 ID. 시작 메뉴 바로가기에 같은 값을 넣는다.
pub const AUMID: &str = "PKMSync.FocusTimer.TraySpike";
const SHORTCUT_NAME: &str = "PKM Sync 포커스 타이머 (시험)";

/// 이번 실행에서 바로가기를 처음 만들었는지. 첫 알림 시도에서 내려 두고, 그때만 표시 실패를 다시 시도한다.
static SHORTCUT_NEW: AtomicBool = AtomicBool::new(false);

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

/// 알림 모양. 버튼이 실제로 하는 일이 있을 때만 버튼을 단다.
#[derive(Clone)]
pub enum ToastKind {
    /// 잠깐 보이는 일반 알림 (버튼 없음).
    Plain,
    /// 일반 알림이고, 닫히면(닫기·시간 초과·숨김) 번호표에 알린다 (일시정지·재개 알림).
    Tracked(NoticeTag),
    /// 닫을 때까지 남는 알림. 버튼은 닫기뿐인 [확인].
    Persistent,
    /// 일시정지를 알리는 지속 알림. [재개]를 누르면 `Resume`을 보낸다.
    PersistentResumable(WorkerSender),
}

/// 알림을 띄운다. 메인 메시지 루프를 막지 않는다.
/// 첫 시도는 호출한 스레드에서 한 번만 하고, 바로가기를 방금 만들어 다시 시도해야 하면 기다림은 백그라운드 스레드가 맡는다.
/// 끝내 못 띄우면 대체 창을 UI 채널로 연다.
pub fn show_reminder(ui: &UiHandle, title: &str, text: &str) {
    show_toast(ui, title, text, ToastKind::Persistent);
}

/// `kind`에 따라 일반 알림이나 지속 알림을 띄운다. 나머지는 `show_reminder`와 같다.
pub fn show_toast(ui: &UiHandle, title: &str, text: &str, kind: ToastKind) {
    // 첫 시도에서 표시를 내려, 이후 알림은 재시도 없이 바로 판단한다.
    let retries = retries_allowed(take_first_run(&SHORTCUT_NEW));
    match try_toast(title, text, &kind) {
        Ok(()) => log_event(format!("토스트 표시: {title}")),
        Err(failure) => {
            if next_step(failure.kind(), 0, retries) == Step::Retry {
                spawn_retry(
                    ui.remote(),
                    title.to_string(),
                    text.to_string(),
                    failure,
                    retries,
                    kind,
                );
            } else {
                fall_back(&ui.remote(), title, text, &kind, &failure.reason);
            }
        }
    }
}

/// 다시 시도할 때마다 기다리는 백그라운드 스레드를 시작한다.
fn spawn_retry(
    ui: UiRemote,
    title: String,
    text: String,
    first: ToastError,
    retries: u32,
    kind: ToastKind,
) {
    let spawned = std::thread::Builder::new()
        .name("toast-retry".into())
        .spawn(move || retry_loop(&ui, &title, &text, first, retries, &kind));
    if let Err(e) = spawned {
        log(format!("토스트 재시도 스레드 시작 실패: {e}"));
    }
}

fn retry_loop(
    ui: &UiRemote,
    title: &str,
    text: &str,
    first: ToastError,
    retries: u32,
    kind: &ToastKind,
) {
    // 이 스레드에서 토스트(WinRT)를 부르려면 COM 초기화가 필요하다.
    let _com = ComGuard::init_multithreaded();
    let mut failure = first;
    let mut done = 0;
    while next_step(failure.kind(), done, retries) == Step::Retry {
        done += 1;
        log(format!(
            "토스트 표시 실패, 바로가기를 방금 만들어서 {}초 뒤 다시 시도({done}/{retries}): {}",
            RETRY_WAIT.as_secs(),
            failure.reason
        ));
        std::thread::sleep(RETRY_WAIT);
        match try_toast(title, text, kind) {
            Ok(()) => {
                log_event(format!("토스트 표시(재시도 {done}번째): {title}"));
                return;
            }
            Err(next) => failure = next,
        }
    }
    fall_back(ui, title, text, kind, &failure.reason);
}

fn fall_back(ui: &UiRemote, title: &str, text: &str, kind: &ToastKind, reason: &str) {
    log_event(format!("토스트 실패, 대체 창 사용: {title}"));
    log(format!("토스트 실패 이유: {reason}"));
    match kind {
        ToastKind::Tracked(tag) => ui.show_tracked_fallback(title, text, tag.clone()),
        _ => ui.show_fallback(title, text),
    }
}

/// 토스트를 못 띄운 이유. 표시 호출 실패만 다시 시도할 가치가 있다.
struct ToastError {
    disabled: bool,
    reason: String,
}

impl ToastError {
    fn kind(&self) -> FailureKind {
        if self.disabled {
            FailureKind::Disabled
        } else {
            FailureKind::Show
        }
    }
}

fn try_toast(title: &str, text: &str, kind: &ToastKind) -> Result<(), ToastError> {
    // 설정을 읽지 못하는 경우(처음 등록되는 앱 등)에는 일단 표시를 시도하고, 표시가 실패하면 대체 창을 쓴다.
    match ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))
        .and_then(|notifier| notifier.Setting())
    {
        Ok(NotificationSetting::Enabled) => {}
        Ok(setting) => {
            return Err(ToastError {
                disabled: true,
                reason: format!("알림이 꺼져 있음: {}", setting_name(setting)),
            });
        }
        // windows 오류는 HRESULT(0x...)를 함께 보여 준다.
        Err(e) => log(format!("알림 설정 확인 실패, 표시를 시도합니다: {e}")),
    }
    let mut toast = Toast::new(AUMID);
    toast = toast.title(title).text1(text);
    let resumer = match kind {
        ToastKind::Plain | ToastKind::Tracked(_) => None,
        ToastKind::Persistent => {
            toast = toast.scenario(Scenario::Reminder).add_button("확인", "ok");
            None
        }
        ToastKind::PersistentResumable(sender) => {
            toast = toast
                .scenario(Scenario::Reminder)
                .add_button("재개", "resume")
                .add_button("확인", "ok");
            Some(sender.clone())
        }
    };
    let tag = match kind {
        ToastKind::Tracked(tag) => Some(tag.clone()),
        _ => None,
    };
    // 본문을 눌러 닫으면 닫힘 이벤트 대신 누름 이벤트가 온다.
    let clicked_tag = tag.clone();
    toast
        .on_activated(move |action| {
            if let Some(tag) = &clicked_tag {
                tag.close();
            }
            log(format!(
                "토스트 버튼: {}",
                action.as_deref().unwrap_or("(본문 클릭)")
            ));
            // [재개]만 할 일이 있다. [확인]은 알림을 닫을 뿐이다.
            if let (Some(sender), Some("resume")) = (&resumer, action.as_deref()) {
                if sender
                    .send(WorkerRequest::Event(TimerEvent::Resume))
                    .is_err()
                {
                    log("타이머 워커가 이미 끝나 재개하지 못했습니다");
                }
            }
            Ok(())
        })
        .on_dismissed(move |reason| {
            if let Some(tag) = &tag {
                tag.close();
            }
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
        .map_err(|e| ToastError {
            disabled: false,
            reason: format!("토스트 표시 실패: {e} / {e:?}"),
        })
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
