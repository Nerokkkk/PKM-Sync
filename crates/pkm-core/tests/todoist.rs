//! 작업 카드 3 통합 테스트: Todoist API v1 클라이언트 (기준 1~7).
//! 가짜 HTTP 서버(mockito)만 쓰고 실제 Todoist에 접속하지 않는다.
//! 응답 모양은 공식 문서 기준: https://developer.todoist.com/api/v1/
//! (목록은 {"results": [...], "next_cursor": ...}, 시각은 due.date 한 필드에 담김)

use std::io::{Read, Write};
use std::net::TcpListener;

use chrono::{NaiveDate, TimeZone, Utc};
use mockito::{Matcher, Server, ServerGuard};
use pkm_core::source::todoist::TodoistClient;
use pkm_core::source::{Comment, Due, DueTime, Priority, SourceError, TaskSource};

const TOKEN: &str = "fake-token-SECRET-7f3a9c";
const AUTH: &str = "Bearer fake-token-SECRET-7f3a9c";

fn client(server: &ServerGuard) -> TodoistClient {
    TodoistClient::with_base_url(TOKEN, server.url())
}

/// 최소 필드만 가진 할 일 JSON. 실제 응답에는 다른 필드가 더 있으므로 몇 개를 덧붙인다.
fn task_json(id: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","content":"할 일 {id}","project_id":"p-{id}","priority":1,
            "due":null,"duration":null,"labels":[],"checked":false,"description":""{extra}}}"#
    )
}

/// 아무도 듣지 않는 주소. OS가 준 빈 포트에 잠깐 묶었다가 바로 닫는다.
/// (mockito 서버는 내려도 풀에서 재사용되어 포트가 열려 있으므로 쓰지 않는다.)
fn closed_port_url() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

fn page(tasks: &[String], next_cursor: &str) -> String {
    format!(
        r#"{{"results":[{}],"next_cursor":{next_cursor}}}"#,
        tasks.join(",")
    )
}

fn filter_mock(server: &mut ServerGuard, query: &str, body: String) -> mockito::Mock {
    server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::UrlEncoded("query".into(), query.into()))
        .match_header("authorization", AUTH)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(body)
        .create()
}

// ---- 기준 1 ----

#[test]
fn today_calls_filter_today_with_bearer() {
    let mut server = Server::new();
    let m = filter_mock(&mut server, "today", page(&[task_json("1", "")], "null"));
    let tasks = client(&server).today().unwrap();
    m.assert();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, "1");
}

#[test]
fn overdue_calls_filter_overdue_with_bearer() {
    let mut server = Server::new();
    let m = filter_mock(&mut server, "overdue", page(&[task_json("9", "")], "null"));
    let tasks = client(&server).overdue().unwrap();
    m.assert();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, "9");
}

// ---- 기준 2 ----

#[test]
fn task_maps_title_project_and_priority() {
    let mut server = Server::new();
    let tasks = [
        r#"{"id":"a","content":"보고서 쓰기","project_id":"6Jf8VQXxpwv56VQ7","priority":4,"due":null,"duration":null}"#.to_string(),
        r#"{"id":"b","content":"b","project_id":"p","priority":3,"due":null,"duration":null}"#.to_string(),
        r#"{"id":"c","content":"c","project_id":"p","priority":2,"due":null,"duration":null}"#.to_string(),
        r#"{"id":"d","content":"d","project_id":"p","priority":1,"due":null,"duration":null}"#.to_string(),
    ];
    let _m = filter_mock(&mut server, "today", page(&tasks, "null"));
    let got = client(&server).today().unwrap();
    assert_eq!(got.len(), 4);
    assert_eq!(got[0].title, "보고서 쓰기");
    assert_eq!(got[0].project_id, "6Jf8VQXxpwv56VQ7");
    let prios: Vec<Priority> = got.iter().map(|t| t.priority).collect();
    assert_eq!(
        prios,
        vec![Priority::P1, Priority::P2, Priority::P3, Priority::P4]
    );
    assert!(got.iter().all(|t| t.due.is_none()));
}

