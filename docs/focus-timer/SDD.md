# 포커스 타이머 소프트웨어 설계 문서 (SDD, Software Design Document)

> 버전: 0.1 (초안) · 작성일: 2026-12-02 · 상태: 검토 대기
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
- 상태 전이마다 SQLite에 저장하고, Todoist 댓글은 **outbox** 테이블을 거쳐 전송합니다.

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
        NOTE[vault::read_property]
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
| `pkm-core` | lib | 없음 | Todoist 클라이언트, SQLite, outbox, 설정, 시계, 노트 속성 읽기 |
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

- `WM_ENDSESSION`은 메인 스레드에서 **동기적으로** 워커에 마감 명령을 보내고 완료 응답(최대 3초)을 기다립니다.
- 네트워크 호출은 워커를 막지 않습니다. 워커는 DB 기록까지만 책임집니다.

## 4. 타이머 상태 기계

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Running: Start(task)
    Running --> Paused: Pause(수동) / AutoPause(잠금·보호기·절전·무입력)
    Paused --> Running: Resume
    Running --> Confirming: Stop
    Paused --> Confirming: Stop
    Running --> Closed: Shutdown(시각)
    Paused --> Closed: Shutdown(시각)
    Closed --> Confirming: 다음 실행 시 복구
    Confirming --> Idle: Confirm(분, 완료여부) → DB 확정 + outbox
    Confirming --> Idle: Discard (기록 안 함, 확인 후)
