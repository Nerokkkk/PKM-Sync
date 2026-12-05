//! 작업 카드 6 테스트 1: 시작·일시정지·재개·다른 할 일 시작 질문·종료 마감 (기준 1·2·4·5·7).
//! 이벤트 연쇄로 상태를 만들고, 상태 종류와 효과만 본다.

mod common;

use common::*;
use focus_timer::duration_calc::Pause;
use focus_timer::state_machine::{
    comment_text, transition, Effect, Notice, PauseReason, State, TimerEvent,
};

// ---- 표: Idle + Start(task) → Running (기준 1) ----

#[test]
fn transition_idle_start_creates_session() {
    let (s, fx) = transition(&State::Idle, TimerEvent::Start(task("A")), t(0));
    assert!(is_running_with(&s, "A"), "{s:?}");
    assert!(fx.contains(&Effect::SessionStarted {
        task: task("A"),
        started_at: t(0),
    }));
    if let State::Running(sess) = &s {
        assert_eq!(sess.started_at, t(0));
        assert!(sess.pauses.is_empty());
    }
}

// ---- 표: Idle + Pause/Resume/Stop → Idle, 짧은 알림 (기준 1) ----

#[test]
fn transition_idle_pause_resume_stop_only_notify() {
    for e in [TimerEvent::Pause, TimerEvent::Resume, TimerEvent::Stop] {
        let (s, fx) = transition(&State::Idle, e.clone(), t(0));
        assert_eq!(s, State::Idle, "{e:?}");
        assert_eq!(
            fx,
            vec![Effect::Notify {
                notice: Notice::NoActiveSession,
                persistent: false
            }],
            "{e:?}"
        );
    }
}

// ---- 표: Running + Pause → Paused (기준 2) ----

#[test]
fn transition_running_pause_uses_now() {
    let (s, fx) = transition(&running(), TimerEvent::Pause, t(300));
    assert!(
        matches!(&s, State::Paused(sess) if sess.task.id == "A"),
        "{s:?}"
    );
    assert!(fx.contains(&Effect::PauseStarted {
        at: t(300),
        reason: PauseReason::Manual,
    }));
}

// ---- 표: Running + AutoPause(잠금·보호기·절전) → Paused, 받은 시각, 지속 알림 (기준 2) ----

#[test]
fn transition_running_autopause_uses_event_time_and_notifies() {
    for reason in [
        PauseReason::Lock,
        PauseReason::ScreenSaver,
        PauseReason::Sleep,
    ] {
        let (s, fx) = transition(
            &running(),
            TimerEvent::AutoPause { reason, at: t(280) },
            t(300),
        );
        assert!(matches!(s, State::Paused(_)), "{reason:?}: {s:?}");
        assert!(
            fx.contains(&Effect::PauseStarted { at: t(280), reason }),
            "{reason:?}: {fx:?}"
        );
        assert!(
            fx.contains(&Effect::Notify {
                notice: Notice::AutoPaused {
                    reason,
                    task_title: "할 일 A".into()
                },
                persistent: true
            }),
            "{reason:?}: {fx:?}"
        );
    }
}

// ---- 표: Running + AutoPause(무입력) → 소급하되 제한 (기준 2) ----

#[test]
fn transition_idle_autopause_backdates_to_last_input() {
    let (_, fx) = transition(
        &running(),
        TimerEvent::AutoPause {
            reason: PauseReason::Idle,
            at: t(400),
        },
        t(700),
    );
    assert!(fx.contains(&Effect::PauseStarted {
        at: t(400),
        reason: PauseReason::Idle
    }));
}

#[test]
fn transition_idle_autopause_clamped_to_session_start() {
    // 마지막 입력이 세션 시작(0초)보다 앞섬
    let (_, fx) = transition(
        &running(),
        TimerEvent::AutoPause {
            reason: PauseReason::Idle,
            at: t(-100),
        },
        t(700),
    );
    assert!(fx.contains(&Effect::PauseStarted {
        at: t(0),
        reason: PauseReason::Idle
    }));
}

