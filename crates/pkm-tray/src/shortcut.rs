//! 토스트용 시작 메뉴 바로가기(AUMID). (작업 카드 11, TRD 4장 알림 요구사항·12장)
//! 설치되지 않은 프로그램의 토스트는 앱 사용자 모델 ID(AUMID)가 든 시작 메뉴 바로가기가 있어야 뜬다.
//! 시험 구현에서는 실행할 때마다 현재 실행 파일을 가리키는 바로가기를 만든다(없으면 만들고 있으면 덮어씀).
//! 한계: 실행 파일 위치가 바뀌면 다시 실행해야 갱신되고, 바로가기를 지우면 다음 실행 전까지 토스트가 안 뜰 수 있다.
//! 설치 프로그램이 생기면 설치 단계에서 만들도록 옮긴다.

use std::path::PathBuf;

use windows::core::{Interface, HSTRING};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// 바로가기 파일 경로: `%APPDATA%\Microsoft\Windows\Start Menu\Programs\<이름>.lnk`.
fn shortcut_path(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(base)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join(format!("{name}.lnk")),
    )
}

/// 바로가기 이름이 파일 이름 하나로만 쓰이는지 검사한다. 경로 구분자, `..`, 파일 이름에 못 쓰는 글자는 거부한다.
/// 이름이 시작 메뉴 폴더 밖의 경로를 가리키는 일을 막는다.
pub fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("바로가기 이름이 비어 있음".into());
    }
    if name.contains("..") {
        return Err("바로가기 이름에 '..'을 쓸 수 없음".into());
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err("바로가기 이름에 경로 구분자나 파일 이름에 못 쓰는 글자가 있음".into());
    }
    Ok(())
}

/// 성공한 `CoInitializeEx`마다 짝이 되는 `CoUninitialize`를 부른다.
pub struct ComGuard(bool);

impl ComGuard {
    fn init() -> Self {
        // 이미 다른 방식으로 초기화돼 있으면(RPC_E_CHANGED_MODE) 실패이므로 해제하지 않고 그대로 쓴다.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }

    /// 백그라운드 스레드에서 WinRT(토스트)를 부르기 전에 쓴다.
    pub fn init_multithreaded() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// 시작 메뉴에 `aumid`가 든 바로가기를 만든다. (경로, 이번에 처음 만들었는지)를 돌려준다. 호출 스레드에서 COM을 쓴다.
/// 처음 만든 직후에는 윈도우가 이 앱을 알아보기까지 시간이 걸려 첫 토스트가 실패할 수 있다.
pub fn ensure(aumid: &str, name: &str) -> Result<(PathBuf, bool), String> {
    validate_name(name)?;
    let path = shortcut_path(name).ok_or("APPDATA가 없음")?;
    let newly_created = !path.exists();
    let exe = std::env::current_exe().map_err(|e| format!("실행 파일 경로 읽기 실패: {e}"))?;
    let fail = |what: &str| {
        let what = what.to_string();
        move |e: windows::core::Error| format!("{what}: {e}")
    };
    let _com = ComGuard::init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(fail("바로가기 개체 만들기 실패"))?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))
            .map_err(fail("바로가기 대상 설정 실패"))?;
        let store: IPropertyStore = link.cast().map_err(fail("속성 저장소 얻기 실패"))?;
        store
            .SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(aumid))
            .map_err(fail("AUMID 설정 실패"))?;
        store.Commit().map_err(fail("AUMID 저장 실패"))?;
        let file: IPersistFile = link
            .cast()
            .map_err(fail("파일 저장 인터페이스 얻기 실패"))?;
        file.Save(&HSTRING::from(path.as_os_str()), true)
            .map_err(fail("바로가기 저장 실패"))?;
    }
    Ok((path, newly_created))
}
