# PKM Sync

Todoist / TickTick의 할 일을 읽어 규칙에 따라 로컬 Obsidian 볼트에 노트를 만들고,
집중 타이머로 계획 시간과 실제 작업 시간을 기록해 회고에 쓰도록 하는 Rust 프로그램입니다.
윈도우 11 전역 단축키로 동작하는 것을 목표로 합니다.

## 상태

뼈대(skeleton)만 있는 초기 단계입니다. 기능은 아직 없습니다.

## 구조

| 크레이트 | 역할 |
|---|---|
| `crates/pkm-core` | 공통 라이브러리: 할 일 소스(Todoist·TickTick), 설정, 노트 경로 규칙, 저장소 |
| `crates/pkm-sync` | 할 일 분류 규칙과 Obsidian 노트·속성·초안 생성 |
| `crates/focus-timer` | 시작·일시정지·종료 상태 기계와 실제 작업 시간 기록 |

## 빌드와 테스트

```sh
cargo build
cargo test
```

## 문서

| 문서 | 내용 |
|---|---|
| [포커스 타이머 PRD](docs/focus-timer/PRD.md) | 제품 요구사항 |
| [포커스 타이머 TRD](docs/focus-timer/TRD.md) | 기술 요구사항 |
| [포커스 타이머 SDD](docs/focus-timer/SDD.md) | 소프트웨어 설계 |
| [포커스 타이머 사용자 여정](docs/focus-timer/USER-JOURNEY.md) | 시나리오별 사용 흐름 |