#[test]
fn task_maps_due_date_floating_fixed_and_recurring() {
    let mut server = Server::new();
    let tasks = [
        // 날짜만
        task_json(
            "d1",
            r#","due":{"date":"2026-12-05","is_recurring":false,"string":"12월 5일","lang":"ko","timezone":null}"#,
        )
        .replace(r#""due":null,"#, ""),
        // 떠 있는 시각 (시간대 없음)
        task_json(
            "d2",
            r#","due":{"date":"2026-12-05T14:30:00","is_recurring":false,"string":"12월 5일 14:30","lang":"ko","timezone":null}"#,
        )
        .replace(r#""due":null,"#, ""),
        // 고정 시간대: UTC로 오고 timezone에 이름
        task_json(
            "d3",
            r#","due":{"date":"2026-12-05T05:30:00Z","is_recurring":true,"string":"매일 14:30","lang":"ko","timezone":"Asia/Seoul"}"#,
        )
        .replace(r#""due":null,"#, ""),
    ];
    let _m = filter_mock(&mut server, "today", page(&tasks, "null"));
    // 고정 시각(05:30Z)의 날짜는 로컬 시간대에 따라 달라진다. 기대값 12-05에 맞는 +09:00을
    // 주입해 실행하는 PC의 시간대와 무관하게 한다.
    let got = client(&server)
        .with_local_offset(offset(9))
        .today()
        .unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();

    assert_eq!(
        got[0].due,
        Some(Due {
            date: day,
            time: None,
            is_recurring: false
        })
    );
    assert_eq!(
        got[1].due,
        Some(Due {
            date: day,
            time: Some(DueTime::Floating(day.and_hms_opt(14, 30, 0).unwrap())),
            is_recurring: false
        })
    );
    assert_eq!(
        got[2].due,
        Some(Due {
            date: day,
            time: Some(DueTime::Fixed(
                Utc.with_ymd_and_hms(2026, 12, 5, 5, 30, 0).unwrap()
            )),
            is_recurring: true
        })
    );
}

#[test]
fn task_maps_duration_minutes_days_and_none() {
    let mut server = Server::new();
    let tasks = [
        task_json("m", "").replace(
            r#""duration":null"#,
            r#""duration":{"amount":45,"unit":"minute"}"#,
        ),
        task_json("d", "").replace(
            r#""duration":null"#,
            r#""duration":{"amount":2,"unit":"day"}"#,
        ),
        task_json("n", ""),
    ];
    let _m = filter_mock(&mut server, "today", page(&tasks, "null"));
    let got = client(&server).today().unwrap();
    assert_eq!(got[0].planned_minutes, Some(45));
    assert_eq!(got[1].planned_minutes, Some(2 * 1440));
    assert_eq!(got[2].planned_minutes, None);
}

// ---- 기준 3 ----

#[test]
fn filter_follows_next_cursor_until_end() {
    let mut server = Server::new();
    // mockito는 정의 순서로 맞춘다: cursor가 있는 쪽을 먼저 정의한다.
    let p3 = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("query".into(), "today".into()),
            Matcher::UrlEncoded("cursor".into(), "c3".into()),
        ]))
        .match_header("authorization", AUTH)
        .with_body(page(&[task_json("5", "")], "null"))
        .expect(1)
        .create();
    let p2 = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("query".into(), "today".into()),
            Matcher::UrlEncoded("cursor".into(), "c2".into()),
        ]))
        .match_header("authorization", AUTH)
        .with_body(page(&[task_json("3", ""), task_json("4", "")], r#""c3""#))
        .expect(1)
        .create();
    let p1 = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::UrlEncoded("query".into(), "today".into()))
        .match_header("authorization", AUTH)
        .with_body(page(&[task_json("1", ""), task_json("2", "")], r#""c2""#))
        .expect(1)
        .create();

    let got = client(&server).today().unwrap();
    p1.assert();
    p2.assert();
    p3.assert();
    let ids: Vec<&str> = got.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["1", "2", "3", "4", "5"]);
}

#[test]
fn filter_single_page_variants_are_handled_alike() {
    // 마지막 쪽 표시: null(문서), 키 없음, 빈 문자열. 셋 다 한 번만 부르고 끝나야 한다.
    for body in [
        page(&[task_json("1", "")], "null"),
        format!(r#"{{"results":[{}]}}"#, task_json("1", "")),
        page(&[task_json("1", "")], r#""""#),
    ] {
        let mut server = Server::new();
        let m = server
            .mock("GET", "/api/v1/tasks/filter")
            .match_query(Matcher::UrlEncoded("query".into(), "overdue".into()))
            .with_body(body.clone())
            .expect(1)
            .create();
        let got = client(&server).overdue().unwrap();
        m.assert();
        assert_eq!(got.len(), 1, "응답: {body}");
    }
}

#[test]
fn filter_empty_results() {
    let mut server = Server::new();
    let _m = filter_mock(&mut server, "today", page(&[], "null"));
    assert!(client(&server).today().unwrap().is_empty());
}

// ---- 기준 4 ----

#[test]
fn add_comment_posts_task_id_content_and_request_id() {
    let mut server = Server::new();
    let m = server
        .mock("POST", "/api/v1/comments")
        .match_header("authorization", AUTH)
        .match_header("x-request-id", "0f8fad5b-d9cb-469f-a165-70867728950e")
        .match_body(Matcher::PartialJsonString(
            r#"{"task_id":"2995104339","content":"실제 작업시간: 25분"}"#.into(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"c1","content":"실제 작업시간: 25분","posted_at":"2026-12-05T01:00:00.000000Z","posted_uid":"u","is_deleted":false}"#,
        )
        .expect(1)
        .create();
    client(&server)
        .add_comment(
            "2995104339",
            "실제 작업시간: 25분",
            "0f8fad5b-d9cb-469f-a165-70867728950e",
        )
        .unwrap();
    m.assert();
}

#[test]
fn close_task_posts_close() {
    let mut server = Server::new();
    let m = server
        .mock("POST", "/api/v1/tasks/2995104339/close")
        .match_header("authorization", AUTH)
        .with_status(204)
        .expect(1)
        .create();
    client(&server).close_task("2995104339").unwrap();
    m.assert();
}

#[test]
fn comments_returns_content_and_posted_at_across_pages() {
    let mut server = Server::new();
    let p2 = server
        .mock("GET", "/api/v1/comments")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("task_id".into(), "2995104339".into()),
            Matcher::UrlEncoded("cursor".into(), "k2".into()),
        ]))
        .match_header("authorization", AUTH)
        .with_body(r#"{"results":[{"id":"c2","content":"실제 작업시간: 30분","posted_at":null}],"next_cursor":null}"#)
        .expect(1)
        .create();
    let p1 = server
        .mock("GET", "/api/v1/comments")
        .match_query(Matcher::UrlEncoded("task_id".into(), "2995104339".into()))
        .match_header("authorization", AUTH)
        .with_body(r#"{"results":[{"id":"c1","content":"실제 작업시간: 25분","posted_at":"2026-12-05T01:02:03.000000Z"}],"next_cursor":"k2"}"#)
        .expect(1)
        .create();

    let got = client(&server).comments("2995104339").unwrap();
    p1.assert();
    p2.assert();
    assert_eq!(
        got,
        vec![
            Comment {
                content: "실제 작업시간: 25분".into(),
                posted_at: Some(Utc.with_ymd_and_hms(2026, 12, 5, 1, 2, 3).unwrap()),
            },
            Comment {
                content: "실제 작업시간: 30분".into(),
                posted_at: None,
            },
        ]
    );
}

// ---- 기준 5 ----

fn error_for_status(status: usize) -> SourceError {
    let mut server = Server::new();
    let _m = server
        .mock("POST", "/api/v1/tasks/1/close")
        .with_status(status)
        .with_body(r#"{"error":"x"}"#)
        .create();
    client(&server).close_task("1").unwrap_err()
}

#[test]
fn status_401_is_auth_error() {
    assert_eq!(error_for_status(401), SourceError::Auth);
}

#[test]
fn status_404_is_not_found_error() {
    assert_eq!(error_for_status(404), SourceError::NotFound);
}

#[test]
fn status_429_and_5xx_are_retryable() {
    for status in [429, 500, 502, 503] {
        let err = error_for_status(status);
        assert!(
            matches!(err, SourceError::Retryable(_)),
            "{status} → {err:?}"
        );
    }
}

#[test]
fn connection_failure_is_retryable() {
    let url = closed_port_url();
    let err = TodoistClient::with_base_url(TOKEN, url)
        .today()
        .unwrap_err();
    assert!(matches!(err, SourceError::Retryable(_)), "{err:?}");
}

#[test]
fn errors_are_not_retried() {
    let mut server = Server::new();
    let m = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::Any)
        .with_status(503)
        .expect(1)
        .create();
    let err = client(&server).today().unwrap_err();
    m.assert();
    assert!(matches!(err, SourceError::Retryable(_)));
}

// ---- 기준 6 ----

#[test]
fn token_not_in_debug_output() {
    let c = TodoistClient::with_base_url(TOKEN, "http://127.0.0.1:9");
    let dbg = format!("{c:?}");
    assert!(!dbg.contains(TOKEN), "Debug에 토큰: {dbg}");
    assert!(!dbg.contains("SECRET"), "Debug에 토큰 일부: {dbg}");
}

#[test]
fn token_not_in_error_messages() {
    let mut errors = vec![
        error_for_status(401),
        error_for_status(404),
        error_for_status(500),
        error_for_status(400),
    ];
    let url = closed_port_url();
    errors.push(
        TodoistClient::with_base_url(TOKEN, url)
            .today()
            .unwrap_err(),
    );
    // 응답 해석 실패
    let mut server = Server::new();
    let _m = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::Any)
        .with_body("not json")
        .create();
    errors.push(client(&server).today().unwrap_err());

    for err in errors {
        let shown = format!("{err} / {err:?}");
        assert!(!shown.contains("SECRET"), "오류에 토큰: {shown}");
    }
}

// ---- 기준 7 ----

#[test]
fn default_base_url_is_todoist() {
    assert_eq!(TodoistClient::DEFAULT_BASE_URL, "https://api.todoist.com");
    let c = TodoistClient::new(TOKEN);
    assert_eq!(c.base_url(), "https://api.todoist.com");
}

#[test]
fn base_url_can_be_overridden() {
    let c = TodoistClient::with_base_url(TOKEN, "http://127.0.0.1:1234");
    assert_eq!(c.base_url(), "http://127.0.0.1:1234");
}

// ---- 리뷰 수정 (PR #4) ----

/// 200 헤더와 본문 일부만 보내고 연결을 끊는 서버. 본문 읽기 중의 전송 오류를 만든다.
#[test]
fn connection_dropped_mid_body_is_retryable() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{\"results\":[",
            )
            .unwrap();
        // 약속한 길이(1000바이트)를 채우지 않고 연결을 닫는다.
    });
    let err = TodoistClient::with_base_url(TOKEN, url)
        .today()
        .unwrap_err();
    server.join().unwrap();
    assert!(matches!(err, SourceError::Retryable(_)), "{err:?}");
}

