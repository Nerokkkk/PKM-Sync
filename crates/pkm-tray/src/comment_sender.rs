//! 전송 스레드: 확정한 세션의 댓글(과 완료 처리)을 Todoist로 보낸다. 윈도우와 무관한 순수 로직. (작업 카드 17)
//! 타이머 워커와 따로 돌고 별도 DB 연결을 쓴다. 일정 간격마다, 그리고 기록 확정·토큰 저장 직후에는 바로
//! `outbox::process_due`를 실행한다. 알림 결정(401 한 번, 404 세션별 한 번)과 미전송 건수도 여기서 정한다.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pkm_core::clock::Clock;
use pkm_core::source::TaskSource;
use pkm_core::token::TokenStore;

/// 기본 전송 간격.
pub const SEND_INTERVAL: Duration = Duration::from_secs(60);
/// 프로그램을 끝낼 때 전송 스레드를 기다리는 최대 시간.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);

/// 저장된 토큰으로 할 일 소스(TodoistClient 등)를 만드는 함수.
pub type SourceFactory = Arc<dyn Fn(&str) -> Box<dyn TaskSource> + Send + Sync>;

/// 전송 스레드에 보내는 신호.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderSignal {
    /// 기록을 확정했다: 바로 보낸다.
    RecordConfirmed,
    /// 토큰을 저장했다: 401 알림 기억을 지우고 바로 보낸다.
    TokenSaved,
}

/// 전송 쪽이 화면에 알릴 것.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderNotice {
    /// 401: "Todoist 토큰을 다시 입력해 주세요" (지속 알림).
    TokenNeeded,
    /// 404로 포기한 세션: "할 일이 없어 기록을 보내지 못했습니다: [할 일 제목]".
    GaveUp { session_id: i64, task_title: String },
}

impl SenderNotice {
    /// 알림 문구.
    pub fn text(&self) -> String {
        todo!("구현: 개발자")
    }

    /// 닫을 때까지 남는 알림인지.
    pub fn persistent(&self) -> bool {
        todo!("구현: 개발자")
    }
}

/// 전송 스레드가 내보내는 사건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SenderEvent {
    Notice(SenderNotice),
    /// 한 회차가 끝난 뒤 남은 미전송 건수 (토큰이 없어 보내지 않은 회차 포함).
    Pending(i64),
}

/// 트레이 툴팁의 미전송 표시: 0이면 None, 아니면 "미전송 N건".
pub fn pending_label(_count: i64) -> Option<String> {
    todo!("구현: 개발자")
}

/// 툴팁 문구에 미전송 표시를 붙인다. 윈도우 툴팁 한도를 넘으면 앞 문구를 줄이고 "미전송 N건"은 남긴다.
pub fn tooltip_with_pending(_tooltip: &str, _count: i64) -> String {
    todo!("구현: 개발자")
}

/// 전송 스레드 설정.
#[derive(Debug, Clone)]
pub struct SenderConfig {
    /// pkm.db 경로 (전송 스레드가 별도 연결로 연다).
    pub db_path: PathBuf,
    /// 전송 간격 (기본 `SEND_INTERVAL`, 테스트는 짧게).
    pub interval: Duration,
}

/// 전송 스레드.
pub struct CommentSender {
    _private: (),
}

impl CommentSender {
    pub fn spawn(
        _config: SenderConfig,
        _tokens: Arc<dyn TokenStore + Send + Sync>,
        _make_source: SourceFactory,
        _clock: Arc<dyn Clock>,
    ) -> Self {
        todo!("구현: 개발자")
    }

    /// 즉시 실행 신호.
    pub fn signal(&self, _signal: SenderSignal) {
        todo!("구현: 개발자")
    }

    /// 사건 하나를 `timeout`까지 기다린다.
    pub fn recv_timeout(&self, _timeout: Duration) -> Option<SenderEvent> {
        todo!("구현: 개발자")
    }

    /// 전송 스레드를 멈춘다. 최대 `SHUTDOWN_WAIT`만 기다리고, 그 안에 끝났으면 true.
    pub fn stop(self) -> bool {
        todo!("구현: 개발자")
    }
}
