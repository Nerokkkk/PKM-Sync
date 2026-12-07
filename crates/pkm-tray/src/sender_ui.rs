//! 전송 스레드와 화면 연결: 저장된 토큰의 TodoistClient로 전송 스레드를 띄우고, 사건을 알림과 미전송 건수로 반영한다.
//! (작업 카드 17) 전송 규칙과 알림 결정은 `comment_sender`(순수 로직)에 있다.

use std::path::PathBuf;
use std::sync::Arc;

use pkm_core::clock::SystemClock;
use pkm_core::source::todoist::TodoistClient;
use pkm_core::source::TaskSource;

use crate::comment_sender::{
    CommentSender, SenderConfig, SenderEvent, SignalHandle, SourceFactory, SEND_INTERVAL,
};
use crate::log::{log, log_event};
use crate::notify::{self, ToastKind};
use crate::token_settings::credential_store;
use crate::ui::UiHandle;

/// 알림 제목.
const TOAST_TITLE: &str = "PKM Sync 기록 전송";

pub struct SenderUi {
    sender: CommentSender,
    pending: i64,
}

impl SenderUi {
    /// `db_path`는 타이머가 이미 연(마이그레이션한) pkm.db. 전송 스레드는 별도 연결로 연다.
    pub fn start(db_path: PathBuf) -> Self {
        let make_source: SourceFactory =
            Arc::new(|token: &str| Box::new(TodoistClient::new(token)) as Box<dyn TaskSource>);
        let sender = CommentSender::spawn(
            SenderConfig {
                db_path,
                interval: SEND_INTERVAL,
            },
            Arc::new(credential_store()),
            make_source,
            Arc::new(SystemClock),
        );
        Self { sender, pending: 0 }
    }

    pub fn handle(&self) -> SignalHandle {
        self.sender.handle()
    }

    /// 도착한 사건을 모두 반영한다. 메시지 루프가 깨어날 때마다 부른다(타이머가 1초마다 깨운다).
    pub fn drain(&mut self, ui: &UiHandle) {
        while let Some(event) = self.sender.try_recv() {
            match event {
                SenderEvent::Pending(count) => {
                    if count != self.pending {
                        log_event(format!("미전송 기록: {count}건"));
                    }
                    self.pending = count;
                }
                SenderEvent::Notice(notice) => {
                    let kind = if notice.persistent() {
                        ToastKind::Persistent
                    } else {
                        ToastKind::Plain
                    };
                    notify::show_toast(ui, TOAST_TITLE, &notice.text(), kind);
                }
                SenderEvent::Failed(message) => log(message),
            }
        }
    }

    /// 지금 미전송 건수 (트레이 툴팁).
    pub fn pending(&self) -> i64 {
        self.pending
    }

    /// 전송 스레드를 멈춘다 (최대 3초).
    pub fn stop(self) {
        if !self.sender.stop() {
            log("전송이 끝나기를 더 기다리지 않습니다. 남은 기록은 다음 실행에서 보냅니다.");
        }
    }
}
