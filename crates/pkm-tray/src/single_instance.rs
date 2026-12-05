//! 단일 실행: 이름 있는 뮤텍스로 이미 실행 중인지 확인한다. 윈도우 전용. (작업 카드 11 기준 7)

use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

/// 살아 있는 동안 뮤텍스를 쥔다. 떨어뜨리면 놓는다. 프로세스가 강제로 끝나도 운영체제가 놓는다.
pub struct InstanceGuard {
    handle: HANDLE,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // 놓는 데 실패해도 할 수 있는 일이 없다. 프로세스가 끝나면 운영체제가 정리한다.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// `name` 뮤텍스를 처음 잡으면 `Some`, 이미 다른 곳(같은 프로세스 포함)이 쥐고 있으면 `None`.
/// 뮤텍스를 만들 수 없는 오류도 `None`으로 본다(두 번째 실행을 막는 쪽이 안전하다).
pub fn acquire_single_instance(name: &str) -> Option<InstanceGuard> {
    // 이름 문자열은 호출이 끝나고 마지막 오류를 읽을 때까지 살려 둔다.
    // 임시 값이 호출 사이에 해제되면서 마지막 오류 값을 덮어쓰면 이미 있는 뮤텍스를 놓칠 수 있다.
    let wide_name = HSTRING::from(name);
    let created = unsafe { CreateMutexW(None, false, &wide_name) };
    // CreateMutexW는 이미 있어도 핸들을 돌려주고, 그때만 마지막 오류가 ERROR_ALREADY_EXISTS다.
    // 다른 호출이 끼기 전에 바로 읽는다.
    let last_error = unsafe { GetLastError() };
    let handle = created.ok()?;
    if last_error == ERROR_ALREADY_EXISTS {
        let _ = unsafe { CloseHandle(handle) };
        return None;
    }
    Some(InstanceGuard { handle })
}

#[cfg(test)]
mod tests {
    use super::*;

    // 기준 7: 두 번째로 잡으려 하면 실패하고, 첫 번째를 놓으면 다시 잡을 수 있다.
    #[test]
    fn second_acquire_fails_until_first_is_dropped() {
        let name = format!("PKM-Sync-test-single-instance-{}", std::process::id());
        {
            let first = acquire_single_instance(&name);
            assert!(first.is_some(), "처음 잡기 실패");
            assert!(acquire_single_instance(&name).is_none(), "두 번째도 잡힘");
        } // 여기서 첫 번째 가드를 놓는다
        assert!(
            acquire_single_instance(&name).is_some(),
            "놓은 뒤 다시 못 잡음"
        );
    }
}