#[test]
fn malformed_json_body_is_other_not_retryable() {
    let mut server = Server::new();
    let _m = server
        .mock("GET", "/api/v1/tasks/filter")
        .match_query(Matcher::Any)
        .with_body("not json")
        .create();
    let err = client(&server).today().unwrap_err();
    assert!(matches!(err, SourceError::Other(_)), "{err:?}");
}

#[test]
fn due_with_numeric_offset_or_lowercase_z_is_fixed_and_list_survives() {
    let mut server = Server::new();
    let with_due = |id: &str, date: &str| {
        task_json(
            id,
            &format!(
                r#","due":{{"date":"{date}","is_recurring":false,"string":"x","lang":"ko","timezone":"Asia/Seoul"}}"#
            ),
        )
        .replace(r#""due":null,"#, "")
    };
    let tasks = [
        with_due("o1", "2026-12-05T14:30:00+09:00"),
        with_due("o2", "2026-12-05T05:30:00z"),
        with_due("o3", "2026-12-05T14:30:00"),
    ];
    let _m = filter_mock(&mut server, "today", page(&tasks, "null"));
    let got = client(&server).today().unwrap();
    let utc = Utc.with_ymd_and_hms(2026, 12, 5, 5, 30, 0).unwrap();
    let time = |i: usize| got[i].due.as_ref().unwrap().time;
    assert_eq!(time(0), Some(DueTime::Fixed(utc)));
    assert_eq!(time(1), Some(DueTime::Fixed(utc)));
    // 오프셋이 없으면 여전히 떠 있는 시각
    let day = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
    assert_eq!(
        time(2),
        Some(DueTime::Floating(day.and_hms_opt(14, 30, 0).unwrap()))
    );
}

// ---- 추가 기준: 고정 시각 할 일의 날짜는 로컬 날짜 (PR #4) ----

fn offset(hours: i32) -> chrono::FixedOffset {
    chrono::FixedOffset::east_opt(hours * 3600).unwrap()
}

/// due.date 하나짜리 할 일을 주입한 로컬 시간대(None이면 기본값)로 받아 Due를 돌려준다.
fn due_with_local(date: &str, local: Option<chrono::FixedOffset>) -> Due {
    let mut server = Server::new();
    let task = task_json(
        "z",
        &format!(
            r#","due":{{"date":"{date}","is_recurring":true,"string":"x","lang":"ko","timezone":"Asia/Seoul"}}"#
        ),
    )
    .replace(r#""due":null,"#, "");
    let _m = filter_mock(&mut server, "today", page(&[task], "null"));
    let base = client(&server);
    let c = match local {
        Some(off) => base.with_local_offset(off),
        None => base,
    };
    c.today().unwrap().remove(0).due.unwrap()
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

// 추가 기준 1·3: +09:00에서 23:30Z는 다음 날. 시각 값(UTC 순간)은 그대로.
#[test]
fn fixed_due_date_is_local_date_east_of_utc() {
    let due = due_with_local("2026-12-05T23:30:00Z", Some(offset(9)));
    assert_eq!(due.date, ymd(2026, 12, 6));
    assert_eq!(
        due.time,
        Some(DueTime::Fixed(
            Utc.with_ymd_and_hms(2026, 12, 5, 23, 30, 0).unwrap()
        ))
    );
    assert!(due.is_recurring);
}

// 추가 기준 1·5: -05:00에서 03:00Z는 전날.
#[test]
fn fixed_due_date_is_local_date_west_of_utc() {
    let due = due_with_local("2026-12-06T03:00:00Z", Some(offset(-5)));
    assert_eq!(due.date, ymd(2026, 12, 5));
    assert_eq!(
        due.time,
        Some(DueTime::Fixed(
            Utc.with_ymd_and_hms(2026, 12, 6, 3, 0, 0).unwrap()
        ))
    );
}

// 추가 기준 2: 로컬 날짜와 UTC 날짜가 같으면 그대로.
#[test]
fn fixed_due_date_same_local_and_utc_day_unchanged() {
    let due = due_with_local("2026-12-06T09:00:00Z", Some(offset(9)));
    assert_eq!(due.date, ymd(2026, 12, 6));
}

// 추가 기준 3: 숫자 오프셋도 같은 규칙. UTC로는 12-05 22:00이지만 +09:00 로컬 날짜는 12-06.
#[test]
fn fixed_due_numeric_offset_uses_local_date_and_keeps_instant() {
    let due = due_with_local("2026-12-06T07:00:00+09:00", Some(offset(9)));
    assert_eq!(due.date, ymd(2026, 12, 6));
    assert_eq!(
        due.time,
        Some(DueTime::Fixed(
            Utc.with_ymd_and_hms(2026, 12, 5, 22, 0, 0).unwrap()
        ))
    );
    // 다른 로컬 시간대면 그 시간대의 날짜 (-05:00 → 12-05 17:00)
    let west = due_with_local("2026-12-06T07:00:00+09:00", Some(offset(-5)));
    assert_eq!(west.date, ymd(2026, 12, 5));
}

// 추가 기준 4: 날짜만, 떠 있는 시각은 로컬 시간대와 무관하게 지금과 같다.
#[test]
fn date_only_and_floating_due_ignore_local_offset() {
    for off in [offset(9), offset(-5), offset(0)] {
        let d = due_with_local("2026-12-05", Some(off));
        assert_eq!(d.date, ymd(2026, 12, 5), "{off}");
        assert_eq!(d.time, None);
        let f = due_with_local("2026-12-05T23:30:00", Some(off));
        assert_eq!(f.date, ymd(2026, 12, 5), "{off}");
        assert_eq!(
            f.time,
            Some(DueTime::Floating(
                ymd(2026, 12, 5).and_hms_opt(23, 30, 0).unwrap()
            ))
        );
    }
}

// 추가 기준 5: 주입하지 않으면 시스템 로컬 시간대(chrono::Local). 기대값도 Local로 계산하므로
// 어느 PC 시간대에서 돌려도 맞다.
#[test]
fn fixed_due_date_defaults_to_system_local() {
    let instant = Utc.with_ymd_and_hms(2026, 12, 5, 23, 30, 0).unwrap();
    let expected = instant.with_timezone(&chrono::Local).date_naive();
    let due = due_with_local("2026-12-05T23:30:00Z", None);
    assert_eq!(due.date, expected);
}
