//! 트레이 아이콘과 메뉴. (작업 카드 11 기준 3·6)
//! 메뉴 이벤트는 창 메시지 루프를 지나 채널로 오므로 `poll`로 가져간다.

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// 트레이 메뉴에서 고른 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenPicker,
    ToastTest,
    Quit,
}

/// 트레이 아이콘. 떨어뜨리면 아이콘이 사라진다.
pub struct Tray {
    _icon: TrayIcon,
    open_id: MenuId,
    toast_id: MenuId,
    quit_id: MenuId,
}

/// 트레이 아이콘을 만든다. 메시지 루프가 도는 스레드에서 불러야 한다.
pub fn create() -> Result<Tray, String> {
    let open = MenuItem::new("선택 팝업 열기", true, None);
    let toast = MenuItem::new("지속 알림 시험", true, None);
    let quit = MenuItem::new("끝내기", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &toast, &PredefinedMenuItem::separator(), &quit])
        .map_err(|e| format!("트레이 메뉴 만들기 실패: {e}"))?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("PKM Sync 포커스 타이머 (시험)")
        .with_icon(make_icon()?)
        .build()
        .map_err(|e| format!("트레이 아이콘 만들기 실패: {e}"))?;
    Ok(Tray {
        _icon: icon,
        open_id: open.id().clone(),
        toast_id: toast.id().clone(),
        quit_id: quit.id().clone(),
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
            } else if *event.id() == self.quit_id {
                commands.push(TrayCommand::Quit);
            }
        }
        commands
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