```

| 현재 상태 | 이벤트 | 다음 상태 | 부수 효과 |
|---|---|---|---|
| Idle | Start(task) | Running | 세션 생성, `active_session` 기록 |
| Running | Start(other) | (변화 없음) | "현재 작업 종료 후 시작?" 질문 |
| Running | Pause / AutoPause(reason, at) | Paused | `pauses` 행 추가 (`at` 소급 가능), AutoPause면 지속 알림 |
| Paused | AutoPause | Paused | 무시 |
| Paused | Unlock / ScreenSaverEnd | Paused | "일시정지 중: [할 일]" 지속 알림 |
| Paused | Resume | Running | `pauses.end_at` 기록 |
| Running/Paused | Stop | Confirming | `end_at` 기록, 확인 팝업 |
| Running/Paused | Shutdown(at) | Closed | `end_at = at`, `status=auto_closed` |
| Confirming | Confirm(minutes, complete) | Idle | `confirmed_minutes` 저장, outbox에 댓글(+완료) 추가 |
| Idle | Pause/Resume/Stop | Idle | "진행 중인 작업 없음" 알림(짧게) |

- 상태 전이는 순수 함수 `fn transition(state, event, now) -> (State, Vec<Effect>)`로 구현하고, `Effect`(DB 쓰기, 알림, UI 열기)는 서비스가 실행합니다.

## 5. 데이터 모델

```mermaid
erDiagram
    SESSIONS ||--o{ PAUSES : has
    SESSIONS ||--o| OUTBOX : produces
    SESSIONS {
        integer id PK
        text source "todoist"
        text task_id
        text task_title
        text project_name
        integer planned_minutes "nullable"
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
        text payload "JSON"
        integer attempts
        text next_try_at
        text last_error
    }
    RETRO_RUNS {
        text kind "weekly|monthly|quarterly"
        text period_key "2026-W49 등"
        text generated_at
        text path
    }
```

| 테이블 | 핵심 제약 |
|---|---|
| `sessions` | 진행 중(`running`/`paused`)은 최대 1개 (부분 고유 인덱스) |
| `active_session` | 행 1개. 하트비트 전용으로 쓰기 부담 최소화 |
| `outbox` | 성공 시 삭제, `attempts`와 `next_try_at`으로 백오프 |
| `retro_runs` | `(kind, period_key)` 기본 키 → 중복 생성 방지 |

## 6. 핵심 인터페이스

```rust
// pkm-core
pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub trait TaskSource: Send + Sync {
    fn today(&self) -> Result<Vec<Task>>;
    fn overdue(&self) -> Result<Vec<Task>>;
    fn add_comment(&self, task_id: &str, content: &str) -> Result<()>;
    fn close_task(&self, task_id: &str) -> Result<()>;
}

pub struct Task {
    pub id: String,
    pub title: String,
    pub project: String,
    pub priority: Priority,          // P1..P4
    pub due: Option<Due>,            // date 또는 datetime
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
}

pub enum Effect {
    Persist(StoreOp),
    Notify(Notice),          // 지속 알림 여부 포함
    OpenConfirmDialog(ConfirmRequest),
    EnqueueOutbox(OutboxItem),
}

pub fn transition(s: &State, e: TimerEvent, now: DateTime<Utc>)
    -> (State, Vec<Effect>);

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
    U->>W: Ctrl+Alt+F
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
    U->>W: Ctrl+Alt+S
    W->>S: Stop
    S->>DB: ended_at, status=confirming
    S-->>W: 확인 팝업 "실제 작업시간 100분 기록할까요?"
    alt 예
        U->>W: [예] (+완료 체크 여부)
    else 아니오
        U->>W: [아니오] → 분 입력 → [확인]
    end
    W->>S: Confirm(minutes, complete)
    S->>DB: confirmed_minutes, outbox INSERT (같은 트랜잭션)
    S->>N: 전송 요청
    N->>TD: POST comments "실제 작업시간: 100분"
    opt 완료 체크
        N->>TD: POST tasks/{id}/close
    end
    N->>DB: outbox DELETE (실패 시 attempts+1, 백오프)
```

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
        R->>DB: ended_at = last_heartbeat (일시정지 중이면 일시정지 시작), status=auto_closed
    end
    R->>DB: auto_closed / confirming 세션 조회
    R-->>W: 확인 팝업 "이전 세션 [할 일] 63분으로 자동 마감됨. 기록할까요?"
    U->>W: 예 / 아니오(직접 입력)
    W->>DB: 확정 + outbox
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
    RT-->>P: weekly 2026-W49 미생성
    P->>RT: 생성
    RT->>DB: 기간 내 confirmed 세션 집계 (할 일별 계획·실제)
    RT->>V: 마크다운 저장 (제목·본문 템플릿 TBD)
    RT->>DB: retro_runs INSERT
```

## 8. 할 일 정렬 알고리즘

```mermaid
flowchart TB
    A[오늘 할 일] --> S1[정렬]
    B{기한 지난 할 일<br/>체크박스?} -- 예 --> C[기한 지난 할 일] --> S2[정렬]
    S1 --> L[목록]
    S2 --> D[구분선] --> L
```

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
start = "Ctrl+Alt+F"
pause_resume = "Ctrl+Alt+P"
stop = "Ctrl+Alt+S"

[timer]
idle_pause_minutes = 10        # 0 = 사용 안 함
heartbeat_seconds = 30
pomodoro_enabled = false
pomodoro_minutes = 25

[picker]
show_overdue = false           # 마지막 체크 상태 기억

[retro.weekly]
enabled = true
weekday = "Fri"
time = "15:00"
path = ""                      # 볼트 안 폴더 경로
title_format = "TBD"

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
| 단축키 등록 실패 | 트레이 경고 + 설정 화면에서 다른 조합 안내 |
| Todoist 401 | 토큰 재입력 알림, outbox 보류 |
| Todoist 429·5xx·네트워크 | outbox 백오프 재시도, 트레이 아이콘에 "미전송 N건" |
| 할 일이 이미 삭제됨(404) | 댓글 포기, 로컬 기록은 유지, 알림 |
| DB 쓰기 실패 | 타이머 시작 거부, 오류 알림 (기록 없는 타이머 금지) |
| 토스트 실패 | 자체 최상위 창으로 대체 |
| 회고 경로 없음/쓰기 불가 | 알림, 다음 점검 때 재시도 |

## 11. 테스트 설계

| 테스트 | 검증 내용 |
|---|---|
| `transition_*` | 표 4의 모든 전이와 무시되는 이벤트 |
| `duration_excludes_pauses` | 일시정지 구간 차감 |
| `rounding_rules` | 29초→0분→최소 1분, 30초 올림 |
| `idle_pause_backdates` | 무입력 일시정지가 마지막 입력 시각으로 소급 |
| `recovery_uses_heartbeat` | 진행 중 세션 → 하트비트로 마감 |
| `recovery_when_paused` | 일시정지 중 강제 종료 → 일시정지 시작 시각으로 마감 |
| `shutdown_closes_exactly` | Shutdown 이벤트 시각으로 마감 |
| `picker_sort_and_divider` | 중요도→시각→가나다 정렬, 시각 동률·없음 처리, 구분선 위치 |
| `comment_format` | 정확히 `실제 작업시간: N분` |
| `outbox_retry_backoff` | 실패 시 재시도 간격 증가, 성공 시 삭제 |
| `retro_last_friday` | 2026~2028년 월·분기 마지막 금요일 표 대조 |
| `retro_catch_up_once` | 놓친 회고를 한 번만 생성 |
| 수동 점검표 | 잠금, 화면 보호기, 절전, 윈도우 종료, 작업 관리자 강제 종료, 알림 지속 |

## 12. 구현 순서

| 순서 | 범위 | 완료 기준 |
|---|---|---|
| 1 | `pkm-core`: Clock, Config, Store(스키마), TaskSource(Todoist), Outbox | 단위·mockito 테스트 통과 |
| 2 | `focus-timer`: 상태 기계, 시간 계산, 정렬, 복구 | 위 테스트 표 통과 |
| 3 | `pkm-tray` 스파이크: 숨김 창 + 단축키 + 트레이 + egui 창 + 토스트 | 윈도우 11 수동 확인 |
| 4 | `pkm-tray`: 자동 일시정지, 종료 처리, 확인 팝업, 설정 | 수동 점검표 통과 |
| 5 | 회고: 일정·실행·설정 탭 (본문·제목은 사용자와 확정 후) | 일정 테스트 + 샘플 리포트 |
