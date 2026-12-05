//! 단일 실행: 이름 있는 뮤텍스로 이미 실행 중인지 확인한다. 윈도우 전용. (작업 카드 11 기준 7)

/// 살아 있는 동안 뮤텍스를 쥔다. 떨어뜨리면 놓는다.
pub struct InstanceGuard {
    _private: (),
}

/// `name` 뮤텍스를 처음 잡으면 `Some`, 이미 다른 곳(같은 프로세스 포함)이 쥐고 있으면 `None`.
pub fn acquire_single_instance(_name: &str) -> Option<InstanceGuard> {
    todo!("구현: 개발자")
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
