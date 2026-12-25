-- 0002: sesi, pesan, bagian pesan

CREATE TABLE sessions (
    id                 TEXT PRIMARY KEY,
    title              TEXT NOT NULL,
    model_id           TEXT REFERENCES models(id) ON DELETE SET NULL,
    status             TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    parent_session_id  TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    compacted_into     TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

CREATE INDEX idx_sessions_updated ON sessions(updated_at DESC);

CREATE TABLE messages (
    id             TEXT PRIMARY KEY,
    session_id     TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role           TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
    created_at     TEXT NOT NULL,
    input_tokens   INTEGER,
    output_tokens  INTEGER,
    feedback       INTEGER
);

CREATE INDEX idx_messages_session ON messages(session_id, created_at);

CREATE TABLE parts (
    id             TEXT PRIMARY KEY,
    message_id     TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    seq            INTEGER NOT NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('text', 'reasoning', 'tool_call', 'tool_result')),
    content        TEXT NOT NULL,
    tool_call_id   TEXT,
    tool_name      TEXT,
    tool_status    TEXT,
    created_at     TEXT NOT NULL
);

CREATE INDEX idx_parts_message ON parts(message_id, seq);
