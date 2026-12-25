-- 0005: memori jangka panjang, profil pengguna, umpan balik

CREATE TABLE memories (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL CHECK (kind IN ('fact', 'preference', 'correction', 'project')),
    content       TEXT NOT NULL,
    pinned        INTEGER NOT NULL DEFAULT 0,
    source        TEXT NOT NULL DEFAULT 'ai',      -- ai | user | eval
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    last_used_at  TEXT,
    use_count     INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_memories_kind ON memories(kind);

-- Pencarian teks penuh untuk memori (FTS5, tokenizer unicode61, sinkron via trigger).
CREATE VIRTUAL TABLE memories_fts USING fts5(
    content,
    content='memories',
    content_rowid='rowid',
    tokenize='unicode61 remove_diacritics 2'
);

CREATE TRIGGER memories_ai AFTER INSERT ON memories BEGIN
    INSERT INTO memories_fts(rowid, content) VALUES (new.rowid, new.content);
END;

CREATE TRIGGER memories_ad AFTER DELETE ON memories BEGIN
    INSERT INTO memories_fts(memories_fts, rowid, content) VALUES ('delete', old.rowid, old.content);
END;

CREATE TRIGGER memories_au AFTER UPDATE OF content ON memories BEGIN
    INSERT INTO memories_fts(memories_fts, rowid, content) VALUES ('delete', old.rowid, old.content);
    INSERT INTO memories_fts(rowid, content) VALUES (new.rowid, new.content);
END;

-- Profil pengguna: satu dokumen markdown pendek + riwayat versi untuk rollback.
CREATE TABLE profile (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    body       TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE profile_versions (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    body       TEXT NOT NULL,
    reason     TEXT NOT NULL DEFAULT '',
    source     TEXT NOT NULL DEFAULT 'ai',
    created_at TEXT NOT NULL
);

-- Alasan umpan balik (opsional) pada pesan.
ALTER TABLE messages ADD COLUMN feedback_note TEXT;

INSERT INTO profile (id, body, updated_at) VALUES (1, '', '1970-01-01T00:00:00.000Z');