#[test]
fn transition_idle_autopause_clamped_to_last_resume() {
    // 100초 일시정지, 600초 재개. 마지막 입력 500초는 재개보다 앞섬 → 600초
    let s = run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Pause, 100),
        (TimerEvent::Resume, 600),
    ]);
    let (s2, fx) = transition(
        &s,
        TimerEvent::AutoPause {
            reason: PauseReason::Idle,
            at: t(500),
        },
        t(900),
    );
    assert!(matches!(s2, State::Paused(_)));
    assert!(fx.contains(&Effect::PauseStarted {
        at: t(600),
        reason: PauseReason::Idle
    }));
}

// ---- 표: Paused + AutoPause → 무시 (기준 2) ----

#[test]
fn transition_paused_autopause_ignored() {
    let p = paused_at(300);
    let (s, fx) = transition(
        &p,
        TimerEvent::AutoPause {
            reason: PauseReason::Lock,
            at: t(400),
        },
        t(400),
    );
    assert_eq!(s, p);
    assert!(fx.is_empty(), "{fx:?}");
}

// ---- 표: Paused + Unlock/ScreenSaverEnd → "일시정지 중" 지속 알림 (기준 2) ----

#[test]
fn transition_paused_unlock_or_screensaver_end_reminds() {
    for e in [TimerEvent::Unlocked, TimerEvent::ScreenSaverEnded] {
        let p = paused_at(300);
        let (s, fx) = transition(&p, e.clone(), t(400));
        assert_eq!(s, p, "{e:?}");
        assert_eq!(
            fx,
            vec![Effect::Notify {
                notice: Notice::StillPaused {
                    task_title: "할 일 A".into()
                },
                persistent: true
            }],
            "{e:?}"
        );
    }
}

// ---- 표: Paused + Resume → Running, 구간 닫음 (기준 2) ----

#[test]
fn transition_paused_resume_closes_pause() {
    let (s, fx) = transition(&paused_at(300), TimerEvent::Resume, t(420));
    assert!(fx.contains(&Effect::PauseEnded { at: t(420) }));
    match s {
        State::Running(sess) => {
            assert_eq!(
                sess.pauses,
                vec![Pause {
                    start: t(300),
                    end: Some(t(420))
                }]
            );
            assert_eq!(sess.last_resume, Some(t(420)));
        }
        other => panic!("Running이 아님: {other:?}"),
    }
}

// ---- 표: Running/Paused + Start(other) → 그대로, 질문 (기준 4) ----

#[test]
fn transition_start_other_while_active_asks() {
    for s0 in [running(), paused_at(300)] {
        let (s, fx) = transition(&s0, TimerEvent::Start(task("B")), t(600));
        assert_eq!(s, s0);
        assert_eq!(fx, vec![Effect::AskStopAndStart(task("B"))]);
    }
}

// ---- 표: Running + Shutdown(at) → Closed, 마감 = at (기준 5) ----

#[test]
fn transition_running_shutdown_closes_at_event_time() {
    let s0 = run(vec![
        (TimerEvent::Start(task("A")), 0),
        (TimerEvent::Pause, 100),
        (TimerEvent::Resume, 160),
    ]);
    let (s, fx) = transition(&s0, TimerEvent::Shutdown { at: t(1000) }, t(1001));
    assert!(
        matches!(&s, State::Closed { ended_at, .. } if *ended_at == t(1000)),
        "{s:?}"
    );
    assert!(fx.contains(&Effect::AutoClosed {
        ended_at: t(1000),
        pauses: vec![Pause {
            start: t(100),
            end: Some(t(160))
        }],
    }));
}

// ---- 표: Paused + Shutdown(at) → Closed, 마감 = 일시정지 시작, 열린 구간 닫음 (기준 5) ----

