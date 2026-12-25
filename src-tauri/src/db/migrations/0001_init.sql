-- 0001_init: provider, model, pengaturan

CREATE TABLE providers (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    protocol      TEXT NOT NULL CHECK (protocol IN ('openai', 'anthropic')),
    base_url      TEXT NOT NULL,
    api_key_enc   BLOB NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE models (
    id              TEXT PRIMARY KEY,
    provider_id     TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model_id        TEXT NOT NULL,
    display_name    TEXT NOT NULL,
    context_window  INTEGER NOT NULL CHECK (context_window > 0),
    max_output      INTEGER NOT NULL CHECK (max_output > 0),
    supports_vision INTEGER NOT NULL DEFAULT 0,
    is_default      INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL,
    UNIQUE (provider_id, model_id)
);

CREATE INDEX idx_models_provider ON models(provider_id);

CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
