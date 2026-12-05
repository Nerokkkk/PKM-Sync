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
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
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

/// 시작 메뉴에 `aumid`가 든 바로가기를 만든다. 만든 경로를 돌려준다. 호출 스레드에서 COM을 쓴다.
pub fn ensure(aumid: &str, name: &str) -> Result<PathBuf, String> {
    let path = shortcut_path(name).ok_or("APPDATA가 없음")?;
    let exe = std::env::current_exe().map_err(|e| format!("실행 파일 경로 읽기 실패: {e}"))?;
    let fail = |what: &str| {
        let what = what.to_string();
        move |e: windows::core::Error| format!("{what}: {e}")
    };
    // 이미 다른 방식으로 초기화돼 있으면(RPC_E_CHANGED_MODE) 그대로 쓴다.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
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
    Ok(path)
}
