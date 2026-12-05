//! 작업 카드 7 회귀 테스트 (PR #9 리뷰 지적). 임시 DB 파일을 쓴다.
//! 1) 마감 효과는 그 세션의 열린 pauses 행(ended_at IS NULL)을 마감 시각으로 직접 닫는다
//!    (마감 시각이 구간 시작보다 앞서면 구간 시작으로). 시작 시각 문자열 일치에 기대지 않는다.
//! 2) 진행 중 효과는 active_session의 세션에만, 확인 효과는 status=confirming 세션에만 적용한다.
//!    대상이 없으면 오류로 롤백한다.

mod common;

use chrono::SecondsFormat;
use common::db::*;
use common::t;
use focus_timer::duration_calc::Pause;
use focus_timer::persist::apply;
use focus_timer::state_machine::{Effect, OutboxItem, PauseReason, TimerEvent};

fn z(sec: i64) -> String {
    t(sec).to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A를 0초에 시작하고, pauses 행을 직접 넣어 Paused로 만든다. 세션 id를 돌려준다.
fn running_a_with_pause_rows(d: &mut Db, rows: &[(String, Option<String>)]) -> i64 {
    steps(d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    let sid = only_session(&d.store).id;
    for (start, end) in rows {
        d.store
            .conn()
            .execute(
                "INSERT INTO pauses (session_id, started_at, ended_at, reason)
                 VALUES (?1, ?2, ?3, 'manual')",
                rusqlite::params![sid, start, end],
            )
            .unwrap();
    }
    d.store
        .conn()
        .execute("UPDATE sessions SET status = 'paused' WHERE id = ?1", [sid])
        .unwrap();
    sid
}

fn open_rows(d: &Db, sid: i64) -> i64 {
    d.store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM pauses WHERE session_id = ?1 AND ended_at IS NULL",
            [sid],
            |r| r.get(0),
        )
        .unwrap()
}

// ---- 1) 열린 구간 닫기 ----

#[test]
fn session_end_closes_only_open_row_when_closed_row_shares_start_second() {
    let mut d = db();
    // 같은 초(100)에 시작한 닫힌 구간(끝 150)과 열린 구간
    let sid = running_a_with_pause_rows(&mut d, &[(z(100), Some(z(150))), (z(100), None)]);
    let fx = [Effect::SessionEnded {
        ended_at: t(500),
        pauses: vec![
            Pause {
                start: t(100),
                end: Some(t(150)),
            },
            Pause {
                start: t(100),
                end: Some(t(500)),
            },
        ],
        active_seconds: 50,
    }];
    apply(&mut d.store, &fx, t(500)).unwrap();
    let p = pauses(&d.store);
    assert_eq!(p[0].ended_at, Some(t(150)), "닫힌 구간의 끝이 바뀜");
    assert_eq!(
        p[1].ended_at,
        Some(t(500)),
        "열린 구간이 마감 시각으로 닫히지 않음"
    );
    assert_eq!(open_rows(&d, sid), 0);
}

#[test]
fn session_end_closes_open_row_stored_in_other_time_format() {
    let mut d = db();
    // 열린 구간의 시작이 +00:00 형식으로 저장됨 (Z와 문자열이 다름)
    let other = t(300).to_rfc3339();
    assert_ne!(other, z(300));
    let sid = running_a_with_pause_rows(&mut d, &[(other, None)]);
    let fx = [Effect::SessionEnded {
        ended_at: t(300),
        pauses: vec![Pause {
            start: t(300),
            end: Some(t(300)),
        }],
        active_seconds: 300,
    }];
    apply(&mut d.store, &fx, t(300)).unwrap();
    assert_eq!(open_rows(&d, sid), 0, "열린 구간이 남음");
}

#[test]
fn auto_closed_closes_every_open_row_of_the_session() {
    let mut d = db();
    let sid = running_a_with_pause_rows(&mut d, &[(z(100), Some(z(150))), (z(100), None)]);
    let fx = [Effect::AutoClosed {
        ended_at: t(100),
        pauses: vec![
            Pause {
                start: t(100),
                end: Some(t(150)),
            },
            Pause {
                start: t(100),
                end: Some(t(100)),
            },
        ],
    }];
    apply(&mut d.store, &fx, t(5000)).unwrap();
    let p = pauses(&d.store);
    assert_eq!(p[0].ended_at, Some(t(150)), "닫힌 구간의 끝이 바뀜");
    assert_eq!(p[1].ended_at, Some(t(100)));
    assert_eq!(open_rows(&d, sid), 0);
    assert_eq!(only_session(&d.store).status, "auto_closed");
}

#[test]
fn close_before_open_row_start_uses_row_start() {
    let mut d = db();
    // 열린 구간 시작(600)보다 이른 마감 시각(500)
    let sid = running_a_with_pause_rows(&mut d, &[(z(600), None)]);
    let fx = [Effect::SessionEnded {
        ended_at: t(500),
        pauses: vec![],
        active_seconds: 500,
    }];
    apply(&mut d.store, &fx, t(500)).unwrap();
    assert_eq!(pauses(&d.store)[0].ended_at, Some(t(600)));
    assert_eq!(open_rows(&d, sid), 0);
}

// ---- 2) 효과의 대상 세션 ----

/// A를 0~1500초로 확인 대기(confirming)로 만든다. active_session은 비어 있다.
fn confirming_a(d: &mut Db) -> SessionRow {
    let s = steps(d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    step(d, &s, TimerEvent::Stop, 1500);
    let row = only_session(&d.store);
    assert_eq!(row.status, "confirming");
    assert_eq!(active(&d.store), None);
    row
}

#[test]
fn running_effects_without_active_session_do_not_touch_confirming_session() {
    let cases: Vec<Vec<Effect>> = vec![
        vec![Effect::PauseStarted {
            at: t(1600),
            reason: PauseReason::Manual,
        }],
        vec![Effect::PauseEnded { at: t(1600) }],
        vec![Effect::SessionEnded {
            ended_at: t(1700),
            pauses: vec![],
            active_seconds: 1700,
        }],
        vec![Effect::AutoClosed {
            ended_at: t(1700),
            pauses: vec![],
        }],
        vec![Effect::AutoDiscarded { active_seconds: 10 }],
    ];
    for fx in cases {
        let mut d = db();
        let before = confirming_a(&mut d);
        // 오류여도 되고 무변화여도 된다. 확인 대기 세션은 바뀌지 않아야 한다.
        let _ = apply(&mut d.store, &fx, t(1700));
        let after = only_session(&d.store);
        assert_eq!(after.status, "confirming", "{fx:?}");
        assert_eq!(after.ended_at, before.ended_at, "{fx:?}");
        assert_eq!(after.computed_seconds, before.computed_seconds, "{fx:?}");
        assert!(pauses(&d.store).is_empty(), "{fx:?}");
    }
}

#[test]
fn confirm_targets_confirming_session_not_running_one() {
    let mut d = db();
    let a = confirming_a(&mut d);
    // 확인 대기 중에 다른 세션 B가 진행 중인 상태를 직접 만든다.
    apply(
        &mut d.store,
        &[Effect::SessionStarted {
            task: stored_task("B"),
            started_at: t(1550),
        }],
        t(1550),
    )
    .unwrap();
    let b_id = sessions(&d.store)[1].id;
    apply(
        &mut d.store,
        &[
            Effect::Confirmed {
                minutes: 20,
                complete: false,
            },
            Effect::EnqueueOutbox(OutboxItem::Comment {
                task_id: "A".into(),
                content: "실제 작업시간: 20분".into(),
            }),
        ],
        t(1600),
    )
    .unwrap();
    let all = sessions(&d.store);
    assert_eq!(all[0].id, a.id);
    assert_eq!(all[0].status, "confirmed", "확인 대기 세션이 확정되지 않음");
    assert_eq!(all[0].confirmed_minutes, 20);
    assert_eq!(all[1].status, "running", "진행 중 세션이 바뀜");
    assert_eq!(all[1].confirmed_minutes, 0);
    assert_eq!(active(&d.store), Some((b_id, t(1550))));
    let ob = outbox(&d.store);
    assert_eq!(ob.len(), 1);
    assert_eq!(ob[0].session_id, a.id, "대기열 행이 진행 중 세션에 붙음");
}

#[test]
fn confirmation_effects_without_confirming_session_fail_and_roll_back() {
    // 진행 중 세션만 있고 확인 대기 세션이 없으면 확인 효과는 오류이고 아무것도 바뀌지 않는다.
    let mut d = db();
    steps(&mut d, vec![(TimerEvent::Start(stored_task("A")), 0)]);
    let fx = [
        Effect::Confirmed {
            minutes: 5,
            complete: true,
        },
        Effect::EnqueueOutbox(OutboxItem::CloseTask {
            task_id: "A".into(),
        }),
    ];
    assert!(apply(&mut d.store, &fx, t(100)).is_err());
    let row = only_session(&d.store);
    assert_eq!(row.status, "running");
    assert_eq!(row.confirmed_minutes, 0);
    assert!(outbox(&d.store).is_empty());
}
