//! 트레이 아이콘과 메뉴. (작업 카드 11 기준 3·6)
//! 메뉴 이벤트는 창 메시지 루프를 지나 채널로 오므로 `poll`로 가져간다.

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::comment_sender::tooltip_with_pending;
use crate::tooltip::{build_tooltip, BASE_TOOLTIP};

/// 트레이 메뉴에서 고른 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenPicker,
    ToastTest,
    OpenLog,
    OpenTokenSettings,
    Quit,
}

/// 트레이 아이콘. 떨어뜨리면 아이콘이 사라진다.
pub struct Tray {
    icon: TrayIcon,
    open_id: MenuId,
    toast_id: MenuId,
    log_id: MenuId,
    token_id: MenuId,
    quit_id: MenuId,
    /// 마지막으로 툴팁에 반영한 문구.
    shown_text: String,
}

/// 트레이 아이콘을 만든다. 메시지 루프가 도는 스레드에서 불러야 한다.
pub fn create() -> Result<Tray, String> {
    let open = MenuItem::new("선택 팝업 열기", true, None);
    let toast = MenuItem::new("지속 알림 시험", true, None);
    let open_log = MenuItem::new("로그 열기", true, None);
    let token = MenuItem::new("Todoist 토큰 설정", true, None);
    let quit = MenuItem::new("끝내기", true, None);
    let menu = Menu::new();
    menu.append_items(&[
        &open,
        &toast,
        &open_log,
        &token,
        &PredefinedMenuItem::separator(),
        &quit,
    ])
    .map_err(|e| format!("트레이 메뉴 만들기 실패: {e}"))?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(BASE_TOOLTIP)
        .with_icon(make_icon()?)
        .build()
        .map_err(|e| format!("트레이 아이콘 만들기 실패: {e}"))?;
    Ok(Tray {
        icon,
        open_id: open.id().clone(),
        toast_id: toast.id().clone(),
        log_id: open_log.id().clone(),
        token_id: token.id().clone(),
        quit_id: quit.id().clone(),
        shown_text: BASE_TOOLTIP.to_string(),
    })
}

impl Tray {
    /// 지금까지 도착한 메뉴 선택을 모두 가져간다.
    pub fn poll(&self) -> Vec<TrayCommand> {
        let mut commands = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if *event.id() == self.open_id {
                commands.push(TrayCommand::OpenPicker);
            } else if *event.id() == self.toast_id {
                commands.push(TrayCommand::ToastTest);
            } else if *event.id() == self.log_id {
                commands.push(TrayCommand::OpenLog);
            } else if *event.id() == self.token_id {
                commands.push(TrayCommand::OpenTokenSettings);
            } else if *event.id() == self.quit_id {
                commands.push(TrayCommand::Quit);
            }
        }
        commands
    }
}

impl Tray {
    /// 툴팁을 갱신한다. 타이머가 돌고 있으면(`timer`) 그 문구를, 아니면 "마지막 이벤트"를 보여 준다.
    /// 보내지 못한 기록(`pending`건)이 있으면 "미전송 N건"을 붙인다.
    /// 문구가 바뀌었을 때만 윈도우에 다시 쓴다. 트레이를 만든 스레드에서 부른다.
    pub fn refresh_tooltip(&mut self, timer: Option<&str>, pending: i64) {
        let text = match timer {
            Some(text) => text.to_string(),
            None => {
                let (_, last) = crate::log::last_event();
                build_tooltip(last.as_ref().map(|(m, t)| (m.as_str(), t.as_str())))
            }
        };
        let text = tooltip_with_pending(&text, pending);
        if text == self.shown_text {
            return;
        }
        if let Err(e) = self.icon.set_tooltip(Some(text.clone())) {
            crate::log::log(format!("툴팁 갱신 실패: {e}"));
        }
        self.shown_text = text;
    }
}

/// 32x32 둥근 아이콘을 코드로 그린다 (파일 없이): 청록 원에 흰 테두리.
fn make_icon() -> Result<Icon, String> {
    const SIZE: u32 = 32;
    let center = (SIZE as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let dist = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let pixel: [u8; 4] = if dist <= 11.0 {
                [0x1f, 0x9d, 0x8f, 0xff]
            } else if dist <= 14.5 {
                [0xff, 0xff, 0xff, 0xff]
            } else {
                [0, 0, 0, 0]
            };
            rgba.extend_from_slice(&pixel);
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|e| format!("트레이 아이콘 그리기 실패: {e}"))
}
