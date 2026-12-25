-- 0003: log aktivitas tool + todo per sesi

CREATE TABLE activity (
    id           TEXT PRIMARY KEY,
    session_id   TEXT,
    ts           TEXT NOT NULL,
    tool         TEXT NOT NULL,
    args_json    TEXT NOT NULL,
    ok           INTEGER NOT NULL DEFAULT 1,
    summary      TEXT NOT NULL DEFAULT '',
    duration_ms  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_activity_ts ON activity(ts DESC);
CREATE INDEX idx_activity_session ON activity(session_id);

CREATE TABLE todos (
    session_id   TEXT PRIMARY KEY,
    items_json   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
