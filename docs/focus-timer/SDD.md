# 포커스 타이머 소프트웨어 설계 문서 (SDD, Software Design Document)

> 버전: 0.6 (초안) · 작성일: 2026-12-02 · 수정일: 2026-12-05 · 상태: 검토 대기
> 관련 문서: [PRD](./PRD.md) · [TRD](./TRD.md) · [사용자 여정](./USER-JOURNEY.md)

## 목차
1. [결론 요약](#1-결론-요약)
2. [크레이트·모듈 구조](#2-크레이트모듈-구조)
3. [실행 구조 (스레드와 이벤트)](#3-실행-구조-스레드와-이벤트)
4. [타이머 상태 기계](#4-타이머-상태-기계)
5. [데이터 모델](#5-데이터-모델)
6. [핵심 인터페이스](#6-핵심-인터페이스)
7. [주요 흐름 (시퀀스)](#7-주요-흐름-시퀀스)
   - [7-1. 시작](#7-1-시작)
   - [7-2. 자동 일시정지와 해제 알림](#7-2-자동-일시정지와-해제-알림)
   - [7-3. 종료와 기록](#7-3-종료와-기록)
   - [7-4. 비정상 종료 복구](#7-4-비정상-종료-복구)
   - [7-5. 회고 생성](#7-5-회고-생성)
8. [할 일 정렬 알고리즘](#8-할-일-정렬-알고리즘)
9. [설정 파일 구조](#9-설정-파일-구조)
10. [오류 처리](#10-오류-처리)
11. [테스트 설계](#11-테스트-설계)
12. [구현 순서](#12-구현-순서)

---

## 1. 결론 요약

- **순수 로직**(상태 기계, 시간 계산, 정렬, 회고 일정)은 `focus-timer`·`pkm-core`에 두고, **윈도우 의존 코드**는 새 바이너리 크레이트 `pkm-tray`에만 둡니다. 그래서 핵심 로직은 리눅스 CI에서도 테스트됩니다.
- 모든 입력(단축키, 잠금, 무입력, 종료)은 `TimerEvent`로 바뀌어 **하나의 명령 채널**로 상태 기계에 들어갑니다. 상태 기계는 시계를 주입받아 결정적으로 동작합니다.
- 상태 전이마다 SQLite에 저장하고, Todoist 댓글은 **outbox** 테이블을 거쳐 전송합니다. 행마다 요청 ID가 있고, 재시도 전 댓글 조회로 중복을 막습니다(Todoist는 요청 ID 헤더를 무시함).
- 종료하면 길이와 상관없이 확인 팝업을 거칩니다(2026-12-07 Master 요청). 일시정지를 뺀 시간이 1분 미만이면 팝업 버튼이 [수정] [저장 안 하고 종료] [취소]이고, 1분 이상이면 [기록] [수정] [버리기] [취소]입니다.

## 2. 크레이트·모듈 구조

```mermaid
flowchart TB
    subgraph TRAY["crates/pkm-tray (bin, cfg(windows))"]
        MAIN[main.rs<br/>단일 인스턴스·초기화]
        WINEV[win_events<br/>숨김 창·세션·전원·종료]
        HOTK[hotkeys]
        IDLE[idle_watcher<br/>무입력·화면 보호기 폴링]
        TRAYUI[tray]
        UI[ui<br/>선택 팝업·확인 팝업·설정]
        NOTI[notify<br/>토스트·대체 창]
    end
    subgraph FT["crates/focus-timer (lib)"]
        SM[state_machine]
        CALC[duration_calc]
        PICK[picker<br/>정렬·구분]
        REC[recovery]
        RETRO[retro<br/>일정·리포트 템플릿]
        SVC[service<br/>이벤트 처리 진입점]
    end
    subgraph CORE["crates/pkm-core (lib)"]
        SRC[source::TaskSource<br/>todoist]
        STORE[store<br/>SQLite·마이그레이션]
        OUT[outbox]
        CFG[config]
        CLK[clock::Clock]
        NOTE[vault::read_property<br/>2단계 이후]
    end
    MAIN --> SVC
    WINEV --> SVC
    HOTK --> SVC
    IDLE --> SVC
    UI --> SVC
    SVC --> SM
    SVC --> STORE
    SVC --> OUT
    SVC --> SRC
    PICK --> SRC
    RETRO --> STORE
    OUT --> SRC
```

| 크레이트 | 종류 | 윈도우 의존 | 책임 |
|---|---|---|---|
| `pkm-core` | lib | 없음 | Todoist 클라이언트, SQLite, outbox, 설정, 시계, 노트 속성 읽기(PKM Sync 설계 뒤, 1단계 제외) |
| `focus-timer` | lib | 없음 | 상태 기계, 시간 계산, 정렬, 복구, 회고 |
| `pkm-sync` | lib | 없음 | (별도 기능) 노트 생성 |
| `pkm-tray` | bin | 있음 | 이벤트 수집, UI, 알림, 트레이 |

## 3. 실행 구조 (스레드와 이벤트)

```mermaid
flowchart LR
    subgraph T1["메인 스레드 (윈도우 메시지 루프)"]
        W[숨김 창 WndProc<br/>WM_HOTKEY · WTS · POWER · ENDSESSION]
        TI[트레이 이벤트]
        UIW[egui 창]
    end
    subgraph T2["워커 스레드"]
        Q[(명령 채널<br/>crossbeam)]
        S[TimerService]
    end
    subgraph T3["폴링 스레드"]
        P[무입력 5초 · 보호기 2초 · 하트비트 30초 · 회고 1분]
    end
    subgraph T4["네트워크 스레드"]
        O[outbox 전송 · 할 일 캐시 갱신]
    end
    W --> Q
    TI --> Q
    UIW --> Q
    P --> Q
    Q --> S
    S -->|UI 요청| UIW
    S -->|전송 요청| O
```

- 세션 마감은 **`WM_ENDSESSION`(종료 확정, `wParam`=TRUE)에서만** 합니다. 메인 스레드가 **동기적으로** 워커에 마감 명령을 보내고 완료 응답(최대 3초)을 기다립니다. `WM_QUERYENDSESSION`에서는 마감하지 않고 종료를 허용(`TRUE`)만 응답합니다. 다른 앱이 종료를 취소하면 `WM_ENDSESSION(FALSE)`가 오며 이때도 마감하지 않습니다.
- 네트워크 호출은 워커를 막지 않습니다. 워커는 DB 기록까지만 책임집니다.

## 4. 타이머 상태 기계

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Running: Start(task)
    Running --> Paused: Pause(수동) / AutoPause(잠금·보호기·절전·무입력)
    Paused --> Running: Resume
    Running --> Confirming: Stop
    Running --> Confirming: StopAndStart(새 할 일 보관)
    Paused --> Confirming: StopAndStart(새 할 일 보관)
    Paused --> Confirming: Stop
    Confirming --> Running: Cancel → 같은 세션 이어서 (일시정지 중 종료였으면 Paused)
    Running --> Closed: Shutdown(시각)
    Paused --> Closed: Shutdown(시각)
    Closed --> Confirming: 다음 실행 시 복구 (1분 이상)
    Closed --> Idle: 다음 실행 시 복구 (1분 미만) 자동 버림
    Confirming --> Idle: Confirm(분, 완료여부) → DB 확정 + outbox
    Confirming --> Idle: Discard → discarded, outbox 없음
    Confirming --> Running: Confirm / Discard 이고 보관한 새 할 일이 있으면 그 할 일로 새 세션 시작
```

| 현재 상태 | 이벤트 | 다음 상태 | 부수 효과 |
|---|---|---|---|
| Idle | Start(task) | Running | 세션 생성, `active_session` 기록 |
| Running/Paused | Start(other) | (변화 없음) | 선택 팝업에서 새 할 일을 고른 경우. "현재 작업을 종료하고 [새 할 일]을 시작할까요?" 질문. [아니오]면 그대로 |
| Running/Paused | StopAndStart(other) | Confirming (`next = other`) | 위 질문에 [예]. Stop과 같이 `end_at` 기록(열린 일시정지 구간 닫기) 후 확인 팝업. **다음에 시작할 할 일 `other`를 Confirming 상태가 들고 있음** |
| Running | Pause / AutoPause(reason, at) | Paused | `pauses` 행 추가. 무입력이면 `at` = max(마지막 입력, 세션 시작, 직전 재개)로 **제한**해 소급 (그 앞으로 가지 않음). AutoPause면 지속 알림 |
| Paused | AutoPause | Paused | 무시 |
| Paused | Unlock / ScreenSaverEnd | Paused | "일시정지 중: [할 일]" 지속 알림 |
| Paused | Resume | Running | `pauses.end_at` 기록 |
| Running/Paused | Stop | Confirming | 열린 일시정지 구간을 `at`으로 닫고 `end_at` 기록. 확인 팝업. 일시정지를 뺀 시간이 60초 이상이면 [기록] [수정] [버리기] [취소], 60초 미만이면 [수정] [저장 안 하고 종료] [취소] |
| Confirming | Cancel | Running (일시정지 중 종료였으면 Paused) | `ended_at` 지움, `active_session` 복원. 보관한 `next`는 버림 |
| Running | Shutdown(at) | Closed | `end_at = at`, `status=auto_closed` |
| Paused | Shutdown(at) | Closed | `end_at = 일시정지 시작 시각`, **열린 `pauses` 행도 같은 시각으로 닫음**, `status=auto_closed` (정전 복구와 같은 규칙) |
| Closed | 다음 실행 시 복구 | Confirming | 일시정지 제외 60초 이상이면 복구 확인 팝업 |
| Closed | 다음 실행 시 복구 (60초 미만) | Idle | 자동 버림 (위와 같음) |
| Confirming | Confirm(minutes, complete) | Idle (`next`가 있으면 Running) | `confirmed_minutes` 저장, outbox에 댓글(+완료) 추가 (각 행에 `request_id`). [수정]도 같은 이벤트. `next`가 있으면 이어서 그 할 일로 새 세션 시작 |
| Confirming | Discard | Idle (`next`가 있으면 Running) | `status=discarded`, outbox 추가 없음. `next`가 있으면 새 세션 시작 |
| Confirming | Start / Pause / Resume / Stop | Confirming | **무시하고 확인 팝업을 앞으로 가져옴** (`FocusConfirmDialog`). 새 세션을 시작하지 않음 |
| Idle | Pause/Resume/Stop | Idle | "진행 중인 작업 없음" 알림(짧게) |

- 반복 할 일이면 확인 팝업의 완료 체크박스 문구는 "이번 회차 완료"입니다(`sessions.is_recurring`).

- 상태 전이는 순수 함수 `fn transition(state, event, now) -> (State, Vec<Effect>)`로 구현하고, `Effect`(DB 쓰기, 알림, UI 열기)는 서비스가 실행합니다.

## 5. 데이터 모델

```mermaid
erDiagram
    SESSIONS ||--o{ PAUSES : has
    SESSIONS ||--o{ OUTBOX : produces
    SESSIONS ||--o{ RETRO_SESSIONS : counted_in
    RETRO_RUNS ||--o{ RETRO_SESSIONS : includes
    SESSIONS {
        integer id PK
        text source "todoist"
        text task_id
        text task_title
        text project_name
        integer planned_minutes "nullable"
        text due_date "회차, 할 일 예정일 nullable"
        integer is_recurring "0/1"
        text started_at "UTC"
        text ended_at "nullable"
        text status "running|paused|auto_closed|confirming|confirmed|discarded"
        integer computed_seconds
        integer confirmed_minutes
        integer completed_task "0/1"
    }
    PAUSES {
        integer id PK
        integer session_id FK
        text started_at
        text ended_at "nullable"
        text reason "manual|lock|screensaver|sleep|idle"
    }
    ACTIVE_SESSION {
        integer singleton PK "항상 1"
        integer session_id
        text last_heartbeat
    }
    OUTBOX {
        integer id PK
        integer session_id FK
        text kind "comment|close_task"
        text request_id "UUID, 행 생성 때 한 번, 재시도 때 같은 값"
        text payload "JSON"
        text created_at
        integer attempts
        text next_try_at
        text last_error
    }
    RETRO_RUNS {
        text kind "weekly|monthly|quarterly"
        text period_start "직전 같은 종류 실행 시각, 첫 실행은 달력 기간 시작"
        text period_end "이번 실행 시각"
        text generated_at
        text path
    }
    RETRO_SESSIONS {
        text kind "weekly|monthly|quarterly"
        integer session_id FK
        text period_start "집계된 리포트"
    }
```

| 테이블 | 핵심 제약 |
|---|---|
| `sessions` | 진행 중(`running`/`paused`)은 최대 1개 (부분 고유 인덱스). `discarded`는 로컬에만 남고 outbox가 없음. `due_date`는 회고에서 `(task_id, due_date)` 묶음에 사용 |
| `active_session` | 행 1개. 하트비트 전용으로 쓰기 부담 최소화 |
| `outbox` | 성공 시 삭제, `attempts`와 `next_try_at`으로 백오프. `request_id` 고유. 한 세션은 `comment` 1행 + (완료 체크 시) `close_task` 1행이며, `close_task`는 같은 세션의 `comment` 행이 없어진(성공한) 뒤에만 전송 |
| `retro_sessions` | `(kind, session_id)` 기본 키 → 같은 세션이 같은 종류 리포트에 두 번 집계되지 않음. 리포트 저장 성공 뒤 `retro_runs` INSERT와 **같은 트랜잭션**에서 기록 |
| `retro_runs` | `(kind, period_start)` 기본 키 → 중복 생성 방지. 기간은 `[period_start, period_end)`이고 다음 실행의 `period_start`는 이번 `period_end`. `path`는 실제 저장 경로(번호가 붙었으면 그 이름) |

## 6. 핵심 인터페이스

```rust
// pkm-core
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub trait TaskSource: Send + Sync {
    fn today(&self) -> Result<Vec<Task>>;
    fn overdue(&self) -> Result<Vec<Task>>;
    /// request_id: 재시도 때 같은 값. `X-Request-Id`로 보내지만 서버가 무시하므로 효과 없음
    fn add_comment(&self, task_id: &str, content: &str, request_id: &str) -> Result<()>;
    /// 재시도 전 중복 확인용 (유일한 중복 방지 수단)
    fn comments(&self, task_id: &str) -> Result<Vec<Comment>>;
    fn close_task(&self, task_id: &str) -> Result<()>;
}

pub struct Due {
    pub date: NaiveDate,             // 회차. 고정 시각이면 로컬 시간대 날짜
    pub time: Option<DueTime>,       // 날짜만이면 None
    pub is_recurring: bool,
}

pub enum DueTime {
    Floating(NaiveDateTime),         // 오프셋 없는 시각: 사용자 로컬 시각
    Fixed(DateTime<Utc>),            // Z·숫자 오프셋이 붙은 시각
}

pub struct Task {
    pub id: String,
    pub title: String,
    pub project_id: String,          // 프로젝트 이름 대신 id만
    pub priority: Priority,          // P1..P4
    pub due: Option<Due>,
    pub planned_minutes: Option<u32>,
}

// focus-timer
pub enum TimerEvent {
    Start(Task), Pause, Resume, Stop,
    AutoPause { reason: PauseReason, at: DateTime<Utc> },
    Unlocked, ScreenSaverEnded,
    Shutdown { at: DateTime<Utc> },
    Confirm { minutes: u32, complete_task: bool },
    Discard,
    StopAndStart(Task),      // 진행 중 다른 할 일 시작: 종료 확인 뒤 이 할 일을 시작
}

pub enum Effect {
    Persist(StoreOp),
    Notify(Notice),          // 지속 알림 여부 포함
    OpenConfirmDialog(ConfirmRequest),   // next: Option<Task>를 들고 있음
    FocusConfirmDialog,                  // Confirming 중 단축키: 팝업 앞으로
    EnqueueOutbox(OutboxItem),
}

pub fn transition(s: &State, e: TimerEvent, now: DateTime<Utc>)
    -> (State, Vec<Effect>);

// focus-timer::retro
/// 주간 회고 파일명: 실행 시각(로컬) 날짜의 ISO 8601 주차 ("2026-W49.md").
/// chrono의 iso_week()를 사용하고 직접 계산하지 않음. week_start 설정은 쓰지 않음
pub fn weekly_file_name(run_date: NaiveDate) -> String {
    let w = run_date.iso_week();
    format!("{}-W{:02}.md", w.year(), w.week())
}

pub fn comment_text(minutes: u32) -> String {
    format!("실제 작업시간: {minutes}분")
}
```

## 7. 주요 흐름 (시퀀스)

### 7-1. 시작

```mermaid
sequenceDiagram
    actor U as 사용자
    participant W as pkm-tray
    participant S as TimerService
    participant C as 할 일 캐시
    participant DB as SQLite
    U->>W: Ctrl+Alt+백틱
    W->>C: 오늘(+기한 지난) 목록
    C-->>W: 캐시 즉시 반환 (백그라운드 갱신)
    W-->>U: 선택 팝업 (정렬·구분선)
    U->>W: 할 일 선택 (Enter)
    W->>S: Start(task)
    S->>DB: sessions INSERT, active_session 갱신
    S-->>W: 트레이 툴팁 "진행 중 00:00"
```

### 7-2. 자동 일시정지와 해제 알림

```mermaid
sequenceDiagram
    participant OS as 윈도우
    participant W as pkm-tray
    participant S as TimerService
    participant DB as SQLite
    actor U as 사용자
    OS->>W: WTS_SESSION_LOCK
    W->>S: AutoPause(lock, now)
    S->>DB: pauses INSERT
    S-->>W: Notify(지속) "[할 일] 일시정지됨"
    OS->>W: WTS_SESSION_UNLOCK
    W->>S: Unlocked
    S-->>W: Notify(지속) "일시정지 중: [할 일] · 경과 42분"
    W-->>U: 토스트 [재개] [확인]
    U->>W: [재개]
    W->>S: Resume
    S->>DB: pauses.ended_at 갱신
```

### 7-3. 종료와 기록

```mermaid
sequenceDiagram
    actor U as 사용자
    participant W as pkm-tray
    participant S as TimerService
    participant DB as SQLite
    participant N as 네트워크 스레드
    participant TD as Todoist
    U->>W: Ctrl+Alt+2
    W->>S: Stop
    S->>DB: 열린 일시정지 닫기, ended_at
    S->>DB: status=confirming
    alt 일시정지 제외 1분 미만
        S-->>W: 확인 팝업 "작업시간이 1분 미만입니다" 수정, 저장 안 하고 종료, 취소
        alt 수정
            U->>W: [수정] → 분 입력 → [기록]
            W->>S: Confirm(입력값, complete)
        else 저장 안 하고 종료
            U->>W: [저장 안 하고 종료]
            W->>S: Discard
            S->>DB: status=discarded (outbox 없음)
        end
    else 1분 이상
        S-->>W: 확인 팝업 "실제 작업시간 100분 기록할까요?" 기록 수정 버리기
        alt 기록
            U->>W: [기록] (+완료 체크 여부)
            W->>S: Confirm(계산값, complete)
        else 수정
            U->>W: [수정] → 계산값이 채워진 분 입력 → [확인]
            W->>S: Confirm(입력값, complete)
        else 버리기
            U->>W: [버리기]
            W->>S: Discard
            S->>DB: status=discarded (outbox 없음)
        end
    end
    opt Confirm인 경우
        S->>DB: confirmed_minutes, outbox INSERT (comment, close_task 각자 request_id, 같은 트랜잭션)
        S->>N: 전송 요청
        N->>TD: POST comments "실제 작업시간: 100분" (재시도 전 댓글 조회로 중복 확인)
        N->>DB: comment 행 DELETE (실패 시 attempts+1, 백오프)
        opt 완료 체크, comment 성공 뒤에만
            N->>TD: POST tasks/{id}/close
            N->>DB: close_task 행 DELETE
        end
    end
```

- 응답이 끊겨 재시도할 때는 보내기 전에 해당 할 일의 댓글을 조회해, 행 생성 시각 5분 전 이후의 같은 내용 댓글이 있으면 성공으로 처리합니다. 같은 `request_id`를 `X-Request-Id`로 보내지만 Todoist가 무시하므로 중복 방지 수단이 아닙니다([TRD 5](./TRD.md#5-todoist-api-요구사항)).
- 같은 할 일을 다시 집중하면 새 세션이 되어 댓글이 하나 더 달립니다(합산은 회고).
- 진행 중 다른 할 일을 고르면 `StopAndStart(task)`로 위 확인 흐름을 거친 뒤, 확인 결과(기록·수정·버리기)와 상관없이 보관해 둔 `task`로 새 세션을 시작합니다(`Start` 흐름 7-1은 선택 팝업 이후와 같음).

### 7-4. 비정상 종료 복구

```mermaid
sequenceDiagram
    participant W as pkm-tray (재실행)
    participant R as recovery
    participant DB as SQLite
    actor U as 사용자
    W->>R: 시작 시 점검
    R->>DB: running/paused 세션 조회
    alt 진행 중 세션 있음 (강제 종료·정전)
        R->>DB: ended_at = last_heartbeat (일시정지 중이면 일시정지 시작), 열린 pauses도 같은 시각으로 닫음, status=auto_closed
    end
    R->>DB: auto_closed / confirming 세션 조회
    alt 일시정지 제외 1분 미만
        R->>DB: status=discarded (outbox 없음)
        R-->>W: 짧은 알림
    else 1분 이상
        R-->>W: 확인 팝업 "이전 세션 [할 일] 63분으로 자동 마감됨. 기록할까요?" 기록 수정 버리기
        U->>W: [기록] / [수정](분 입력) / [버리기]
        W->>DB: 확정 + outbox (버리기는 discarded만)
    end
```

### 7-5. 회고 생성

```mermaid
sequenceDiagram
    participant P as 폴링 스레드 (1분)
    participant RT as retro
    participant DB as SQLite
    participant V as 저장 경로
    P->>RT: 지금 실행할 회고?
    RT->>DB: retro_runs 조회
    RT-->>P: weekly 미생성 (직전 실행 2026-11-28 21:50)
    P->>RT: 생성
    RT->>DB: 기간 = 직전 period_end ~ 지금, confirmed이면서 retro_sessions에 없는 세션 집계 ((task_id, due_date)별 계획·실제 합산)
    RT->>DB: 미확정(confirming, auto_closed) 세션 건수 조회
    RT->>V: 파일명 2026-W49.md (ISO 주차), 같은 경로에 파일이 있으면 번호를 붙여 새 파일로 저장
    RT->>DB: 한 트랜잭션: retro_runs INSERT (period_start, period_end, path) + 집계한 세션의 retro_sessions INSERT
```

## 8. 할 일 정렬 알고리즘

```mermaid
flowchart TB
    A[오늘 할 일] --> S1[정렬]
    B{기한 지난 할 일<br/>체크박스?} -- 예 --> C[기한 지난 할 일] --> S2[정렬]
    S1 --> L[목록]
    S2 --> D[구분선] --> L
```

- 오늘 목록과 기한 지난 목록을 합칠 때 **`id`로 중복을 제거**하고 오늘 목록을 우선합니다. 같은 할 일이 두 필터에 모두 나올 수 있기 때문입니다.
- 각 목록은 `results`·`next_cursor` 쪽 단위로 오므로 `TaskSource` 구현이 끝까지 받아 하나로 합친 뒤 정렬합니다.

정렬 키 (사용자 확인 2026-12-02):

| 순서 | 키 | 비고 |
|---|---|---|
| 1 | 중요도 | 높은 순 P1 → P4 (API `priority` 4 → 1) |
| 2 | 예정 시각 | 이른 순. 기한 지난 목록은 날짜까지 포함해 비교 (오래된 것이 먼저) |
| 3 | 제목 | 예정 시각이 **같거나 없으면** 가나다순 |

- 예정 시각이 없는 할 일은 같은 중요도 안에서 시각 있는 할 일 뒤에 두고, 그들끼리는 가나다순입니다.

## 9. 설정 파일 구조

```toml
[general]
autostart = true

[hotkeys]
start = "Ctrl+Alt+`"
pause_resume = "Ctrl+Alt+1"
stop = "Ctrl+Alt+2"

[timer]
idle_pause_minutes = 10        # 0 = 사용 안 함
heartbeat_seconds = 30
pomodoro_enabled = false
pomodoro_minutes = 25

[picker]
show_overdue = false           # 마지막 체크 상태 기억

[retro]
week_start = "Sun"                # 주간 기준 요일(한 주의 시작 요일). 첫 실행의 기간 시작에만 사용 (파일 번호는 ISO 주차라 무관)

[retro.weekly]
enabled = true
weekday = "Sat"                # 실행 요일 (설정 화면에서 변경)
time = "21:50"                 # 실행 시각 (설정 화면에서 변경)
path = ""                      # 볼트 안 폴더 경로
title_format = "{YYYY}-W{WW}"  # ISO 주차, 파일명 2026-W49.md (WW 두 자리)

[retro.monthly]
enabled = true
rule = "last_weekday_of_month"
weekday = "Fri"
time = "15:00"
path = ""
title_format = "TBD"

[retro.quarterly]
enabled = true
rule = "last_weekday_of_quarter"   # 3·6·9·12월
weekday = "Fri"
time = "15:00"
path = ""
title_format = "TBD"
```

## 10. 오류 처리

| 상황 | 처리 |
|---|---|
| 단축키 등록 실패 (`RegisterHotKey`) | 트레이 경고 + 설정 화면에서 다른 조합 안내. 프로그램 안에서만 처리되는 단축키와의 충돌은 감지 못 하고 우리 등록이 가로챔 (한계) |
| Todoist 401 | 토큰 재입력 알림, outbox 보류 |
| Todoist 429·5xx·네트워크 | outbox 백오프 재시도, 트레이 아이콘에 "미전송 N건" |
| 할 일이 이미 삭제됨(404) | 댓글 포기, 로컬 기록은 유지, 알림 |
| DB 쓰기 실패 | 타이머 시작 거부, 오류 알림 (기록 없는 타이머 금지) |
| 토스트 실패 | 자체 최상위 창으로 대체 |
| 회고 경로 없음/쓰기 불가 | 알림, 다음 점검 때 재시도 |
| 회고 파일 이름 충돌 | 덮어쓰지 않고 ` (2)`, ` (3)`… 중 첫 빈 이름으로 저장 |
| 댓글 전송 응답 유실(시간 초과) | 재시도 전 댓글 조회로 중복 확인 (`request_id` 헤더는 서버가 무시) |

## 11. 테스트 설계

| 테스트 | 검증 내용 |
|---|---|
| `transition_*` | 표 4의 모든 전이와 무시되는 이벤트 |
| `duration_excludes_pauses` | 일시정지 구간 차감 |
| `rounding_rules` | 60초 미만은 확인 팝업으로 물음(복구된 세션은 버림), 60초→1분, 89초→1분, 90초→2분 |
| `idle_pause_backdates` | 무입력 일시정지가 마지막 입력 시각으로 소급 |
| `idle_backdate_clamped` | 마지막 입력이 세션 시작·직전 재개보다 앞서면 둘 중 늦은 시각으로 제한 (일시정지 시작 = 셋 중 가장 늦은 시각) |
| `recovery_uses_heartbeat` | 진행 중 세션 → 하트비트로 마감 |
| `recovery_when_paused` | 일시정지 중 강제 종료 → 일시정지 시작 시각으로 마감 |
| `shutdown_closes_exactly` | Shutdown 이벤트 시각으로 마감 |
| `transition_confirming_ignores_hotkeys` | Confirming 중 Start·Pause·Resume·Stop은 상태 변화 없이 `FocusConfirmDialog`만 |
| `start_while_running_flow` | 진행 중 시작(다른 할 일) → 종료 질문 [예] → 확인 팝업 → [기록]·[버리기] 뒤 새 세션 시작. 1분 미만이어도 1분 미만 확인 팝업을 거침. [아니오]면 그대로 |
| `picker_dedup_today_overdue` | 오늘·기한 지난 목록에 같은 id가 있으면 한 번만, 오늘 목록에 표시 |
| `todoist_list_pagination` | (`mockito`) 목록 응답이 여러 쪽이면 끝까지 받아 합침, 쪽 넘김이 없는 응답도 동일 동작 |
| `picker_sort_and_divider` | 중요도→시각→가나다 정렬, 시각 동률·없음 처리, 구분선 위치 |
| `comment_format` | 정확히 `실제 작업시간: N분` |
| `outbox_retry_backoff` | 실패 시 재시도 간격 증가, 성공 시 삭제 |
| `outbox_no_duplicate_comment` | 서버는 성공했지만 응답이 유실된 뒤 재시도해도 댓글 1개 (재시도 전 댓글 조회 확인) |
| `outbox_close_after_comment` | `close_task`는 같은 세션의 `comment` 성공 뒤에만 전송 |
| `shutdown_while_paused_closes_pause` | 일시정지 중 종료 시 종료 시각 = 일시정지 시작 시각, 열린 구간이 닫혀 시간이 부풀거나 음수가 되지 않음 |
| `discard_writes_no_comment` | [버리기]·[저장 안 하고 종료]·복구의 1분 미만 자동 버림 시 outbox에 아무것도 추가되지 않고 `discarded`로 남음 |
| `store_survives_kill_after_confirm` | 확정·outbox 추가 직후 강제 종료해도 다음 실행에 세션·outbox 유지 (`synchronous=FULL`) |
| `retro_period_no_gap` | 연속한 두 회고 기간 사이에 빠지는 세션 없음 (경계 시각 세션은 한 기간에만) |
| `retro_includes_late_confirmed` | 실행 때 미확정이던 세션은 "미확정 N건"으로만 표시되고, 확정 뒤 다음 리포트에 "늦게 확정"으로 포함. 두 리포트에 중복 집계되지 않음 (`retro_sessions`) |
| `retro_week_number_iso` | ISO 주차 파일명 (`weekly_file_name`): 2026-11-28 → `2026-W48`, 2026-12-05 → `2026-W49`, 2026-12-26 → `2026-W52`, **2027-01-02 → `2026-W53`**, 2027-01-09 → `2027-W01`, 2023-01-01(일) → `2022-W52`, 2020-12-31 → `2020-W53`(53주 해). 두 자리 채움, `week_start` 설정과 무관 |
| `retro_weekly_default_sat_2150` | 기본 설정이면 주간 회고는 토요일 21:50에 실행되고 `week_start`는 일요일. 첫 실행 기간은 직전 일요일 00:00부터 |
| `retro_week_start_first_run` | `week_start`(일요일·월요일 등)에 따라 첫 실행 `period_start`만 달라지고 파일명은 같음 |
| `retro_never_overwrites` | 같은 경로 파일이 있으면 ` (2)`, ` (3)`으로 새 이름 저장, 기존 파일 내용 불변 |
| `retro_groups_recurring_by_due` | 같은 할 일의 여러 세션은 합산, 반복 할 일은 `(task_id, due_date)`별로 분리 |
| `retro_last_friday` | 2026~2028년 월·분기 마지막 금요일 표 대조 |
| `retro_catch_up_once` | 놓친 회고를 한 번만 생성 |
| 수동 점검표 | 잠금, 화면 보호기, 절전, 윈도우 종료(다른 앱이 종료를 취소한 경우 세션이 마감되지 않음), 작업 관리자 강제 종료, 알림 지속, 단축키 등록 실패 알림 |

## 12. 구현 순서

| 순서 | 범위 | 완료 기준 |
|---|---|---|
| 1 | `pkm-core`: Clock, Config, Store(스키마), TaskSource(Todoist), Outbox | 단위·mockito 테스트 통과 |
| 2 | `focus-timer`: 상태 기계, 시간 계산, 정렬, 복구 | 위 테스트 표 통과 |
| 3 | `pkm-tray` 스파이크: 숨김 창 + 단축키 + 트레이 + egui 창 + 토스트 | 윈도우 11 수동 확인 |
| 4 | `pkm-tray`: 자동 일시정지, 종료 처리, 확인 팝업, 설정 | 수동 점검표 통과 |
| 5 | 회고: 일정·실행·설정 탭 (본문·제목은 사용자와 확정 후) | 일정 테스트 + 샘플 리포트 |
