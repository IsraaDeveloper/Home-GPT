//! Tes backend untuk penyimpanan provider: enkripsi, validasi, default model, cascade.

use std::path::PathBuf;

use crate::db::Db;
use crate::providers::store::*;
use crate::providers::types::*;
use crate::vault;

fn temp_db() -> (Db, PathBuf) {
    let mut path = std::env::temp_dir();
    path.push(format!("homegpt-test-{}.db", uuid::Uuid::new_v4()));
    let db = Db::open(&path).expect("open db");
    db.with(|c| crate::db::migrate(c)).expect("migrate");
    (db, path)
}

fn model(model_id: &str) -> ModelInput {
    ModelInput {
        id: None,
        model_id: model_id.into(),
        display_name: None,
        context_window: 128_000,
        max_output: 8_192,
        supports_vision: None,
    }
}

fn input(protocol: &str, name: &str, models: Vec<ModelInput>) -> ProviderInput {
    ProviderInput {
        id: None,
        name: name.into(),
        protocol: protocol.into(),
        base_url: "https://api.example.com/v1/".into(),
        api_key: Some("sk-rahasia-123456".into()),
        models,
    }
}

#[test]
fn vault_roundtrip() {
    let enc = vault::encrypt("sk-rahasia-123456").expect("encrypt");
    assert_ne!(enc, b"sk-rahasia-123456");
    assert_eq!(vault::decrypt(&enc).expect("decrypt"), "sk-rahasia-123456");
}

#[test]
fn save_list_and_hide_key() {
    let (db, _) = temp_db();
    let saved = save_provider(&db, input("openai", "OpenAI", vec![model("gpt-4o-mini")])).expect("save");
    assert_eq!(saved.base_url, "https://api.example.com/v1");
    assert!(saved.has_api_key);
    assert_eq!(saved.api_key_hint.as_deref(), Some("••••3456"));
    assert!(saved.models[0].is_default);
    assert_eq!(saved.models[0].display_name, "gpt-4o-mini");
    assert_eq!(provider_api_key(&db, &saved.id).unwrap(), "sk-rahasia-123456");

    // API key tidak pernah muncul di DTO yang dikirim ke UI.
    let listed = list_providers(&db).unwrap();
    assert_eq!(listed.len(), 1);
    let json = serde_json::to_string(&listed).unwrap();
    assert!(!json.contains("sk-rahasia"));
}

#[test]
fn update_without_key_keeps_old_key() {
    let (db, _) = temp_db();
    let saved = save_provider(&db, input("openai", "OpenAI", vec![model("m1")])).unwrap();
    let mut upd = input("openai", "OpenAI Baru", vec![model("m2")]);
    upd.id = Some(saved.id.clone());
    upd.api_key = None;
    upd.base_url = "https://api.example.com/v1/chat/completions".into();
    let updated = save_provider(&db, upd).unwrap();
    assert_eq!(updated.name, "OpenAI Baru");
    assert_eq!(updated.base_url, "https://api.example.com/v1");
    assert_eq!(provider_api_key(&db, &saved.id).unwrap(), "sk-rahasia-123456");
    // model lama diganti, default dipindah ke model yang tersisa
    assert_eq!(updated.models.len(), 1);
    assert_eq!(updated.models[0].model_id, "m2");
    assert!(updated.models[0].is_default);
}

#[test]
fn anthropic_url_and_validation() {
    let (db, _) = temp_db();
    let mut p = input("anthropic", "Claude", vec![model("claude-sonnet-4-5")]);
    p.base_url = "https://api.anthropic.com/v1/messages".into();
    let saved = save_provider(&db, p).unwrap();
    assert_eq!(saved.base_url, "https://api.anthropic.com");

    // API key wajib untuk provider baru
    let mut no_key = input("openai", "NoKey", vec![model("x")]);
    no_key.api_key = None;
    let err = save_provider(&db, no_key).unwrap_err();
    assert_eq!(err.code, "validation");

    // Max output > context window ditolak
    let mut bad = model("x");
    bad.max_output = 200_000;
    let err = save_provider(&db, input("openai", "Bad", vec![bad])).unwrap_err();
    assert_eq!(err.code, "validation");

    // Duplikat model ditolak
    let err = save_provider(&db, input("openai", "Dup", vec![model("a"), model("a")])).unwrap_err();
    assert_eq!(err.code, "validation");
}

#[test]
fn default_model_and_cascade_delete() {
    let (db, _) = temp_db();
    let p1 = save_provider(&db, input("openai", "P1", vec![model("a"), model("b")])).unwrap();
    let p2 = save_provider(&db, input("openai", "P2", vec![model("c")])).unwrap();
    assert!(p1.models[0].is_default);
    assert!(!p1.models[1].is_default);
    assert!(p2.models[0].is_default);

    set_default_model(&db, &p1.models[1].id).unwrap();
    let p1b = get_provider(&db, &p1.id).unwrap();
    assert!(!p1b.models[0].is_default);
    assert!(p1b.models[1].is_default);

    delete_provider(&db, &p1.id).unwrap();
    let all = list_providers(&db).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, p2.id);
    // model provider yang dihapus ikut terhapus (foreign key cascade)
    let orphans: i64 = db
        .with(|c| Ok(c.query_row("SELECT COUNT(*) FROM models WHERE provider_id = ?1", [&p1.id], |r| r.get(0))?))
        .unwrap();
    assert_eq!(orphans, 0);

    assert_eq!(delete_provider(&db, "tidak-ada").unwrap_err().code, "not_found");
}
