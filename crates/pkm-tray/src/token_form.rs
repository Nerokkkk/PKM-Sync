//! 토큰 입력 창의 상태와 동작. egui와 윈도우에 기대지 않는 순수 로직이라 가짜 저장소로 테스트한다. (작업 카드 13 기준 5·6)
//! 입력한 토큰은 저장에 성공하면 바로 지우고, 화면 문구·`Debug` 어디에도 싣지 않는다.

use pkm_core::token::TokenStore;

use crate::token_settings::{save_token, ConnectionCheck};

/// 토큰 입력 창 하나의 상태. `Debug`를 일부러 만들지 않는다(입력란의 토큰이 새지 않게).
#[derive(Default)]
pub struct TokenForm {
    /// 입력란. 화면에서는 가려서 보여 준다.
    pub input: String,
    /// 결과 문구 (저장 결과, 연결 확인 결과).
    pub result: Option<String>,
    /// 연결 확인이 백그라운드에서 돌고 있는지.
    pub checking: bool,
}

impl TokenForm {
    /// [저장]: 입력을 저장소에 저장한다. 성공하면 입력란을 비우고, 실패하면 입력은 그대로 두어 고쳐 쓸 수 있게 한다.
    /// 저장에 성공했으면 true.
    pub fn save(&mut self, store: &dyn TokenStore) -> bool {
        match save_token(store, &self.input) {
            Ok(()) => {
                self.input.clear();
                self.result = Some("토큰을 저장했습니다.".into());
                true
            }
            Err(e) => {
                self.result = Some(e.to_string());
                false
            }
        }
    }

    /// [연결 확인]을 시작해도 되는지. 이미 확인 중이면 false(중복 호출 없음).
    pub fn begin_check(&mut self) -> bool {
        if self.checking {
            return false;
        }
        self.checking = true;
        self.result = Some("연결을 확인하는 중입니다...".into());
        true
    }

    /// 백그라운드 확인이 끝났을 때.
    pub fn finish_check(&mut self, check: &ConnectionCheck) {
        self.checking = false;
        self.result = Some(check.message());
    }
}
