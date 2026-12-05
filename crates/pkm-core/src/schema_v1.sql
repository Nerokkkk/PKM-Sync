-- 스키마 버전 1 (SDD 5장). 마이그레이션 때 한 트랜잭션으로 실행한다.

CREATE TABLE sessions (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    task_id TEXT NOT NULL,
    task_title TEXT NOT NULL,
    project_name TEXT NOT NULL,
    planned_minutes INTEGER,
    due_date TEXT,
    is_recurring INTEGER NOT NULL CHECK (is_recurring IN (0, 1)),
    started_at TEXT NOT NULL,
    ended_at TEXT,
    status TEXT NOT NULL
        CHECK (status IN ('running', 'paused', 'auto_closed', 'confirming', 'confirmed', 'discarded')),
    computed_seconds INTEGER NOT NULL,
    confirmed_minutes INTEGER NOT NULL,
    completed_task INTEGER NOT NULL CHECK (completed_task IN (0, 1))
);

-- 진행 중(running/paused) 세션은 최대 1개. 모든 진행 중 행이 같은 키(1)를 가져 두 번째 행이 거부된다.
CREATE UNIQUE INDEX sessions_one_active ON sessions ((1))
    WHERE status IN ('running', 'paused');

CREATE TABLE pauses (
    id INTEGER PRIMARY KEY,
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    started_at TEXT NOT NULL,
    ended_at TEXT,
    reason TEXT NOT NULL CHECK (reason IN ('manual', 'lock', 'screensaver', 'sleep', 'idle'))
);

CREATE INDEX pauses_session ON pauses (session_id);

CREATE TABLE active_session (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    last_heartbeat TEXT NOT NULL
);

CREATE TABLE outbox (
    id INTEGER PRIMARY KEY,
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    kind TEXT NOT NULL CHECK (kind IN ('comment', 'close_task')),
    request_id TEXT NOT NULL UNIQUE,
    payload TEXT NOT NULL,
    created_at TEXT NOT NULL,
    attempts INTEGER NOT NULL,
    next_try_at TEXT NOT NULL,
    last_error TEXT
);

CREATE INDEX outbox_session ON outbox (session_id);

CREATE TABLE retro_runs (
    kind TEXT NOT NULL CHECK (kind IN ('weekly', 'monthly', 'quarterly')),
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    generated_at TEXT NOT NULL,
    path TEXT NOT NULL,
    PRIMARY KEY (kind, period_start)
);

CREATE TABLE retro_sessions (
    kind TEXT NOT NULL CHECK (kind IN ('weekly', 'monthly', 'quarterly')),
    session_id INTEGER NOT NULL REFERENCES sessions (id),
    period_start TEXT NOT NULL,
    PRIMARY KEY (kind, session_id)
);