#[test]
fn shutdown_while_paused_closes_pause() {
    let (s, fx) = transition(
        &paused_at(300),
        TimerEvent::Shutdown { at: t(5000) },
        t(5000),
    );
    match &s {
        State::Closed { session, ended_at } => {
            assert_eq!(*ended_at, t(300));
            assert!(session.pauses.iter().all(|p| p.end.is_some()));
        }
        other => panic!("Closed가 아님: {other:?}"),
    }
    assert!(fx.contains(&Effect::AutoClosed {
        ended_at: t(300),
        pauses: vec![Pause {
            start: t(300),
            end: Some(t(300))
        }],
    }));
}

// ---- 기준 6 보조: 댓글 문구 ----

#[test]
fn comment_format() {
    assert_eq!(comment_text(1), "실제 작업시간: 1분");
    assert_eq!(comment_text(100), "실제 작업시간: 100분");
}

// ---- 기준 7: 순수 함수 ----

#[test]
fn transition_is_deterministic() {
    let s0 = paused_at(300);
    for e in [
        TimerEvent::Resume,
        TimerEvent::Stop,
        TimerEvent::Shutdown { at: t(900) },
        TimerEvent::StopAndStart(task("B")),
    ] {
        let a = transition(&s0, e.clone(), t(1000));
        let b = transition(&s0, e.clone(), t(1000));
        assert_eq!(a, b, "{e:?}");
    }
}

// ---- PR #8 리뷰 지적 회귀: 일시정지 중 시계가 뒤로 밀린 뒤 재개 ----

// (1) now < 구간 시작으로 Resume하면 PauseEnded.at, 구간 끝, last_resume이 모두 같은 보정 시각(구간 시작).
#[test]
fn resume_before_pause_start_uses_corrected_time_everywhere() {
    // 300초에 일시정지, 시계가 밀려 250초에 재개
    let (s, fx) = transition(&paused_at(300), TimerEvent::Resume, t(250));
    assert_eq!(fx, vec![Effect::PauseEnded { at: t(300) }]);
    match s {
        State::Running(sess) => {
            assert_eq!(
                sess.pauses,
                vec![Pause {
                    start: t(300),
                    end: Some(t(300))
                }]
            );
            assert_eq!(sess.last_resume, Some(t(300)));
        }
        other => panic!("Running이 아님: {other:?}"),
    }
}

// (2) 그 뒤 마지막 입력이 더 이른 무입력 AutoPause가 와도 직전 재개(보정 시각)보다 앞서지 않는다.
#[test]
fn idle_autopause_after_clock_rollback_resume_not_before_corrected_resume() {
    let (s, _) = transition(&paused_at(300), TimerEvent::Resume, t(250));
    let (s2, fx) = transition(
        &s,
        TimerEvent::AutoPause {
            reason: PauseReason::Idle,
            at: t(200),
        },
        t(400),
    );
    assert!(matches!(s2, State::Paused(_)));
    assert!(
        fx.contains(&Effect::PauseStarted {
            at: t(300),
            reason: PauseReason::Idle
        }),
        "{fx:?}"
    );
    // 새 구간이 직전 구간보다 앞서 시작하지 않는다.
    if let State::Paused(sess) = s2 {
        let starts: Vec<_> = sess.pauses.iter().map(|p| p.start).collect();
        assert!(starts.windows(2).all(|w| w[0] <= w[1]), "{starts:?}");
    }
}

// 정상 재개(now >= 시작)는 그대로 now. 경계(now == 시작)도 같다.
#[test]
fn resume_at_or_after_pause_start_uses_now() {
    for (resume_at, expected) in [(300, 300), (420, 420)] {
        let (s, fx) = transition(&paused_at(300), TimerEvent::Resume, t(resume_at));
        assert_eq!(fx, vec![Effect::PauseEnded { at: t(expected) }]);
        match s {
            State::Running(sess) => assert_eq!(sess.last_resume, Some(t(expected))),
            other => panic!("Running이 아님: {other:?}"),
        }
    }
}
