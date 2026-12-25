-- 0004: kalibrasi token per model + metadata compact

-- Rasio actual/estimasi (EMA) per model provider. Dipakai untuk mengoreksi
-- perkiraan token lokal ketika tokenizer provider berbeda dari tiktoken.
CREATE TABLE model_token_calibration (
    model_id   TEXT PRIMARY KEY REFERENCES models(id) ON DELETE CASCADE,
    ratio      REAL NOT NULL DEFAULT 1.0,
    samples    INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

-- Ringkasan compact: pesan pertama sesi lanjutan menyimpan teks ringkasan di parts
-- dengan tool_name = '__compact_summary__'. Metadata berikut menandai sesi lama.
ALTER TABLE sessions ADD COLUMN compact_summary_tokens INTEGER;
