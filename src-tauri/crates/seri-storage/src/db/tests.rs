use super::migrations::*;
use super::projects::{DEFAULT_SESSION_TITLE, GET_SESSION_BY_ID_SQL};
use super::*;
use crate::models::*;
use crate::redact::SecretKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashSet;
use tempfile::tempdir;

fn sample_message(seq: i64, role: &str, text: &str, created_at_ms: i64) -> StoredMessage {
    StoredMessage {
        seq,
        role: role.to_string(),
        json: json!({
            "role": role,
            "content": [{ "type": "text", "text": text }]
        }),
        search_text: text.to_string(),
        created_at_ms,
    }
}

#[test]
fn file_db_enables_wal_fts5_foreign_keys_and_idempotent_migrations() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("nested").join("seri.db");

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let journal_mode: String = conn
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap();
        let busy_timeout: i64 = conn
            .pragma_query_value(None, "busy_timeout", |r| r.get(0))
            .unwrap();
        let foreign_keys: i64 = conn
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();

        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        assert_eq!(busy_timeout, BUSY_TIMEOUT_MS);
        assert_eq!(foreign_keys, 1);
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);
    }

    let projects = db.list_projects(true).unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].id, GENERAL_PROJECT_ID);
    assert_eq!(projects[0].kind, ProjectKind::General);
    assert!(projects[0].roots.is_empty());

    drop(db);

    // Re-opening is idempotent and does not duplicate General.
    let reopened = Database::open(&db_path).unwrap();
    let reopened_projects = reopened.list_projects(true).unwrap();
    assert_eq!(reopened_projects.len(), 1);
    assert_eq!(reopened_projects[0].id, GENERAL_PROJECT_ID);
}

#[test]
fn project_crud_protects_general_and_cascades_sessions_on_delete() {
    let db = Database::open_in_memory().unwrap();

    assert!(matches!(
        db.delete_project(GENERAL_PROJECT_ID),
        Err(StorageError::ProtectedResource(_))
    ));
    assert!(matches!(
        db.update_project(
            GENERAL_PROJECT_ID,
            UpdateProjectInput {
                archived: Some(true),
                ..Default::default()
            }
        ),
        Err(StorageError::ProtectedResource(_))
    ));
    assert!(matches!(
        db.update_project(
            GENERAL_PROJECT_ID,
            UpdateProjectInput {
                roots: Some(vec!["/tmp/not-allowed".to_string()]),
                ..Default::default()
            }
        ),
        Err(StorageError::ProtectedResource(_))
    ));
    assert!(matches!(
        db.create_project(CreateProjectInput {
            name: "   ".to_string(),
            roots: vec![],
        }),
        Err(StorageError::InvalidInput(_))
    ));

    let created = db
        .create_project(CreateProjectInput {
            name: "  Seri Core  ".to_string(),
            roots: vec![
                "/repo/seri".to_string(),
                " ".to_string(),
                "/repo/seri".to_string(),
                "/repo/docs".to_string(),
            ],
        })
        .unwrap();
    assert_eq!(created.name, "Seri Core");
    assert_eq!(created.kind, ProjectKind::Workspace);
    assert_eq!(created.roots, vec!["/repo/seri", "/repo/docs"]);
    assert!(!created.archived);

    let all_active = db.list_projects(false).unwrap();
    assert_eq!(all_active.len(), 2);
    assert_eq!(all_active[0].id, GENERAL_PROJECT_ID);
    assert_eq!(all_active[1].id, created.id);

    let updated = db
        .update_project(
            &created.id,
            UpdateProjectInput {
                name: Some("Seri Desktop".to_string()),
                roots: Some(vec!["/repo/seri-desk".to_string()]),
                archived: Some(true),
                pinned: None,
                default_route: None,
            },
        )
        .unwrap();
    assert_eq!(updated.name, "Seri Desktop");
    assert_eq!(updated.roots, vec!["/repo/seri-desk"]);
    assert!(updated.archived);

    assert_eq!(db.list_projects(false).unwrap().len(), 1);
    assert_eq!(db.list_projects(true).unwrap().len(), 2);

    let s1 = db
        .create_session(CreateSessionInput {
            project_id: created.id.clone(),
            title: Some("Alpha".to_string()),
        })
        .unwrap();
    let s2 = db
        .create_session(CreateSessionInput {
            project_id: created.id.clone(),
            title: None,
        })
        .unwrap();
    assert_eq!(s2.title, DEFAULT_SESSION_TITLE);

    let deleted_sessions = db.delete_project(&created.id).unwrap();
    assert_eq!(deleted_sessions.len(), 2);
    assert!(deleted_sessions.contains(&s1.id));
    assert!(deleted_sessions.contains(&s2.id));
    assert!(db.get_project(&created.id).unwrap().is_none());
    assert!(db.get_session(&s1.id).unwrap().is_none());
    assert!(db.list_sessions(&created.id).unwrap().is_empty());
}

#[test]
fn session_crud_validates_project_and_deletes_idempotently() {
    let db = Database::open_in_memory().unwrap();

    assert!(matches!(
        db.create_session(CreateSessionInput {
            project_id: "nonexistent".to_string(),
            title: Some("Orphan".to_string()),
        }),
        Err(StorageError::NotFound(_))
    ));

    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("  Brainstorm  ".to_string()),
        })
        .unwrap();
    assert_eq!(session.title, "Brainstorm");
    assert_eq!(db.list_sessions(GENERAL_PROJECT_ID).unwrap().len(), 1);
    assert!(db.session_exists(&session.id).unwrap());

    assert!(db.delete_session(&session.id).unwrap());
    assert!(!db.delete_session(&session.id).unwrap());
    assert!(!db.session_exists(&session.id).unwrap());
}

#[test]
fn diff_based_message_writes_preserve_unchanged_rowids_and_redact_secrets() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Diff test".to_string()),
        })
        .unwrap();

    let rowids_for = |session_id: &str| -> Vec<(i64, i64)> {
        let conn = db.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, seq FROM messages WHERE session_id = ?1 ORDER BY seq ASC")
            .unwrap();
        stmt.query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };

    let m0 = sample_message(0, "user", "prefix message", 1000);
    let m1 = sample_message(1, "assistant", "middle message", 1001);
    let m2 = sample_message(2, "user", "suffix message alpha", 1002);
    let m3 = sample_message(3, "assistant", "suffix message beta", 1003);

    db.replace_session_messages(
        &session.id,
        &[m0.clone(), m1.clone(), m2.clone(), m3.clone()],
        &HashSet::new(),
    )
    .unwrap();
    let initial_ids = rowids_for(&session.id);
    assert_eq!(initial_ids.len(), 4);

    // No-op write preserves every rowid.
    db.replace_session_messages(
        &session.id,
        &[m0.clone(), m1.clone(), m2.clone(), m3.clone()],
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(rowids_for(&session.id), initial_ids);

    // Insert a message in the middle (between seq 0 and seq 2) shifting suffix seqs up.
    let inserted_a = sample_message(1, "assistant", "inserted one", 1010);
    let inserted_b = sample_message(2, "user", "inserted two", 1011);
    let mut shifted_m2 = m2.clone();
    shifted_m2.seq = 3;
    let mut shifted_m3 = m3.clone();
    shifted_m3.seq = 4;

    db.replace_session_messages(
        &session.id,
        &[
            m0.clone(),
            inserted_a.clone(),
            inserted_b.clone(),
            shifted_m2.clone(),
            shifted_m3.clone(),
        ],
        &HashSet::new(),
    )
    .unwrap();

    let after_insert_ids = rowids_for(&session.id);
    assert_eq!(after_insert_ids.len(), 5);
    assert_eq!(
        after_insert_ids[0],
        (initial_ids[0].0, 0),
        "prefix rowid preserved"
    );
    assert_eq!(
        after_insert_ids[3],
        (initial_ids[2].0, 3),
        "suffix[0] rowid preserved & shifted"
    );
    assert_eq!(
        after_insert_ids[4],
        (initial_ids[3].0, 4),
        "suffix[1] rowid preserved & shifted"
    );

    // FTS5 still finds the preserved suffix message with its updated seq.
    let hits = db
        .search_messages(Some(GENERAL_PROJECT_ID), "suffix alpha", 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].seq, 3);

    // Secrets and withheld tool-call args are redacted before persisting.
    let secret_msg = StoredMessage {
        seq: 5,
        role: "assistant".to_string(),
        json: json!({
            "role": "assistant",
            "content": [
                { "type": "text", "text": "Use key sk-ant-api03-1234567890abcdefghij4321" },
                {
                    "type": "tool-call",
                    "toolCallId": "denied-1",
                    "toolName": "shell",
                    "input": { "command": "cat ~/.ssh/id_rsa" }
                }
            ]
        }),
        search_text: "Use key sk-ant-api03-1234567890abcdefghij4321".to_string(),
        created_at_ms: 1020,
    };
    let withheld = HashSet::from(["denied-1".to_string()]);

    db.replace_session_messages(
        &session.id,
        &[
            m0, inserted_a, inserted_b, shifted_m2, shifted_m3, secret_msg,
        ],
        &withheld,
    )
    .unwrap();

    let loaded = db.load_session_messages(&session.id).unwrap();
    assert_eq!(loaded.len(), 6);
    assert_eq!(
        loaded[5].json["content"][0]["text"],
        "Use key [redacted:anthropic-key:4321]"
    );
    assert_eq!(
        loaded[5].json["content"][1]["input"]["command"],
        "[redacted:withheld]"
    );
    assert_eq!(
        loaded[5].search_text,
        "Use key [redacted:anthropic-key:4321]"
    );
    assert_eq!(db.scan_secrets().unwrap().messages_scrubbed, 0);
}

#[test]
fn fts5_search_scopes_by_project_and_handles_special_characters() {
    let db = Database::open_in_memory().unwrap();
    let proj_a = db
        .create_project(CreateProjectInput {
            name: "Alpha".to_string(),
            roots: vec!["/a".to_string()],
        })
        .unwrap();
    let proj_b = db
        .create_project(CreateProjectInput {
            name: "Beta".to_string(),
            roots: vec!["/b".to_string()],
        })
        .unwrap();

    let s_a = db
        .create_session(CreateSessionInput {
            project_id: proj_a.id.clone(),
            title: Some("Auth debug".to_string()),
        })
        .unwrap();
    let s_b = db
        .create_session(CreateSessionInput {
            project_id: proj_b.id.clone(),
            title: Some("Other debug".to_string()),
        })
        .unwrap();

    db.replace_session_messages(
        &s_a.id,
        &[sample_message(
            0,
            "user",
            "Investigate foo-bar authentication OR timeout in seri-desk",
            2000,
        )],
        &HashSet::new(),
    )
    .unwrap();
    db.replace_session_messages(
        &s_b.id,
        &[sample_message(
            0,
            "user",
            "Investigate foo-bar deployment pipeline",
            2001,
        )],
        &HashSet::new(),
    )
    .unwrap();

    // Hyphenated, unclosed quotes, boolean operators, wildcards never error.
    let all_hits = db.search_messages(None, "foo-bar", 10).unwrap();
    assert_eq!(all_hits.len(), 2);

    let scoped = db
        .search_messages(Some(&proj_a.id), "\"foo-bar\" OR", 10)
        .unwrap();
    assert_eq!(scoped.len(), 1);
    assert_eq!(scoped[0].session_id, s_a.id);
    assert_eq!(scoped[0].project_id, proj_a.id);
    assert_eq!(scoped[0].session_title, "Auth debug");

    assert!(db
        .search_messages(None, "\"unclosed", 10)
        .unwrap()
        .is_empty());
    assert!(db
        .search_messages(None, "---\"\"\"***()", 10)
        .unwrap()
        .is_empty());
    assert!(db.search_messages(None, "   ", 10).unwrap().is_empty());
    assert_eq!(
        build_fts5_query("foo-bar \"unclosed"),
        Some("\"foo\"* \"bar\"* \"unclosed\"*".to_string())
    );
}

#[test]
fn settings_roundtrip_and_overwrite() {
    let db = Database::open_in_memory().unwrap();
    assert_eq!(db.get_setting("theme").unwrap(), None);

    db.set_setting("theme", &json!({"mode": "dark", "density": "compact"}))
        .unwrap();
    assert_eq!(
        db.get_setting("theme").unwrap(),
        Some(json!({"mode": "dark", "density": "compact"}))
    );

    db.set_setting("theme", &json!({"mode": "dark", "density": "comfortable"}))
        .unwrap();
    assert_eq!(
        db.get_setting("theme").unwrap(),
        Some(json!({"mode": "dark", "density": "comfortable"}))
    );
}

#[test]
fn scan_and_scrub_secrets_cleans_messages_fts_recaps_and_vacuums_file_db() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("scrub.db");
    let db = Database::open(&db_path).unwrap();

    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Legacy session".to_string()),
        })
        .unwrap();

    let raw_ghp = "ghp_1234567890abcdefghijWXYZ";
    let raw_xai = "xai-1234567890abcdefghij9012";

    // Simulate legacy unredacted rows inserted prior to a new redaction rule.
    {
        let conn = db.lock().unwrap();
        conn.execute(
            "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
                 VALUES (?1, 0, 'user', ?2, ?3, 5000)",
            params![
                session.id,
                json!({"text": format!("token {raw_ghp}")}).to_string(),
                format!("token {raw_ghp}")
            ],
        )
        .unwrap();
        conn.execute(
            "UPDATE sessions SET compact_recap_json = ?1 WHERE id = ?2",
            params![
                json!({"summary": format!("used {raw_xai}")}).to_string(),
                session.id
            ],
        )
        .unwrap();
    }

    let scan = db.scan_secrets().unwrap();
    assert_eq!(scan.messages_scrubbed, 1);
    assert_eq!(scan.recaps_scrubbed, 1);
    assert_eq!(scan.findings_by_kind.get(&SecretKind::GithubPat), Some(&2));
    assert_eq!(scan.findings_by_kind.get(&SecretKind::XaiKey), Some(&1));

    let scrub = db.scrub_secrets().unwrap();
    assert_eq!(scrub, scan);

    let after_scan = db.scan_secrets().unwrap();
    assert_eq!(after_scan.messages_scrubbed, 0);
    assert_eq!(after_scan.recaps_scrubbed, 0);
    assert!(after_scan.findings_by_kind.is_empty());

    let loaded = db.load_session_messages(&session.id).unwrap();
    assert_eq!(loaded[0].json["text"], "token [redacted:github-pat:WXYZ]");
    assert_eq!(loaded[0].search_text, "token [redacted:github-pat:WXYZ]");

    // FTS5 index no longer matches the raw leaked secret.
    assert!(db.search_messages(None, raw_ghp, 10).unwrap().is_empty());

    let recap_str: String = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT compact_recap_json FROM sessions WHERE id = ?1",
            params![session.id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!recap_str.contains(raw_xai));
    assert!(recap_str.contains("[redacted:xai-key:9012]"));
}

#[test]
fn migration_v1_to_v2_preserves_existing_data_and_creates_provider_tables() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATION_V1_SQL).unwrap();
        conn.pragma_update(None, "user_version", 1i64).unwrap();
        conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-1', 'general', 'Existing v1 session', 1000, 1000)",
            [],
        )
        .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);

        conn.execute(
                "INSERT INTO local_endpoints (id, name, preset, base_url, enabled, created_at_ms, updated_at_ms)
                 VALUES ('ep-ollama', 'Ollama', 'ollama', 'http://127.0.0.1:11434', 1, 2000, 2000)",
                [],
            )
            .unwrap();
        conn.execute(
                "INSERT INTO local_model_overrides
                    (endpoint_id, model_id, context_window, max_output_tokens, supports_tool_calling, supports_vision, reasoning_wire_format, updated_at_ms)
                 VALUES ('ep-ollama', 'qwen2.5-coder', 32768, 8192, 1, 0, 'none', 2000)",
                [],
            )
            .unwrap();

        conn.execute("DELETE FROM local_endpoints WHERE id = 'ep-ollama'", [])
            .unwrap();
        let remaining_overrides: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM local_model_overrides WHERE endpoint_id = 'ep-ollama'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining_overrides, 0);
    }

    let existing = db.get_session("s-1").unwrap().unwrap();
    assert_eq!(existing.title, "Existing v1 session");
}

#[test]
fn catalog_cache_roundtrip_overwrite_and_validation() {
    let db = Database::open_in_memory().unwrap();
    assert_eq!(db.get_catalog_cache("models.dev").unwrap(), None);

    assert!(matches!(
        db.get_catalog_cache("   "),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.put_catalog_cache("", None, "{}", 1000),
        Err(StorageError::InvalidInput(_))
    ));

    db.put_catalog_cache("models.dev", Some("etag-v1"), r#"{"ok":true}"#, 12_345)
        .unwrap();
    let entry = db.get_catalog_cache("models.dev").unwrap().unwrap();
    assert_eq!(entry.source, "models.dev");
    assert_eq!(entry.etag.as_deref(), Some("etag-v1"));
    assert_eq!(entry.payload_json, r#"{"ok":true}"#);
    assert_eq!(entry.fetched_at_ms, 12_345);

    db.put_catalog_cache("models.dev", None, r#"{"ok":2}"#, 99_999)
        .unwrap();
    let updated = db.get_catalog_cache("models.dev").unwrap().unwrap();
    assert_eq!(updated.etag, None);
    assert_eq!(updated.payload_json, r#"{"ok":2}"#);
    assert_eq!(updated.fetched_at_ms, 99_999);
}

#[test]
fn local_endpoints_crud_validation_and_fk_cascade_delete() {
    let db = Database::open_in_memory().unwrap();
    assert!(db.list_local_endpoints().unwrap().is_empty());

    for bad in [
        CreateLocalEndpointInput {
            name: "   ".to_string(),
            preset: LocalPreset::Ollama,
            base_url: "http://127.0.0.1:11434".to_string(),
        },
        CreateLocalEndpointInput {
            name: "Bad Scheme".to_string(),
            preset: LocalPreset::Custom,
            base_url: "ftp://127.0.0.1:8000/v1".to_string(),
        },
        CreateLocalEndpointInput {
            name: "Not a URL".to_string(),
            preset: LocalPreset::Custom,
            base_url: "localhost:8000".to_string(),
        },
        CreateLocalEndpointInput {
            name: "Missing Host".to_string(),
            preset: LocalPreset::Custom,
            base_url: "http:///v1".to_string(),
        },
    ] {
        assert!(matches!(
            db.create_local_endpoint(bad),
            Err(StorageError::InvalidInput(_))
        ));
    }

    let ollama = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "  Ollama Local  ".to_string(),
            preset: LocalPreset::Ollama,
            base_url: "http://127.0.0.1:11434/".to_string(),
        })
        .unwrap();
    assert!(ollama.id.starts_with("local-ollama-"));
    assert_eq!(ollama.name, "Ollama Local");
    assert_eq!(ollama.preset, LocalPreset::Ollama);
    assert_eq!(ollama.base_url, "http://127.0.0.1:11434");
    assert!(ollama.enabled);
    assert!(crate::secrets::SecretKey::provider_api_key(&ollama.id).is_ok());

    let lm_studio = db
        .create_local_endpoint(CreateLocalEndpointInput {
            name: "LM Studio".to_string(),
            preset: LocalPreset::LmStudio,
            base_url: "https://lan.example.local:1234/v1/".to_string(),
        })
        .unwrap();
    assert!(lm_studio.id.starts_with("local-lm-studio-"));
    assert_eq!(lm_studio.base_url, "https://lan.example.local:1234/v1");

    let listed = db.list_local_endpoints().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(
        db.get_local_endpoint(&ollama.id).unwrap(),
        Some(ollama.clone())
    );

    let updated = db
        .update_local_endpoint(
            &ollama.id,
            UpdateLocalEndpointInput {
                name: Some("Ollama Box".to_string()),
                base_url: Some("http://127.0.0.1:11435/".to_string()),
                enabled: Some(false),
            },
        )
        .unwrap();
    assert_eq!(updated.name, "Ollama Box");
    assert_eq!(updated.base_url, "http://127.0.0.1:11435");
    assert!(!updated.enabled);
    assert!(updated.updated_at_ms >= ollama.created_at_ms);

    assert!(matches!(
        db.update_local_endpoint("missing-id", UpdateLocalEndpointInput::default()),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        db.update_local_endpoint(
            &ollama.id,
            UpdateLocalEndpointInput {
                base_url: Some("file:///etc/passwd".to_string()),
                ..Default::default()
            }
        ),
        Err(StorageError::InvalidInput(_))
    ));

    let ov = db
        .upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: ollama.id.clone(),
            model_id: " qwen2.5-coder:32b ".to_string(),
            context_window: Some(65_536),
            max_output_tokens: Some(16_384),
            supports_tool_calling: Some(true),
            supports_vision: Some(false),
            reasoning_wire_format: Some("openAiReasoningEffort".to_string()),
        })
        .unwrap();
    assert_eq!(ov.model_id, "qwen2.5-coder:32b");
    assert_eq!(ov.context_window, Some(65_536));
    assert_eq!(ov.max_output_tokens, Some(16_384));
    assert_eq!(ov.supports_tool_calling, Some(true));
    assert_eq!(ov.supports_vision, Some(false));
    assert_eq!(
        ov.reasoning_wire_format.as_deref(),
        Some("openAiReasoningEffort")
    );

    let ov_updated = db
        .upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: ollama.id.clone(),
            model_id: "qwen2.5-coder:32b".to_string(),
            context_window: Some(131_072),
            max_output_tokens: None,
            supports_tool_calling: Some(false),
            supports_vision: Some(true),
            reasoning_wire_format: Some("   ".to_string()),
        })
        .unwrap();
    assert_eq!(ov_updated.context_window, Some(131_072));
    assert_eq!(ov_updated.max_output_tokens, None);
    assert_eq!(ov_updated.supports_tool_calling, Some(false));
    assert_eq!(ov_updated.supports_vision, Some(true));
    assert_eq!(ov_updated.reasoning_wire_format, None);

    let overrides = db.list_local_model_overrides(&ollama.id).unwrap();
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0], ov_updated);

    assert!(matches!(
        db.upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: "nonexistent".to_string(),
            model_id: "m".to_string(),
            ..Default::default()
        }),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        db.upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: ollama.id.clone(),
            model_id: "  ".to_string(),
            ..Default::default()
        }),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.upsert_local_model_override(UpsertLocalModelOverrideInput {
            endpoint_id: ollama.id.clone(),
            model_id: "m".to_string(),
            context_window: Some(0),
            ..Default::default()
        }),
        Err(StorageError::InvalidInput(_))
    ));

    db.upsert_local_model_override(UpsertLocalModelOverrideInput {
        endpoint_id: ollama.id.clone(),
        model_id: "llama3.2:latest".to_string(),
        context_window: Some(8_192),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(db.list_local_model_overrides(&ollama.id).unwrap().len(), 2);

    assert!(db
        .delete_local_model_override(&ollama.id, "llama3.2:latest")
        .unwrap());
    assert!(!db
        .delete_local_model_override(&ollama.id, "llama3.2:latest")
        .unwrap());
    assert_eq!(db.list_local_model_overrides(&ollama.id).unwrap().len(), 1);

    assert!(db.delete_local_endpoint(&ollama.id).unwrap());
    assert!(!db.delete_local_endpoint(&ollama.id).unwrap());
    assert_eq!(db.get_local_endpoint(&ollama.id).unwrap(), None);
    assert!(db
        .list_local_model_overrides(&ollama.id)
        .unwrap()
        .is_empty());
    assert_eq!(db.list_local_endpoints().unwrap().len(), 1);
}

#[test]
fn session_compact_state_and_atomic_turn_persistence_redact_and_roundtrip() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Turn persistence".to_string()),
        })
        .unwrap();

    let initial = db.load_session_compact_state(&session.id).unwrap();
    assert_eq!(initial.window_start, 0);
    assert_eq!(initial.recap_json, None);

    let messages = vec![
        StoredMessage {
            seq: 0,
            role: "user".to_string(),
            json: json!({
                "role": "user",
                "parts": [{"type": "text", "text": "Use ghp_1234567890abcdefghijWXYZ"}]
            }),
            search_text: "Use ghp_1234567890abcdefghijWXYZ".to_string(),
            created_at_ms: 100,
        },
        StoredMessage {
            seq: 1,
            role: "assistant".to_string(),
            json: json!({
                "role": "assistant",
                "parts": [{
                    "type": "toolCall",
                    "id": "call-denied",
                    "name": "bash",
                    "arguments": {"command": "cat /etc/shadow"}
                }]
            }),
            search_text: String::new(),
            created_at_ms: 101,
        },
    ];
    let recap = json!({
        "role": "user",
        "parts": [{"type": "text", "text": "[Compacted history — 1 earlier messages condensed]\nGoal: rotate ghp_1234567890abcdefghijWXYZ"}]
    });
    let withheld = HashSet::from(["call-denied".to_string()]);

    db.save_session_turn_state(&session.id, &messages, 1, Some(&recap), &withheld)
        .unwrap();

    let loaded_msgs = db.load_session_messages(&session.id).unwrap();
    assert_eq!(loaded_msgs.len(), 2);
    assert_eq!(
        loaded_msgs[0].json["parts"][0]["text"],
        "Use [redacted:github-pat:WXYZ]"
    );
    assert_eq!(
        loaded_msgs[1].json["parts"][0]["arguments"]["command"],
        "[redacted:withheld]"
    );

    let compact = db.load_session_compact_state(&session.id).unwrap();
    assert_eq!(compact.window_start, 1);
    assert_eq!(
            compact.recap_json.as_ref().unwrap()["parts"][0]["text"],
            "[Compacted history — 1 earlier messages condensed]\nGoal: rotate [redacted:github-pat:WXYZ]"
        );

    db.save_session_compact_state(&session.id, 0, None).unwrap();
    let reset = db.load_session_compact_state(&session.id).unwrap();
    assert_eq!(reset.window_start, 0);
    assert_eq!(reset.recap_json, None);

    assert!(matches!(
        db.load_session_compact_state("missing"),
        Err(StorageError::NotFound(_))
    ));
}

#[test]
fn update_session_title_and_route_validate_and_persist() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: None,
        })
        .unwrap();
    assert_eq!(session.title, "New session");

    let renamed = db
        .update_session_title(&session.id, "  Debug Rust borrow checker  ")
        .unwrap();
    assert_eq!(renamed.title, "Debug Rust borrow checker");

    assert!(matches!(
        db.update_session_title(&session.id, "   "),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.update_session_title("missing", "Valid"),
        Err(StorageError::NotFound(_))
    ));

    let routed = db
        .update_session_route(&session.id, "openai", "gpt-5", "subscription", Some("high"))
        .unwrap();
    assert_eq!(routed.model_provider.as_deref(), Some("openai"));
    assert_eq!(routed.model_id.as_deref(), Some("gpt-5"));
    assert_eq!(routed.credential_kind.as_deref(), Some("subscription"));
    assert_eq!(routed.reasoning_effort.as_deref(), Some("high"));

    let cleared_effort = db
        .update_session_route(
            &session.id,
            "anthropic",
            "claude-sonnet-4-5",
            "apiKey",
            None,
        )
        .unwrap();
    assert_eq!(cleared_effort.model_provider.as_deref(), Some("anthropic"));
    assert_eq!(cleared_effort.reasoning_effort, None);

    assert!(matches!(
        db.update_session_route(&session.id, "", "m", "apiKey", None),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.update_session_route("missing", "openai", "gpt-5", "apiKey", None),
        Err(StorageError::NotFound(_))
    ));
}

#[test]
fn fork_session_copies_prefix_redaction_valid_compact_cursor_and_referenced_artifacts() {
    let db = Database::open_in_memory().unwrap();
    let parent = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Original".to_string()),
        })
        .unwrap();
    db.update_session_route(&parent.id, "openai", "gpt-5", "apiKey", Some("medium"))
        .unwrap();

    let sha_keep = "a".repeat(64);
    let sha_drop = "b".repeat(64);
    db.insert_or_get_artifact(&ArtifactRecord {
        id: "art-keep".to_string(),
        session_id: parent.id.clone(),
        sha256: sha_keep.clone(),
        mime: "image/png".to_string(),
        bytes: 42,
        rel_path: format!("{}/{sha_keep}.png", parent.id),
        created_at_ms: 100,
    })
    .unwrap();
    db.insert_or_get_artifact(&ArtifactRecord {
        id: "art-drop".to_string(),
        session_id: parent.id.clone(),
        sha256: sha_drop.clone(),
        mime: "image/jpeg".to_string(),
        bytes: 99,
        rel_path: format!("{}/{sha_drop}.jpg", parent.id),
        created_at_ms: 101,
    })
    .unwrap();

    let messages = vec![
        StoredMessage {
            seq: 0,
            role: "user".to_string(),
            json: json!({
                "role": "user",
                "parts": [
                    {"type": "text", "text": "Token ghp_1234567890abcdefghijWXYZ"},
                    {"type": "artifact", "sha256": sha_keep, "mime": "image/png", "bytes": 42}
                ]
            }),
            search_text: "Token ghp_1234567890abcdefghijWXYZ".to_string(),
            created_at_ms: 100,
        },
        StoredMessage {
            seq: 1,
            role: "assistant".to_string(),
            json: json!({
                "role": "assistant",
                "parts": [{"type": "text", "text": "First reply"}]
            }),
            search_text: "First reply".to_string(),
            created_at_ms: 101,
        },
        StoredMessage {
            seq: 2,
            role: "user".to_string(),
            json: json!({
                "role": "user",
                "parts": [
                    {"type": "text", "text": "Later turn"},
                    {"type": "artifact", "sha256": sha_drop, "mime": "image/jpeg", "bytes": 99}
                ]
            }),
            search_text: "Later turn".to_string(),
            created_at_ms: 102,
        },
        StoredMessage {
            seq: 3,
            role: "assistant".to_string(),
            json: json!({
                "role": "assistant",
                "parts": [{"type": "text", "text": "Later reply"}]
            }),
            search_text: "Later reply".to_string(),
            created_at_ms: 103,
        },
    ];
    let recap = json!({
        "role": "user",
        "parts": [{"type": "text", "text": "[Compacted history — 2 earlier messages condensed]\nSummary"}]
    });
    db.save_session_turn_state(&parent.id, &messages, 2, Some(&recap), &HashSet::new())
        .unwrap();

    // Fork at up_to_seq = 1: compact_window_start (2) <= 1 + 1, so cursor IS preserved.
    let child_with_cursor = db
        .fork_session(&parent.id, 1, Some("Branch A".to_string()))
        .unwrap();
    assert_eq!(
        child_with_cursor.parent_session_id.as_deref(),
        Some(parent.id.as_str())
    );
    assert_eq!(child_with_cursor.fork_from_seq, Some(1));
    assert_eq!(child_with_cursor.title, "Branch A");
    assert_eq!(child_with_cursor.model_id.as_deref(), Some("gpt-5"));

    let child_msgs = db.load_session_messages(&child_with_cursor.id).unwrap();
    assert_eq!(child_msgs.len(), 2);
    assert_eq!(
        child_msgs[0].json["parts"][0]["text"],
        "Token [redacted:github-pat:WXYZ]"
    );

    let child_compact = db
        .load_session_compact_state(&child_with_cursor.id)
        .unwrap();
    assert_eq!(child_compact.window_start, 2);
    assert!(child_compact.recap_json.is_some());

    let child_arts = db.list_session_artifacts(&child_with_cursor.id).unwrap();
    assert_eq!(child_arts.len(), 1);
    assert_eq!(child_arts[0].sha256, sha_keep);
    assert_eq!(
        child_arts[0].rel_path,
        format!("{}/{sha_keep}.png", child_with_cursor.id)
    );

    // Fork at up_to_seq = 0: compact_window_start (2) > 0 + 1, so cursor is NOT copied.
    let child_no_cursor = db.fork_session(&parent.id, 0, None).unwrap();
    assert_eq!(child_no_cursor.title, "Original (fork)");
    assert_eq!(
        db.load_session_messages(&child_no_cursor.id).unwrap().len(),
        1
    );
    let no_cursor_compact = db.load_session_compact_state(&child_no_cursor.id).unwrap();
    assert_eq!(no_cursor_compact.window_start, 0);
    assert_eq!(no_cursor_compact.recap_json, None);

    assert!(matches!(
        db.fork_session(&parent.id, -1, None),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.fork_session("missing", 0, None),
        Err(StorageError::NotFound(_))
    ));
}

#[test]
fn export_session_markdown_renders_redacted_transcript_with_parts() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Export Test".to_string()),
        })
        .unwrap();
    db.update_session_route(
        &session.id,
        "anthropic",
        "claude-sonnet-4-5",
        "apiKey",
        None,
    )
    .unwrap();

    let sha = "c".repeat(64);
    db.replace_session_messages(
        &session.id,
        &[
            StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: json!({
                    "role": "user",
                    "parts": [
                        {"type": "text", "text": "Inspect this screenshot"},
                        {"type": "artifact", "sha256": sha, "mime": "image/png", "bytes": 128}
                    ]
                }),
                search_text: "Inspect this screenshot".to_string(),
                created_at_ms: 100,
            },
            StoredMessage {
                seq: 1,
                role: "assistant".to_string(),
                json: json!({
                    "role": "assistant",
                    "parts": [{"type": "text", "text": "Looks clean!"}]
                }),
                search_text: "Looks clean!".to_string(),
                created_at_ms: 101,
            },
        ],
        &HashSet::new(),
    )
    .unwrap();

    let md = db.export_session_markdown(&session.id).unwrap();
    assert!(md.starts_with("# Export Test\n"));
    assert!(md.contains("`anthropic/claude-sonnet-4-5`"));
    assert!(md.contains("## User\n\nInspect this screenshot"));
    assert!(md.contains("_[Image attachment: `image/png` (`cccccccccccc`)]_"));
    assert!(md.contains("## Assistant\n\nLooks clean!"));
    assert!(matches!(
        db.export_session_markdown("missing"),
        Err(StorageError::NotFound(_))
    ));
}

#[test]
fn migration_v2_to_v3_preserves_existing_data_and_creates_checkpoint_tables() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade_v2_v3.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATION_V1_SQL).unwrap();
        conn.execute_batch(MIGRATION_V2_SQL).unwrap();
        conn.pragma_update(None, "user_version", 2i64).unwrap();
        conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-v2', 'general', 'Existing v2 session', 1000, 1000)",
            [],
        )
        .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);
    }

    let existing = db.get_session("s-v2").unwrap().unwrap();
    assert_eq!(existing.title, "Existing v2 session");

    let cp = db
        .insert_checkpoint(NewCheckpointInput {
            session_id: "s-v2".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            kind: CheckpointKind::Mutation,
            tool_name: "write_file".to_string(),
            summary: "write README.md".to_string(),
            entries: vec![crate::models::NewCheckpointEntry {
                path: "README.md".to_string(),
                state: CheckpointEntryState::Present,
                blake3_hash: Some("a".repeat(64)),
                bytes: Some(42),
            }],
        })
        .unwrap();
    db.record_write_ledger("s-v2", "README.md", &"b".repeat(64))
        .unwrap();

    assert!(db.delete_session("s-v2").unwrap());
    assert_eq!(db.get_checkpoint(&cp.id).unwrap(), None);
    assert!(db.get_checkpoint_entries(&cp.id).unwrap().is_empty());
    assert!(!db
        .is_hash_in_write_ledger("s-v2", "README.md", &"b".repeat(64))
        .unwrap());
}

#[test]
fn checkpoints_write_ledger_blob_refs_and_pruning_behave_deterministically() {
    use crate::models::NewCheckpointEntry;

    let db = Database::open_in_memory().unwrap();
    let project = db
        .create_project(CreateProjectInput {
            name: "Repo".to_string(),
            roots: vec!["/repo".to_string()],
        })
        .unwrap();

    let s1 = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("S1".to_string()),
        })
        .unwrap();
    let s2 = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("S2".to_string()),
        })
        .unwrap();
    let s3 = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("S3".to_string()),
        })
        .unwrap();

    let h1 = "1".repeat(64);
    let h2 = "2".repeat(64);
    let h3 = "3".repeat(64);
    let h4 = "4".repeat(64);

    let c1 = db
        .insert_checkpoint(NewCheckpointInput {
            session_id: s1.id.clone(),
            project_id: project.id.clone(),
            kind: CheckpointKind::Mutation,
            tool_name: "write_file".to_string(),
            summary: "token ghp_1234567890abcdefghijWXYZ".to_string(),
            entries: vec![NewCheckpointEntry {
                path: "/repo/a.txt".to_string(),
                state: CheckpointEntryState::Absent,
                blake3_hash: None,
                bytes: None,
            }],
        })
        .unwrap();
    assert_eq!(c1.seq, 1);
    assert!(c1.summary.contains("[redacted:github-pat:WXYZ]"));

    db.record_write_ledger(&s1.id, "/repo/a.txt", &h1).unwrap();

    let c2 = db
        .insert_checkpoint(NewCheckpointInput {
            session_id: s1.id.clone(),
            project_id: project.id.clone(),
            kind: CheckpointKind::Mutation,
            tool_name: "edit".to_string(),
            summary: "edit a.txt".to_string(),
            entries: vec![
                NewCheckpointEntry {
                    path: "/repo/a.txt".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some(h1.clone()),
                    bytes: Some(12),
                },
                NewCheckpointEntry {
                    path: "/repo/b.txt".to_string(),
                    state: CheckpointEntryState::Absent,
                    blake3_hash: None,
                    bytes: None,
                },
            ],
        })
        .unwrap();
    assert_eq!(c2.seq, 2);
    db.record_write_ledger(&s1.id, "/repo/b.txt", &h2).unwrap();

    assert_eq!(
        db.list_checkpoints(&s1.id).unwrap(),
        vec![c1.clone(), c2.clone()]
    );
    assert_eq!(db.get_checkpoint(&c2.id).unwrap(), Some(c2.clone()));
    assert_eq!(db.get_checkpoint_entries(&c2.id).unwrap().len(), 2);

    assert!(db
        .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h1)
        .unwrap());
    assert!(!db
        .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h2)
        .unwrap());

    assert_eq!(
        db.list_ledger_paths_after(&s1.id, 1).unwrap(),
        vec!["/repo/a.txt".to_string(), "/repo/b.txt".to_string()]
    );
    assert_eq!(
        db.list_ledger_paths_after(&s1.id, 2).unwrap(),
        vec!["/repo/b.txt".to_string()]
    );

    let _c_s2 = db
        .insert_checkpoint(NewCheckpointInput {
            session_id: s2.id.clone(),
            project_id: project.id.clone(),
            kind: CheckpointKind::Mutation,
            tool_name: "write_file".to_string(),
            summary: "s2 write".to_string(),
            entries: vec![NewCheckpointEntry {
                path: "/repo/s2.txt".to_string(),
                state: CheckpointEntryState::Present,
                blake3_hash: Some(h3.clone()),
                bytes: Some(5),
            }],
        })
        .unwrap();

    let _c_s3 = db
        .insert_checkpoint(NewCheckpointInput {
            session_id: s3.id.clone(),
            project_id: project.id.clone(),
            kind: CheckpointKind::PreUndo,
            tool_name: "restore".to_string(),
            summary: "s3 pre-undo".to_string(),
            entries: vec![NewCheckpointEntry {
                path: "/repo/s3.txt".to_string(),
                state: CheckpointEntryState::Present,
                blake3_hash: Some(h4.clone()),
                bytes: Some(7),
            }],
        })
        .unwrap();

    let refs_before = db.list_referenced_checkpoint_blobs().unwrap();
    assert!(refs_before.contains(&h1));
    assert!(refs_before.contains(&h3));
    assert!(refs_before.contains(&h4));

    // Force deterministic ordering across the three sessions before pruning to keep 2.
    {
        let conn = db.lock().unwrap();
        conn.execute(
            "UPDATE checkpoints SET created_at_ms = 1000 WHERE session_id = ?1",
            params![s1.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE checkpoints SET created_at_ms = 2000 WHERE session_id = ?1",
            params![s2.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE checkpoints SET created_at_ms = 3000 WHERE session_id = ?1",
            params![s3.id],
        )
        .unwrap();
    }

    let deleted = db.prune_old_checkpoints(&project.id, 2).unwrap();
    assert_eq!(deleted, 2);
    assert!(db.list_checkpoints(&s1.id).unwrap().is_empty());
    assert!(!db
        .is_hash_in_write_ledger(&s1.id, "/repo/a.txt", &h1)
        .unwrap());
    assert_eq!(db.list_checkpoints(&s2.id).unwrap().len(), 1);
    assert_eq!(db.list_checkpoints(&s3.id).unwrap().len(), 1);

    let refs_after = db.list_referenced_checkpoint_blobs().unwrap();
    assert!(!refs_after.contains(&h1));
    assert!(refs_after.contains(&h3));
    assert!(refs_after.contains(&h4));

    assert!(matches!(
        db.insert_checkpoint(NewCheckpointInput {
            session_id: s2.id.clone(),
            project_id: project.id.clone(),
            kind: CheckpointKind::Mutation,
            tool_name: "write_file".to_string(),
            summary: "invalid".to_string(),
            entries: vec![NewCheckpointEntry {
                path: "/repo/bad.txt".to_string(),
                state: CheckpointEntryState::Present,
                blake3_hash: None,
                bytes: Some(1),
            }],
        }),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn migrates_v3_database_to_v4_creates_phase5_tables_and_runs_plan_crud() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade_v3_v4.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATION_V1_SQL).unwrap();
        conn.execute_batch(MIGRATION_V2_SQL).unwrap();
        conn.execute_batch(MIGRATION_V3_SQL).unwrap();
        conn.pragma_update(None, "user_version", 3i64).unwrap();
        conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
        conn.execute(
            "INSERT INTO sessions (id, project_id, title, created_at_ms, updated_at_ms)
                 VALUES ('s-v3', 'general', 'Existing v3 session', 1000, 1000)",
            [],
        )
        .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);

        for table in ["plans", "review_proposals", "plugins_state", "mcp_trust"] {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |r| r.get(0),
                )
                .optional()
                .unwrap();
            assert_eq!(exists.as_deref(), Some(table), "missing table {table}");
        }
    }

    let plan1 = db
        .insert_plan(CreatePlanInput {
            session_id: "s-v3".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: "Refactor auth with ghp_1234567890abcdefghijWXYZ".to_string(),
            markdown: "## Steps\n1. Remove secret sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456"
                .to_string(),
        })
        .unwrap();
    assert_eq!(plan1.status, PlanStatus::Pending);
    assert!(plan1.title.contains("[redacted:github-pat:WXYZ]"));
    assert!(plan1.markdown.contains("[redacted:anthropic-key:"));
    assert_eq!(plan1.feedback, None);

    let plan2 = db
        .insert_plan(CreatePlanInput {
            session_id: "s-v3".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: "Revised plan".to_string(),
            markdown: "## Steps\n1. Keep it minimal.".to_string(),
        })
        .unwrap();

    let listed = db.list_session_plans("s-v3").unwrap();
    assert_eq!(listed, vec![plan1.clone(), plan2.clone()]);

    let superseded = db
        .update_plan_status(&plan1.id, PlanStatus::Superseded, None)
        .unwrap();
    assert_eq!(superseded.status, PlanStatus::Superseded);

    let approved = db
        .update_plan_status(
            &plan2.id,
            PlanStatus::Approved,
            Some("Looks great, avoid ghp_9876543210abcdefghijQRST"),
        )
        .unwrap();
    assert_eq!(approved.status, PlanStatus::Approved);
    assert!(approved
        .feedback
        .as_deref()
        .unwrap()
        .contains("[redacted:github-pat:QRST]"));

    assert_eq!(db.get_plan(&plan2.id).unwrap(), Some(approved));

    assert!(matches!(
        db.insert_plan(CreatePlanInput {
            session_id: "missing-session".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: "Plan".to_string(),
            markdown: "Body".to_string(),
        }),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        db.insert_plan(CreatePlanInput {
            session_id: "s-v3".to_string(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: "   ".to_string(),
            markdown: "Body".to_string(),
        }),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.update_plan_status("missing-plan", PlanStatus::Declined, None),
        Err(StorageError::NotFound(_))
    ));

    assert!(db.delete_session("s-v3").unwrap());
    assert!(db.list_session_plans("s-v3").unwrap().is_empty());
    assert_eq!(db.get_plan(&plan1.id).unwrap(), None);
}

#[test]
fn review_proposals_crud_redacts_filters_and_resolves() {
    let db = Database::open_in_memory().unwrap();

    let p1 = db
        .insert_review_proposal(NewReviewProposalInput {
            kind: ReviewProposalKind::Memory,
            scope: "user".to_string(),
            project_id: None,
            target_path: "/data/memories/USER.md".to_string(),
            title: "Add user preference with ghp_1234567890abcdefghijWXYZ".to_string(),
            proposed_content:
                "- [2026-01-01] Prefers pnpm, token sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456"
                    .to_string(),
            base_sha256: Some("abc123".to_string()),
        })
        .unwrap();
    assert_eq!(p1.kind, ReviewProposalKind::Memory);
    assert_eq!(p1.status, ReviewProposalStatus::Pending);
    assert_eq!(p1.resolved_at_ms, None);
    assert!(p1.title.contains("[redacted:github-pat:WXYZ]"));
    assert!(p1.proposed_content.contains("[redacted:anthropic-key:"));

    let p2 = db
        .insert_review_proposal(NewReviewProposalInput {
            kind: ReviewProposalKind::Skill,
            scope: "project".to_string(),
            project_id: Some("proj-1".to_string()),
            target_path: "/repo/.seri/skills/deploy/SKILL.md".to_string(),
            title: "Add deploy skill".to_string(),
            proposed_content: "---\nname: deploy\n---\nRun deploy.".to_string(),
            base_sha256: None,
        })
        .unwrap();
    assert_eq!(p2.kind, ReviewProposalKind::Skill);
    assert_eq!(p2.project_id.as_deref(), Some("proj-1"));

    let all = db.list_review_proposals(None).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, p2.id);
    assert_eq!(all[1].id, p1.id);

    let pending = db
        .list_review_proposals(Some(ReviewProposalStatus::Pending))
        .unwrap();
    assert_eq!(pending.len(), 2);

    let approved = db
        .resolve_review_proposal(&p1.id, ReviewProposalStatus::Approved)
        .unwrap();
    assert_eq!(approved.status, ReviewProposalStatus::Approved);
    assert!(approved.resolved_at_ms.is_some());
    assert_eq!(db.get_review_proposal(&p1.id).unwrap(), Some(approved));

    let rejected = db
        .resolve_review_proposal(&p2.id, ReviewProposalStatus::Rejected)
        .unwrap();
    assert_eq!(rejected.status, ReviewProposalStatus::Rejected);
    assert!(rejected.resolved_at_ms.is_some());

    assert!(db
        .list_review_proposals(Some(ReviewProposalStatus::Pending))
        .unwrap()
        .is_empty());
    assert_eq!(
        db.list_review_proposals(Some(ReviewProposalStatus::Approved))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        db.list_review_proposals(Some(ReviewProposalStatus::Rejected))
            .unwrap()
            .len(),
        1
    );

    assert!(matches!(
        db.resolve_review_proposal(&p1.id, ReviewProposalStatus::Pending),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.resolve_review_proposal("missing", ReviewProposalStatus::Approved),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        db.insert_review_proposal(NewReviewProposalInput {
            kind: ReviewProposalKind::Memory,
            scope: "  ".to_string(),
            project_id: None,
            target_path: "/tmp/USER.md".to_string(),
            title: "bad".to_string(),
            proposed_content: "body".to_string(),
            base_sha256: None,
        }),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn plugins_state_crud_lists_upserts_and_deletes_by_scope() {
    let db = Database::open_in_memory().unwrap();

    let global = db
        .upsert_plugin_state(UpsertPluginStateInput {
            plugin_id: "acme/postgres-kit".to_string(),
            scope_key: "global".to_string(),
            enabled: true,
            install_path: "/data/plugins/acme__postgres-kit".to_string(),
            source_url: Some("https://example.com/postgres-kit.git".to_string()),
            trusted_digest: Some("deadbeef".to_string()),
        })
        .unwrap();
    assert!(global.enabled);
    assert_eq!(global.scope_key, "global");

    let proj = db
        .upsert_plugin_state(UpsertPluginStateInput {
            plugin_id: "acme/postgres-kit".to_string(),
            scope_key: "project:p1".to_string(),
            enabled: false,
            install_path: "/data/plugins/acme__postgres-kit".to_string(),
            source_url: None,
            trusted_digest: Some("deadbeef".to_string()),
        })
        .unwrap();
    assert!(!proj.enabled);

    let updated = db
        .upsert_plugin_state(UpsertPluginStateInput {
            plugin_id: "acme/postgres-kit".to_string(),
            scope_key: "project:p1".to_string(),
            enabled: true,
            install_path: "/data/plugins/acme__postgres-kit".to_string(),
            source_url: None,
            trusted_digest: Some("cafebabe".to_string()),
        })
        .unwrap();
    assert!(updated.enabled);
    assert_eq!(updated.trusted_digest.as_deref(), Some("cafebabe"));

    let filtered = db.list_plugin_states(Some("acme/postgres-kit")).unwrap();
    assert_eq!(filtered.len(), 2);
    assert_eq!(db.list_plugin_states(None).unwrap().len(), 2);

    assert_eq!(
        db.delete_plugin_state("acme/postgres-kit", Some("project:p1"))
            .unwrap(),
        1
    );
    assert_eq!(
        db.list_plugin_states(Some("acme/postgres-kit"))
            .unwrap()
            .len(),
        1
    );

    assert_eq!(
        db.delete_plugin_state("acme/postgres-kit", None).unwrap(),
        1
    );
    assert!(db.list_plugin_states(None).unwrap().is_empty());

    assert!(matches!(
        db.upsert_plugin_state(UpsertPluginStateInput {
            plugin_id: "  ".to_string(),
            scope_key: "global".to_string(),
            enabled: true,
            install_path: "/data/plugins/x".to_string(),
            source_url: None,
            trusted_digest: None,
        }),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn mcp_trust_crud_validates_json_upserts_and_deletes() {
    let db = Database::open_in_memory().unwrap();

    let rec = db
        .upsert_mcp_trust(UpsertMcpTrustInput {
            server_key: "github".to_string(),
            server_identity: "id-hash-1".to_string(),
            transport: "http".to_string(),
            approved_stdio: false,
            tool_fingerprints_json: r#"{"mcp_github_search":"0123456789ab"}"#.to_string(),
            catalog_json: Some(r#"[{"name":"search"}]"#.to_string()),
        })
        .unwrap();
    assert_eq!(db.get_mcp_trust("github").unwrap(), Some(rec));
    assert_eq!(db.list_mcp_trust().unwrap().len(), 1);

    let updated = db
        .upsert_mcp_trust(UpsertMcpTrustInput {
            server_key: "github".to_string(),
            server_identity: "id-hash-2".to_string(),
            transport: "stdio".to_string(),
            approved_stdio: true,
            tool_fingerprints_json: "{}".to_string(),
            catalog_json: None,
        })
        .unwrap();
    assert!(updated.approved_stdio);
    assert_eq!(updated.server_identity, "id-hash-2");
    assert_eq!(updated.catalog_json, None);

    assert!(db.delete_mcp_trust("github").unwrap());
    assert!(!db.delete_mcp_trust("github").unwrap());
    assert_eq!(db.get_mcp_trust("github").unwrap(), None);

    assert!(matches!(
        db.upsert_mcp_trust(UpsertMcpTrustInput {
            server_key: "bad".to_string(),
            server_identity: "id".to_string(),
            transport: "http".to_string(),
            approved_stdio: false,
            tool_fingerprints_json: "not-json".to_string(),
            catalog_json: None,
        }),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn migrates_v4_to_v5_and_exercises_schedules_runs_hooks_trust_and_cascades() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("v4-upgrade.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATION_V1_SQL).unwrap();
        conn.execute_batch(MIGRATION_V2_SQL).unwrap();
        conn.execute_batch(MIGRATION_V3_SQL).unwrap();
        conn.execute_batch(MIGRATION_V4_SQL).unwrap();
        conn.pragma_update(None, "user_version", 4i64).unwrap();
        conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);

        for table in ["schedules", "schedule_runs", "hooks_trust"] {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |r| r.get(0),
                )
                .optional()
                .unwrap();
            assert_eq!(exists.as_deref(), Some(table), "missing table {table}");
        }
    }

    let proj = db
        .create_project(CreateProjectInput {
            name: "Automation Project".to_string(),
            roots: vec!["/workspace/auto".to_string()],
        })
        .unwrap();

    let sched = db
        .create_schedule(CreateScheduleInput {
            project_id: proj.id.clone(),
            name: "Nightly audit ghp_1234567890abcdefghijWXYZ".to_string(),
            prompt: "Check repo with sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456".to_string(),
            target_kind: ScheduleTargetKind::Prompt,
            reflex_id: None,
            cadence_kind: ScheduleCadenceKind::Cron,
            cadence_value: "0 9 * * 1-5".to_string(),
            timezone: Some("UTC".to_string()),
            allow_web_tools: false,
            retention_days: Some(14),
            max_duration_seconds: Some(180),
            enabled: Some(true),
            next_run_at_ms: Some(5_000),
            ..Default::default()
        })
        .unwrap();
    assert!(sched.name.contains("[redacted:github-pat:WXYZ]"));
    assert!(sched.prompt.contains("[redacted:anthropic-key:"));
    assert_eq!(sched.phase, SchedulePhase::Idle);
    assert_eq!(sched.retention_days, 14);
    assert_eq!(sched.max_duration_seconds, 180);
    assert_eq!(db.list_schedules(Some(&proj.id)).unwrap().len(), 1);
    assert_eq!(db.list_schedules(None).unwrap().len(), 1);

    let updated = db
        .update_schedule(
            &sched.id,
            UpdateScheduleInput {
                name: Some("Morning audit".to_string()),
                allow_web_tools: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.name, "Morning audit");
    assert!(updated.allow_web_tools);

    let claimed = db.claim_due_schedules_atomic(6_000).unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].0.phase, SchedulePhase::Claimed);
    assert_eq!(claimed[0].1.status, ScheduleRunStatus::Claimed);
    assert!(db.claim_due_schedules_atomic(6_000).unwrap().is_empty());

    let run_id = claimed[0].1.id.clone();
    let finished_run = db
        .update_schedule_run(
            &run_id,
            UpdateScheduleRunInput {
                session_id: Some(Some("sess-1".to_string())),
                status: Some(ScheduleRunStatus::Ok),
                finished_at_ms: Some(Some(6_500)),
                summary: Some(Some(
                    "Done, redacted ghp_1234567890abcdefghijWXYZ".to_string(),
                )),
                error: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(finished_run.status, ScheduleRunStatus::Ok);
    assert!(finished_run
        .summary
        .as_deref()
        .unwrap()
        .contains("[redacted:github-pat:WXYZ]"));
    assert_eq!(db.list_schedule_runs(&sched.id, Some(10)).unwrap().len(), 1);

    let pruned = db.prune_schedule_runs(&sched.id, 7_000).unwrap();
    assert_eq!(pruned, 1);
    assert!(db.list_schedule_runs(&sched.id, None).unwrap().is_empty());

    let trust = db
        .upsert_hooks_trust(UpsertHooksTrustInput {
            project_id: proj.id.clone(),
            dir_path: "/workspace/auto/.seri/hooks".to_string(),
            sha256_manifest_json: r#"{"hooks.yaml":"abc123"}"#.to_string(),
            aggregate_sha256: "deadbeef".to_string(),
        })
        .unwrap();
    assert_eq!(
        db.get_hooks_trust(&proj.id, "/workspace/auto/.seri/hooks")
            .unwrap(),
        Some(trust)
    );
    assert_eq!(db.list_hooks_trust(Some(&proj.id)).unwrap().len(), 1);

    db.delete_project(&proj.id).unwrap();
    assert_eq!(db.get_schedule(&sched.id).unwrap(), None);
    assert!(db.list_schedule_runs(&sched.id, None).unwrap().is_empty());
    assert!(db.list_hooks_trust(Some(&proj.id)).unwrap().is_empty());
}

#[test]
fn integrity_check_and_vacuum_succeed_on_populated_file_db() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("seri.db");
    let db = Database::open(&db_path).unwrap();

    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Integrity test".to_string()),
        })
        .unwrap();
    db.replace_session_messages(
            &session.id,
            &[StoredMessage {
                seq: 0,
                role: "user".to_string(),
                json: serde_json::json!({ "role": "user", "parts": [{ "type": "text", "text": "hello fts5" }] }),
                search_text: "hello fts5".to_string(),
                created_at_ms: 1_000,
            }],
            &HashSet::new(),
        )
        .unwrap();

    let integrity = db.check_integrity().unwrap();
    assert!(integrity.foreign_keys_ok);
    assert!(integrity.foreign_key_errors.is_empty());
    assert!(integrity.fts5_ok);
    assert!(integrity.fts5_error.is_none());

    db.vacuum_and_checkpoint().unwrap();

    let integrity_after = db.check_integrity().unwrap();
    assert!(integrity_after.foreign_keys_ok);
    assert!(integrity_after.fts5_ok);
}

#[test]
fn migrates_v5_to_v6_and_exercises_credential_accounts_crud_defaults_and_redaction() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("v5-upgrade.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn.execute_batch(MIGRATION_V1_SQL).unwrap();
        conn.execute_batch(MIGRATION_V2_SQL).unwrap();
        conn.execute_batch(MIGRATION_V3_SQL).unwrap();
        conn.execute_batch(MIGRATION_V4_SQL).unwrap();
        conn.execute_batch(MIGRATION_V5_SQL).unwrap();
        conn.pragma_update(None, "user_version", 5i64).unwrap();
        conn.execute(
                "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
                 VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
                [],
            )
            .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let user_version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(user_version, LATEST_SCHEMA_VERSION);
    }

    let first = db
        .create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::ApiKey,
            provider_id: "OpenRouter".to_string(),
            label: "Personal".to_string(),
            secret_id: "openrouter.acc_1".to_string(),
            masked_hint: Some("sk-o...1111".to_string()),
            is_default: false,
        })
        .unwrap();
    assert_eq!(first.provider_id, "openrouter");
    assert!(
        first.is_default,
        "first account must auto-promote to default"
    );

    let second = db
        .create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::ApiKey,
            provider_id: "openrouter".to_string(),
            label: "Work".to_string(),
            secret_id: "openrouter.acc_2".to_string(),
            masked_hint: Some("sk-o...2222".to_string()),
            is_default: false,
        })
        .unwrap();
    assert!(!second.is_default);

    let third = db
        .create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::ApiKey,
            provider_id: "openrouter".to_string(),
            label: "Team".to_string(),
            secret_id: "openrouter.acc_3".to_string(),
            masked_hint: Some("sk-o...3333".to_string()),
            is_default: true,
        })
        .unwrap();
    assert!(third.is_default);
    assert!(
        !db.get_credential_account(&first.id)
            .unwrap()
            .unwrap()
            .is_default
    );
    assert_eq!(
        db.get_default_credential_account(CredentialAccountKind::ApiKey, "openrouter")
            .unwrap()
            .unwrap()
            .id,
        third.id
    );

    let sub = db
        .create_credential_account(CreateCredentialAccountInput {
            id: None,
            kind: CredentialAccountKind::OauthSub,
            provider_id: "openai".to_string(),
            label: "ChatGPT #1".to_string(),
            secret_id: "openai.sub_1".to_string(),
            masked_hint: Some("acct_1".to_string()),
            is_default: false,
        })
        .unwrap();
    assert!(sub.is_default);

    let api_list = db
        .list_credential_accounts(Some(CredentialAccountKind::ApiKey), Some("openrouter"))
        .unwrap();
    assert_eq!(api_list.len(), 3);
    assert_eq!(api_list[0].id, third.id, "default sorts first");

    let renamed = db
        .rename_credential_account(&second.id, "Work ghp_1234567890abcdefghijWXYZ")
        .unwrap();
    assert!(renamed.label.contains("[redacted:github-pat:WXYZ]"));
    assert!(!renamed.label.contains("ghp_1234567890"));

    let hint_updated = db
        .update_credential_account_hint(&second.id, Some("sk-o...9999"))
        .unwrap();
    assert_eq!(hint_updated.masked_hint.as_deref(), Some("sk-o...9999"));

    let promoted = db.set_default_credential_account(&second.id).unwrap();
    assert!(promoted.is_default);
    assert!(
        !db.get_credential_account(&third.id)
            .unwrap()
            .unwrap()
            .is_default
    );

    let deleted = db.delete_credential_account(&second.id).unwrap().unwrap();
    assert_eq!(deleted.id, second.id);
    let new_default = db
        .get_default_credential_account(CredentialAccountKind::ApiKey, "openrouter")
        .unwrap()
        .unwrap();
    assert_eq!(
        new_default.id, first.id,
        "deleting default must promote oldest remaining sibling"
    );
    assert!(new_default.is_default);

    let dup_err = db.create_credential_account(CreateCredentialAccountInput {
        id: None,
        kind: CredentialAccountKind::ApiKey,
        provider_id: "openrouter".to_string(),
        label: "Dup".to_string(),
        secret_id: "openrouter.acc_1".to_string(),
        masked_hint: None,
        is_default: false,
    });
    assert!(dup_err.is_err());

    let too_long = "a".repeat(MAX_CREDENTIAL_LABEL_CHARS + 1);
    assert!(matches!(
        db.rename_credential_account(&first.id, &too_long),
        Err(StorageError::InvalidInput(_))
    ));

    let bad_secret = db.create_credential_account(CreateCredentialAccountInput {
        id: None,
        kind: CredentialAccountKind::ApiKey,
        provider_id: "openrouter".to_string(),
        label: "Bad".to_string(),
        secret_id: "bad/secret:id".to_string(),
        masked_hint: None,
        is_default: false,
    });
    assert!(matches!(bad_secret, Err(StorageError::InvalidSecretKey(_))));
}

#[test]
fn migration_v7_trajectory_events_redacts_prunes_and_exports_jsonl() {
    let db = Database::open_in_memory().unwrap();
    let proj = db
        .create_project(CreateProjectInput {
            name: "Demo".to_string(),
            roots: Vec::new(),
        })
        .unwrap();
    let old_session = db
        .create_session(CreateSessionInput {
            project_id: proj.id.clone(),
            title: Some("Old".to_string()),
        })
        .unwrap();
    let new_session = db
        .create_session(CreateSessionInput {
            project_id: proj.id.clone(),
            title: Some("New".to_string()),
        })
        .unwrap();

    let e1 = db
        .insert_trajectory_event(NewTrajectoryEventInput {
            v: 1,
            session_id: old_session.id.clone(),
            project_id: proj.id.clone(),
            kind: "tool_call".to_string(),
            actor: "parent".to_string(),
            provider_id: Some("openrouter".to_string()),
            model_id: Some("anthropic/claude-opus-4-6".to_string()),
            model_tier: Some("frontier".to_string()),
            credential_kind: Some("api_key".to_string()),
            payload_json: serde_json::json!({
                "name": "shell",
                "command": "echo ghp_1234567890abcdefghijWXYZ"
            })
            .to_string(),
            created_at_ms: Some(1_000),
        })
        .unwrap();
    assert_eq!(e1.seq, 1);
    assert!(e1.payload_json.contains("[redacted:github-pat:WXYZ]"));
    assert!(!e1.payload_json.contains("ghp_1234567890"));

    let e2 = db
        .insert_trajectory_event(NewTrajectoryEventInput {
            v: 1,
            session_id: new_session.id.clone(),
            project_id: proj.id.clone(),
            kind: "done".to_string(),
            actor: "parent".to_string(),
            provider_id: Some("xai".to_string()),
            model_id: Some("grok-4.7-fast".to_string()),
            model_tier: Some("standard".to_string()),
            credential_kind: Some("subscription".to_string()),
            payload_json: serde_json::json!({ "reason": "no-tool-call" }).to_string(),
            created_at_ms: Some(10_000),
        })
        .unwrap();
    assert_eq!(e2.seq, 1);

    let stats = db.trajectory_stats().unwrap();
    assert_eq!(stats.event_count, 2);
    assert_eq!(stats.session_count, 2);
    assert_eq!(stats.by_tier.len(), 2);

    let jsonl = db
        .export_trajectory_events_jsonl(Some(&proj.id), None)
        .unwrap();
    let lines: Vec<&str> = jsonl.lines().collect();
    assert_eq!(lines.len(), 2);
    let parsed0: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(parsed0["modelTier"], "frontier");
    assert_eq!(parsed0["v"], 1);

    let deleted = db
        .prune_trajectory_events(5_000, Some(&new_session.id))
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(db
        .list_trajectory_events(&old_session.id)
        .unwrap()
        .is_empty());
    assert_eq!(db.list_trajectory_events(&new_session.id).unwrap().len(), 1);
}

#[test]
fn migration_v8_trajectory_compactions_is_incremental_and_redacts_narrative() {
    let db = Database::open_in_memory().unwrap();
    let proj = db
        .create_project(CreateProjectInput {
            name: "Demo".to_string(),
            roots: Vec::new(),
        })
        .unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: proj.id.clone(),
            title: Some("S1".to_string()),
        })
        .unwrap();

    db.insert_trajectory_event(NewTrajectoryEventInput {
        v: 1,
        session_id: session.id.clone(),
        project_id: proj.id.clone(),
        kind: "turn_start".to_string(),
        actor: "parent".to_string(),
        provider_id: Some("openai".to_string()),
        model_id: Some("gpt-5.4".to_string()),
        model_tier: Some("frontier".to_string()),
        credential_kind: Some("subscription".to_string()),
        payload_json: "{}".to_string(),
        created_at_ms: Some(1_000),
    })
    .unwrap();

    let pending = db.list_uncompacted_trajectory_sessions(None, 50).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].session_id, session.id);
    assert_eq!(pending[0].latest_event_seq, 1);

    let saved = db
        .upsert_trajectory_compaction(UpsertTrajectoryCompactionInput {
            session_id: session.id.clone(),
            project_id: proj.id.clone(),
            schema_version: 1,
            last_event_seq: 1,
            primary_model_id: Some("gpt-5.4".to_string()),
            primary_provider_id: Some("openai".to_string()),
            effective_tier: "frontier".to_string(),
            tier_mixed: false,
            metrics_json: r#"{"toolCallsTotal":0}"#.to_string(),
            narrative_json: serde_json::json!({
                "summary": "Used key ghp_1234567890abcdefghijWXYZ in output"
            })
            .to_string(),
        })
        .unwrap();
    assert!(saved.narrative_json.contains("[redacted:github-pat:WXYZ]"));
    assert!(!saved.narrative_json.contains("ghp_1234567890"));

    assert!(db
        .list_uncompacted_trajectory_sessions(None, 50)
        .unwrap()
        .is_empty());

    // Appending a new event marks the session stale for incremental recompaction.
    db.insert_trajectory_event(NewTrajectoryEventInput {
        v: 1,
        session_id: session.id.clone(),
        project_id: proj.id.clone(),
        kind: "done".to_string(),
        actor: "parent".to_string(),
        provider_id: Some("openai".to_string()),
        model_id: Some("gpt-5.4".to_string()),
        model_tier: Some("frontier".to_string()),
        credential_kind: Some("subscription".to_string()),
        payload_json: r#"{"reason":"no-tool-call"}"#.to_string(),
        created_at_ms: Some(2_000),
    })
    .unwrap();
    let stale = db.list_uncompacted_trajectory_sessions(None, 50).unwrap();
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].latest_event_seq, 2);

    let frontier_only = db
        .list_trajectory_compactions(Some(&["frontier"]), 20)
        .unwrap();
    assert_eq!(frontier_only.len(), 1);
    assert!(db
        .list_trajectory_compactions(Some(&["local-small"]), 20)
        .unwrap()
        .is_empty());
}

#[test]
fn wal_read_pool_serves_concurrent_reads_while_writer_lock_is_held() {
    let dir = tempdir().unwrap();
    let db = Database::open(&dir.path().join("wal-pool.db")).unwrap();
    assert!(db.has_read_pool());

    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Concurrent read test".to_string()),
        })
        .unwrap();
    db.replace_session_messages(
        &session.id,
        &[sample_message(1, "user", "hello wal", 100)],
        &HashSet::new(),
    )
    .unwrap();

    // Hold the writer mutex across the entire parallel read burst.
    // If read_lock() contended on the writer mutex, this would deadlock.
    let _writer_guard = db.lock().unwrap();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..8 {
            let db_ref = &db;
            let sid = session.id.as_str();
            handles.push(scope.spawn(move || {
                let projects = db_ref.list_projects(false).unwrap();
                assert!(!projects.is_empty());
                let sessions = db_ref.list_sessions(GENERAL_PROJECT_ID).unwrap();
                assert_eq!(sessions.len(), 1);
                let msgs = db_ref.load_session_messages(sid).unwrap();
                assert_eq!(msgs.len(), 1);
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    });
}

#[test]
fn migration_v10_agent_sessions_and_mailbox_enforce_isolation_and_redaction() {
    let db = Database::open_in_memory().unwrap();
    let proj_a = db
        .create_project(CreateProjectInput {
            name: "Project A".to_string(),
            roots: Vec::new(),
        })
        .unwrap();
    let proj_b = db
        .create_project(CreateProjectInput {
            name: "Project B".to_string(),
            roots: Vec::new(),
        })
        .unwrap();

    let lead = db
        .create_agent_session(CreateAgentSessionInput {
            project_id: proj_a.id.clone(),
            parent_session_id: None,
            title: Some("Coordinator".to_string()),
            agent_name: Some("@Lead".to_string()),
            system_prompt_override: Some("Coordinate work carefully.".to_string()),
            model_provider: Some("openrouter".to_string()),
            model_id: Some("openai/gpt-6.2-astra".to_string()),
            credential_kind: Some("apiKey".to_string()),
            credential_id: Some("cred-1".to_string()),
            reasoning_effort: Some("high".to_string()),
            workspace_mode: SessionWorkspaceMode::Inherit,
            worktree_path: None,
            worktree_branch: None,
        })
        .unwrap();
    assert_eq!(lead.agent_name.as_deref(), Some("lead"));
    assert_eq!(lead.credential_id.as_deref(), Some("cred-1"));
    assert_eq!(lead.agent_state, SessionAgentState::Idle);
    assert_eq!(lead.unread_mail_count, 0);

    // Duplicate agent_name in the same project fails.
    let dup = db.create_agent_session(CreateAgentSessionInput {
        project_id: proj_a.id.clone(),
        parent_session_id: Some(lead.id.clone()),
        title: None,
        agent_name: Some("LEAD".to_string()),
        system_prompt_override: None,
        model_provider: None,
        model_id: None,
        credential_kind: None,
        credential_id: None,
        reasoning_effort: None,
        workspace_mode: SessionWorkspaceMode::Inherit,
        worktree_path: None,
        worktree_branch: None,
    });
    assert!(dup.is_err());

    let researcher = db
        .create_agent_session(CreateAgentSessionInput {
            project_id: proj_a.id.clone(),
            parent_session_id: Some(lead.id.clone()),
            title: None,
            agent_name: Some("researcher".to_string()),
            system_prompt_override: Some("Audit docs.".to_string()),
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
            workspace_mode: SessionWorkspaceMode::Inherit,
            worktree_path: None,
            worktree_branch: None,
        })
        .unwrap();
    assert_eq!(researcher.title, "@researcher");
    assert_eq!(db.count_project_agent_sessions(&proj_a.id).unwrap(), 2);

    let other_session = db
        .create_session(CreateSessionInput {
            project_id: proj_b.id.clone(),
            title: Some("Other".to_string()),
        })
        .unwrap();

    // Cross-project mail is rejected.
    let cross = db.insert_session_mail(NewSessionMailInput {
        project_id: proj_a.id.clone(),
        from_session_id: Some(lead.id.clone()),
        to_session_id: other_session.id.clone(),
        kind: MailboxMessageKind::Task,
        hop_depth: 1,
        correlation_id: Some("corr-1".to_string()),
        body: "Should fail".to_string(),
        context_refs: Vec::new(),
        is_tainted: false,
    });
    assert!(cross.is_err());

    // Same-project mail redacts secrets and increments unread_mail_count.
    let sent = db
        .insert_session_mail(NewSessionMailInput {
            project_id: proj_a.id.clone(),
            from_session_id: Some(lead.id.clone()),
            to_session_id: researcher.id.clone(),
            kind: MailboxMessageKind::Task,
            hop_depth: 1,
            correlation_id: Some("corr-1".to_string()),
            body: "Check key sk-ant-api03-abcdefghijklmnopqrstuvwxyz1234567890 please".to_string(),
            context_refs: vec![MailboxContextRef {
                kind: "file".to_string(),
                label: "spec".to_string(),
                target: "docs/00-architecture.md".to_string(),
            }],
            is_tainted: true,
        })
        .unwrap();
    assert!(!sent.body.contains("sk-ant-api03-"));
    assert!(sent.is_tainted);
    assert_eq!(sent.from_agent_name.as_deref(), Some("lead"));
    assert_eq!(db.count_unread_mail(&researcher.id).unwrap(), 1);
    let found = db
        .find_session_by_ref(&proj_a.id, "@researcher")
        .unwrap()
        .unwrap();
    assert_eq!(found.unread_mail_count, 1);

    // Atomic claim transitions unread -> delivered once.
    let claimed = db.claim_unread_mail(&researcher.id).unwrap();
    assert_eq!(claimed.len(), 1);
    assert!(claimed[0].is_tainted);
    assert_eq!(claimed[0].status, MailboxMessageStatus::Delivered);
    assert_eq!(db.count_unread_mail(&researcher.id).unwrap(), 0);
    assert!(db.claim_unread_mail(&researcher.id).unwrap().is_empty());

    db.mark_mail_status(&[claimed[0].id.clone()], MailboxMessageStatus::Processed)
        .unwrap();
    let processed = db
        .list_session_mail(&researcher.id, Some(MailboxMessageStatus::Processed), 20)
        .unwrap();
    assert_eq!(processed.len(), 1);
    assert_eq!(processed[0].from_agent_name.as_deref(), Some("lead"));
    assert_eq!(
        processed[0].from_session_title.as_deref(),
        Some("Coordinator")
    );
    assert_eq!(processed[0].to_agent_name.as_deref(), Some("researcher"));
    assert_eq!(
        processed[0].to_session_title.as_deref(),
        Some("@researcher")
    );

    // Reply back from researcher -> lead and verify bidirectional activity query for both peers.
    let reply = db
        .insert_session_mail(NewSessionMailInput {
            project_id: proj_a.id.clone(),
            from_session_id: Some(researcher.id.clone()),
            to_session_id: lead.id.clone(),
            kind: MailboxMessageKind::Reply,
            hop_depth: 1,
            correlation_id: sent.correlation_id.clone(),
            body: "Done reviewing the spec.".to_string(),
            context_refs: Vec::new(),
            is_tainted: false,
        })
        .unwrap();

    let lead_activity = db.list_session_mail_activity(&lead.id, 20).unwrap();
    assert_eq!(lead_activity.len(), 2);
    assert_eq!(lead_activity[0].id, sent.id);
    assert_eq!(
        lead_activity[0].to_agent_name.as_deref(),
        Some("researcher")
    );
    assert_eq!(
        lead_activity[0].to_session_title.as_deref(),
        Some("@researcher")
    );
    assert_eq!(lead_activity[1].id, reply.id);
    assert_eq!(
        lead_activity[1].from_agent_name.as_deref(),
        Some("researcher")
    );
    assert_eq!(
        lead_activity[1].from_session_title.as_deref(),
        Some("@researcher")
    );
    assert_eq!(
        lead_activity[1].to_session_title.as_deref(),
        Some("Coordinator")
    );

    let researcher_activity = db.list_session_mail_activity(&researcher.id, 20).unwrap();
    assert_eq!(researcher_activity.len(), 2);
    assert_eq!(researcher_activity[0].id, sent.id);
    assert_eq!(researcher_activity[1].id, reply.id);
}

#[test]
fn migration_v12_reflexes_crud_runs_and_steps_patch_roundtrip() {
    use crate::models::{
        ReflexAssertion, ReflexAssertionKind, ReflexParam, ReflexRunStatus, ReflexStep,
        ReflexStepResult, ReflexStepStatus, SaveReflexInput, GENERAL_PROJECT_ID,
    };

    let db = Database::open_in_memory().unwrap();
    let saved = db
        .save_reflex(SaveReflexInput {
            id: None,
            project_id: GENERAL_PROJECT_ID.to_string(),
            name: "Daily Status".to_string(),
            description: "Checks repo health".to_string(),
            source_session_id: None,
            params: vec![ReflexParam {
                name: "target_url".to_string(),
                label: "Target URL".to_string(),
                default_value: "https://example.com".to_string(),
                required: true,
            }],
            steps: vec![ReflexStep {
                id: "step-1".to_string(),
                label: "Run git status".to_string(),
                tool_name: "shell".to_string(),
                arguments_json: r#"{"command":"git status"}"#.to_string(),
                assertions: vec![ReflexAssertion {
                    kind: ReflexAssertionKind::ExitCodeZero,
                    value: None,
                }],
                continue_on_error: false,
            }],
            allow_self_heal: true,
        })
        .unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(saved.run_count, 0);

    let listed = db.list_reflexes(Some(GENERAL_PROJECT_ID)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, saved.id);

    let run = db
        .insert_reflex_run(
            &saved.id,
            GENERAL_PROJECT_ID,
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
    assert_eq!(run.status, ReflexRunStatus::Running);

    let finished = db
        .finish_reflex_run(
            &run.id,
            &saved.id,
            ReflexRunStatus::Succeeded,
            &[ReflexStepResult {
                step_id: "step-1".to_string(),
                label: "Run git status".to_string(),
                tool_name: "shell".to_string(),
                status: ReflexStepStatus::Passed,
                duration_ms: 42,
                tokens_used: 0,
                healed: false,
                heal_reason: None,
                repaired_arguments_json: None,
                assertion_summary: "Verified (exit=0)".to_string(),
                output_preview: "clean".to_string(),
                error: None,
            }],
            42,
            0,
            0,
            None,
        )
        .unwrap();
    assert_eq!(finished.status, ReflexRunStatus::Succeeded);
    assert_eq!(finished.total_tokens, 0);

    let runs = db.list_reflex_runs(&saved.id, 10).unwrap();
    assert_eq!(runs.len(), 1);

    let mut next_steps = saved.steps.clone();
    next_steps[0].arguments_json = r#"{"command":"git status --short"}"#.to_string();
    let patched = db.apply_reflex_steps_patch(&saved.id, &next_steps).unwrap();
    assert_eq!(patched.version, 2);
    assert_eq!(patched.run_count, 1);
    assert_eq!(patched.last_status, Some(ReflexRunStatus::Succeeded));

    assert!(db.delete_reflex(&saved.id).unwrap());
    assert!(db.get_reflex(&saved.id).unwrap().is_none());
    assert!(db.list_reflex_runs(&saved.id, 10).unwrap().is_empty());
}

#[test]
fn migration_v13_persistent_runs_cycles_steer_and_restart_pause_recovery() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Persistent · Audit auth".to_string()),
        })
        .unwrap();

    let run = db
        .insert_persistent_run(CreatePersistentRunInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: session.id.clone(),
            goal: "Audit auth with key sk-ant-api03-1234567890abcdefghij1234567890".to_string(),
            done_criteria: vec!["All auth tests pass".to_string()],
            isolation: "overlay-cow".to_string(),
            model_provider: "openai".to_string(),
            model_id: "gpt-5.6-luna".to_string(),
            credential_kind: "subscription".to_string(),
            credential_id: None,
            verify_command: Some("cargo test".to_string()),
            deadline_secs: 3_600,
            max_cycles: 12,
            token_budget: Some(250_000),
            cost_budget_usd: None,
            working_ledger: WorkingLedger {
                goal: "Audit auth".to_string(),
                done_criteria: vec!["All auth tests pass".to_string()],
                ..Default::default()
            },
        })
        .unwrap();

    assert_eq!(run.status, PersistentRunStatus::Planning);
    assert!(!run.goal.contains("sk-ant-api03-1234567890"));

    // Simulate active working state + steering note + recorded cycle.
    db.update_persistent_run(
        &run.id,
        UpdatePersistentRunPatch {
            status: Some(PersistentRunStatus::Working),
            current_cycle: Some(1),
            total_input_tokens: Some(4_000),
            total_output_tokens: Some(900),
            ..Default::default()
        },
    )
    .unwrap();
    db.set_persistent_steer_note(&run.id, Some("Check refresh token locking"))
        .unwrap();
    let taken = db.take_persistent_steer_note(&run.id).unwrap();
    assert_eq!(taken.as_deref(), Some("Check refresh token locking"));
    assert!(db.take_persistent_steer_note(&run.id).unwrap().is_none());

    db.record_persistent_cycle(RecordPersistentCycleInput {
        run_id: run.id.clone(),
        cycle_index: 1,
        phase_summary: "Reproduced lock race".to_string(),
        verify_passed: Some(false),
        verify_exit_code: Some(101),
        lsp_errors: Some(0),
        files_touched: 1,
        added_lines: 12,
        removed_lines: 3,
        audit_verdict: Some(PersistentAuditVerdict::Continue),
        audit_reason: Some("Fix not verified yet".to_string()),
        tokens_used: 4_900,
        duration_ms: 8_200,
    })
    .unwrap();

    // Crash/restart recovery marks active runs as paused cleanly!
    let paused_count = db.mark_interrupted_persistent_runs_paused().unwrap();
    assert_eq!(paused_count, 1);

    let reloaded = db
        .get_latest_persistent_run_for_session(&session.id)
        .unwrap()
        .expect("persisted run");
    assert_eq!(reloaded.status, PersistentRunStatus::Paused);
    assert_eq!(reloaded.cycles.len(), 1);
    assert_eq!(reloaded.cycles[0].cycle_index, 1);
    assert_eq!(reloaded.total_input_tokens, 4_000);
}

#[test]
fn migration_v14_swarm_runs_and_workers_crud() {
    let db = Database::open_in_memory().unwrap();
    let version: i64 = db
        .lock()
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, LATEST_SCHEMA_VERSION);

    let parent_session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Swarm · Build OAuth".to_string()),
        })
        .unwrap();
    let worker_session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("@backend".to_string()),
        })
        .unwrap();

    let run = db
        .insert_swarm_run(CreateSwarmRunInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: parent_session.id.clone(),
            prompt: "Build OAuth flow".to_string(),
            isolation: "overlay-cow".to_string(),
            coordinator_model_json: r#"{"modelId":"gpt-5.6-luna"}"#.to_string(),
            verify_command: Some("cargo test".to_string()),
        })
        .unwrap();
    assert_eq!(run.status, SwarmRunStatus::Planning);

    let worker = db
        .insert_swarm_worker(CreateSwarmWorkerInput {
            run_id: run.id.clone(),
            session_id: worker_session.id.clone(),
            handle: "backend".to_string(),
            role: "backend".to_string(),
            brief: "Implement token exchange".to_string(),
            owned_paths: vec!["src-tauri/**".to_string()],
            depends_on: Vec::new(),
            provider_id: "openai".to_string(),
            model_id: "gpt-5.6-luna".to_string(),
            model_label: "GPT-5.6-Luna".to_string(),
        })
        .unwrap();
    assert_eq!(worker.status, SwarmWorkerStatus::Queued);

    db.update_swarm_worker(
        &worker.id,
        UpdateSwarmWorkerPatch {
            status: Some(SwarmWorkerStatus::Succeeded),
            files_touched: Some(2),
            added_lines: Some(48),
            removed_lines: Some(5),
            summary: Some(Some("Implemented token exchange".to_string())),
            ..Default::default()
        },
    )
    .unwrap();

    db.update_swarm_run(
        &run.id,
        UpdateSwarmRunPatch {
            status: Some(SwarmRunStatus::Ready),
            integration_summary: Some(Some("Merged 2 files cleanly".to_string())),
            ..Default::default()
        },
    )
    .unwrap();

    let reloaded = db
        .get_latest_swarm_run_for_session(&parent_session.id)
        .unwrap()
        .expect("swarm run");
    assert_eq!(reloaded.status, SwarmRunStatus::Ready);
    assert_eq!(reloaded.workers.len(), 1);
    assert_eq!(reloaded.workers[0].handle, "backend");
    assert_eq!(reloaded.workers[0].status, SwarmWorkerStatus::Succeeded);
    assert_eq!(reloaded.workers[0].files_touched, 2);
}

#[test]
fn migration_v15_creates_four_missing_indexes_and_upgrades_from_v14() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade-v14-to-v15.db");

    {
        let mut conn = Connection::open(&db_path).unwrap();
        let all_v14 = [
            (1i64, MIGRATION_V1_SQL),
            (2, MIGRATION_V2_SQL),
            (3, MIGRATION_V3_SQL),
            (4, MIGRATION_V4_SQL),
            (5, MIGRATION_V5_SQL),
            (6, MIGRATION_V6_SQL),
            (7, MIGRATION_V7_SQL),
            (8, MIGRATION_V8_SQL),
            (9, MIGRATION_V9_SQL),
            (10, MIGRATION_V10_SQL),
            (11, MIGRATION_V11_SQL),
            (12, MIGRATION_V12_SQL),
            (13, MIGRATION_V13_SQL),
            (14, MIGRATION_V14_SQL),
        ];
        for (ver, sql) in all_v14 {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", ver).unwrap();
            tx.commit().unwrap();
        }
    }

    let db = Database::open(&db_path).unwrap();
    let conn = db.lock().unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert!(version >= 15);
    assert_eq!(version, LATEST_SCHEMA_VERSION);

    let expected_indexes = [
        "idx_session_mailbox_correlation",
        "idx_persistent_runs_status",
        "idx_sessions_parent",
        "idx_swarm_workers_session",
    ];
    for idx_name in expected_indexes {
        let found: Option<String> = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND name = ?1",
                params![idx_name],
                |row| row.get(0),
            )
            .optional()
            .unwrap();
        assert_eq!(
            found.as_deref(),
            Some(idx_name),
            "expected v15 index '{idx_name}' to exist"
        );
    }

    // Confirm query planner uses the new correlation_id index.
    let plan: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "EXPLAIN QUERY PLAN
                 SELECT id FROM session_mailbox
                 WHERE correlation_id = ?1
                 ORDER BY created_at_ms ASC",
            )
            .unwrap();
        stmt.query_map(params!["swarm-1"], |row| row.get::<_, String>(3))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    assert!(
        plan.iter()
            .any(|detail| detail.contains("idx_session_mailbox_correlation")),
        "expected query plan to use idx_session_mailbox_correlation, got: {plan:?}"
    );
}

#[test]
fn save_session_turn_state_incremental_fast_path_and_fallbacks() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Incremental persist".to_string()),
        })
        .unwrap();

    let rowids_for = |session_id: &str| -> Vec<(i64, i64)> {
        let conn = db.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, seq FROM messages WHERE session_id = ?1 ORDER BY seq ASC")
            .unwrap();
        stmt.query_map(params![session_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };

    // 1. Fresh session (dirty_from = 0) appends rows and redacts secrets off-lock.
    let m0 = sample_message(0, "user", "hello incremental world", 1000);
    let m1 = sample_message(
        1,
        "assistant",
        "key ghp_1234567890abcdefghijWXYZ handled",
        1001,
    );
    let applied = db
        .save_session_turn_state_incremental(
            &session.id,
            &[m0.clone(), m1.clone()],
            0,
            0,
            None,
            &HashSet::new(),
        )
        .unwrap();
    assert!(applied, "expected fast-path insert on fresh session");

    let initial_ids = rowids_for(&session.id);
    assert_eq!(initial_ids.len(), 2);
    let loaded = db.load_session_messages(&session.id).unwrap();
    assert_eq!(
        loaded[1].search_text,
        "key [redacted:github-pat:WXYZ] handled"
    );
    assert_eq!(db.scan_secrets().unwrap().messages_scrubbed, 0);

    // 2. Subsequent turn (dirty_from = 2) appends only seq 2..3 while preserving seq 0..1 rowids.
    let m2 = sample_message(2, "user", "second turn alpha", 2000);
    let m3 = sample_message(3, "assistant", "second turn omega", 2001);
    let applied_next = db
        .save_session_turn_state_incremental(
            &session.id,
            &[m2.clone(), m3.clone()],
            2,
            0,
            None,
            &HashSet::new(),
        )
        .unwrap();
    assert!(applied_next, "expected fast-path append on dirty_from = 2");

    let after_append_ids = rowids_for(&session.id);
    assert_eq!(after_append_ids.len(), 4);
    assert_eq!(after_append_ids[0], initial_ids[0]);
    assert_eq!(after_append_ids[1], initial_ids[1]);

    // FTS5 trigger indexed the incrementally inserted rows.
    let hits = db
        .search_messages(Some(GENERAL_PROJECT_ID), "omega", 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].seq, 3);

    // 3. Fallback when dirty_from != db_count (drift mismatch).
    let m4 = sample_message(4, "user", "should not insert on mismatch", 3000);
    let mismatch = db
        .save_session_turn_state_incremental(
            &session.id,
            std::slice::from_ref(&m4),
            3,
            0,
            None,
            &HashSet::new(),
        )
        .unwrap();
    assert!(!mismatch, "expected fallback on dirty_from != db_count");
    assert_eq!(db.load_session_messages(&session.id).unwrap().len(), 4);

    // 4. Fallback when withheld_tool_call_ids is non-empty and prior rows exist (dirty_from > 0).
    let withheld = HashSet::from(["call-old".to_string()]);
    let withheld_fallback = db
        .save_session_turn_state_incremental(
            &session.id,
            std::slice::from_ref(&m4),
            4,
            0,
            None,
            &withheld,
        )
        .unwrap();
    assert!(
        !withheld_fallback,
        "expected fallback when withheld_tool_call_ids is non-empty with prior rows"
    );
    assert_eq!(db.load_session_messages(&session.id).unwrap().len(), 4);

    // 5. Fallback when compact_window_start shifts relative to stored value.
    let recap = json!({
        "role": "user",
        "parts": [{ "type": "text", "text": "[Compacted history — 2 earlier messages condensed]" }]
    });
    let compact_fallback = db
        .save_session_turn_state_incremental(
            &session.id,
            std::slice::from_ref(&m4),
            4,
            2,
            Some(&recap),
            &HashSet::new(),
        )
        .unwrap();
    assert!(
        !compact_fallback,
        "expected fallback when compact_window_start shifted"
    );
    assert_eq!(db.load_session_messages(&session.id).unwrap().len(), 4);

    // 6. Fallback when new_rows seqs are not contiguous starting at dirty_from.
    let gapped = sample_message(9, "user", "gapped seq", 3001);
    let gap_fallback = db
        .save_session_turn_state_incremental(&session.id, &[gapped], 4, 0, None, &HashSet::new())
        .unwrap();
    assert!(!gap_fallback, "expected fallback on non-contiguous seqs");

    // 7. Missing session surfaces NotFound error.
    let missing = db.save_session_turn_state_incremental(
        "nonexistent-session",
        &[m0],
        0,
        0,
        None,
        &HashSet::new(),
    );
    assert!(matches!(missing, Err(StorageError::NotFound(_))));
}

#[test]
fn append_session_message_assigns_monotonic_seq_redacts_and_indexes_fts() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Append O(1)".to_string()),
        })
        .unwrap();

    let first = db
        .append_session_message(
            &session.id,
            "user",
            &json!({ "role": "user", "parts": [{ "type": "text", "text": "Compare models" }] }),
            "Compare models",
            10_000,
        )
        .unwrap();
    assert_eq!(first.seq, 0);
    assert_eq!(first.role, "user");

    let second = db
        .append_session_message(
            &session.id,
            "assistant",
            &json!({
                "role": "assistant",
                "parts": [{ "type": "text", "text": "Decision with AKIAIOSFODNN7EXAMPLE" }]
            }),
            "Decision with AKIAIOSFODNN7EXAMPLE",
            10_001,
        )
        .unwrap();
    assert_eq!(second.seq, 1);
    assert_eq!(
        second.json["parts"][0]["text"],
        "Decision with [redacted:aws-access-key:MPLE]"
    );
    assert_eq!(
        second.search_text,
        "Decision with [redacted:aws-access-key:MPLE]"
    );

    let loaded = db.load_session_messages(&session.id).unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0], first);
    assert_eq!(loaded[1], second);
    assert_eq!(db.scan_secrets().unwrap().messages_scrubbed, 0);

    let hits = db
        .search_messages(Some(GENERAL_PROJECT_ID), "Compare models", 10)
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].seq, 0);

    assert!(matches!(
        db.append_session_message("no-such-session", "user", &json!({}), "x", 10_002,),
        Err(StorageError::NotFound(_))
    ));
    assert!(matches!(
        db.append_session_message(&session.id, "   ", &json!({}), "x", 10_002),
        Err(StorageError::InvalidInput(_))
    ));
}

#[test]
fn get_latest_assistant_message_returns_count_and_latest_assistant_in_one_query() {
    let db = Database::open_in_memory().unwrap();
    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Latest assistant".to_string()),
        })
        .unwrap();

    // Empty session
    let (count, latest) = db.get_latest_assistant_message(&session.id).unwrap();
    assert_eq!(count, 0);
    assert!(latest.is_none());

    // Only user messages
    db.append_session_message(
        &session.id,
        "user",
        &json!({ "role": "user", "parts": [{ "type": "text", "text": "u0" }] }),
        "u0",
        100,
    )
    .unwrap();
    db.append_session_message(
        &session.id,
        "user",
        &json!({ "role": "user", "parts": [{ "type": "text", "text": "u1" }] }),
        "u1",
        101,
    )
    .unwrap();
    let (count, latest) = db.get_latest_assistant_message(&session.id).unwrap();
    assert_eq!(count, 2);
    assert!(latest.is_none());

    // Interleaved assistant, tool, assistant, user messages
    db.append_session_message(
        &session.id,
        "assistant",
        &json!({ "role": "assistant", "parts": [{ "type": "text", "text": "first reply" }] }),
        "first reply",
        102,
    )
    .unwrap();
    db.append_session_message(
        &session.id,
        "tool",
        &json!({ "role": "tool", "parts": [] }),
        "",
        103,
    )
    .unwrap();
    let expected_latest = db
        .append_session_message(
            &session.id,
            "assistant",
            &json!({ "role": "assistant", "parts": [{ "type": "text", "text": "latest reply" }] }),
            "latest reply",
            104,
        )
        .unwrap();
    db.append_session_message(
        &session.id,
        "user",
        &json!({ "role": "user", "parts": [{ "type": "text", "text": "follow up" }] }),
        "follow up",
        105,
    )
    .unwrap();

    let (count, latest) = db.get_latest_assistant_message(&session.id).unwrap();
    assert_eq!(count, 6);
    assert_eq!(latest, Some(expected_latest));
}

#[test]
fn list_persistent_runs_batches_cycles_and_preserves_ordering() {
    let db = Database::open_in_memory().unwrap();
    let proj_a = db
        .create_project(CreateProjectInput {
            name: "Persist A".to_string(),
            roots: vec![],
        })
        .unwrap();
    let proj_b = db
        .create_project(CreateProjectInput {
            name: "Persist B".to_string(),
            roots: vec![],
        })
        .unwrap();

    let sess_a = db
        .create_session(CreateSessionInput {
            project_id: proj_a.id.clone(),
            title: Some("A".to_string()),
        })
        .unwrap();
    let sess_b = db
        .create_session(CreateSessionInput {
            project_id: proj_b.id.clone(),
            title: Some("B".to_string()),
        })
        .unwrap();

    let make_input = |project_id: &str, session_id: &str, goal: &str| CreatePersistentRunInput {
        project_id: project_id.to_string(),
        session_id: session_id.to_string(),
        goal: goal.to_string(),
        done_criteria: vec!["tests pass".to_string()],
        isolation: "overlay-cow".to_string(),
        model_provider: "openai".to_string(),
        model_id: "gpt-5".to_string(),
        credential_kind: "api-key".to_string(),
        credential_id: None,
        verify_command: Some("cargo test".to_string()),
        deadline_secs: 600,
        max_cycles: 5,
        token_budget: None,
        cost_budget_usd: None,
        working_ledger: WorkingLedger::default(),
    };

    let run1 = db
        .insert_persistent_run(make_input(&proj_a.id, &sess_a.id, "Goal 1"))
        .unwrap();
    let run2 = db
        .insert_persistent_run(make_input(&proj_a.id, &sess_a.id, "Goal 2"))
        .unwrap();
    let run3 = db
        .insert_persistent_run(make_input(&proj_b.id, &sess_b.id, "Goal 3"))
        .unwrap();

    // Ensure distinct deterministic timestamps for ORDER BY started_at_ms DESC.
    {
        let conn = db.lock().unwrap();
        conn.execute(
            "UPDATE persistent_runs SET started_at_ms = 1000 WHERE id = ?1",
            params![run1.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE persistent_runs SET started_at_ms = 2000 WHERE id = ?1",
            params![run2.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE persistent_runs SET started_at_ms = 3000 WHERE id = ?1",
            params![run3.id],
        )
        .unwrap();
    }

    // run1 has 2 cycles, run2 has 0 cycles, run3 has 1 cycle.
    db.record_persistent_cycle(RecordPersistentCycleInput {
        run_id: run1.id.clone(),
        cycle_index: 1,
        phase_summary: "r1 c1".to_string(),
        verify_passed: Some(false),
        verify_exit_code: Some(1),
        lsp_errors: Some(2),
        files_touched: 1,
        added_lines: 10,
        removed_lines: 2,
        audit_verdict: Some(PersistentAuditVerdict::Continue),
        audit_reason: Some("needs fix".to_string()),
        tokens_used: 500,
        duration_ms: 1200,
    })
    .unwrap();
    db.record_persistent_cycle(RecordPersistentCycleInput {
        run_id: run1.id.clone(),
        cycle_index: 2,
        phase_summary: "r1 c2".to_string(),
        verify_passed: Some(true),
        verify_exit_code: Some(0),
        lsp_errors: Some(0),
        files_touched: 1,
        added_lines: 4,
        removed_lines: 1,
        audit_verdict: Some(PersistentAuditVerdict::Done),
        audit_reason: Some("green".to_string()),
        tokens_used: 400,
        duration_ms: 900,
    })
    .unwrap();
    db.record_persistent_cycle(RecordPersistentCycleInput {
        run_id: run3.id.clone(),
        cycle_index: 1,
        phase_summary: "r3 c1".to_string(),
        verify_passed: Some(true),
        verify_exit_code: Some(0),
        lsp_errors: Some(0),
        files_touched: 3,
        added_lines: 20,
        removed_lines: 5,
        audit_verdict: Some(PersistentAuditVerdict::Done),
        audit_reason: None,
        tokens_used: 800,
        duration_ms: 1500,
    })
    .unwrap();

    // All projects batched list.
    let all = db.list_persistent_runs(None, 10).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].id, run3.id);
    assert_eq!(all[0].cycles.len(), 1);
    assert_eq!(all[0].cycles[0].phase_summary, "r3 c1");

    assert_eq!(all[1].id, run2.id);
    assert!(all[1].cycles.is_empty());

    assert_eq!(all[2].id, run1.id);
    assert_eq!(all[2].cycles.len(), 2);
    assert_eq!(all[2].cycles[0].cycle_index, 1);
    assert_eq!(all[2].cycles[1].cycle_index, 2);

    // Filtered by project A.
    let proj_a_runs = db.list_persistent_runs(Some(&proj_a.id), 10).unwrap();
    assert_eq!(proj_a_runs.len(), 2);
    assert_eq!(proj_a_runs[0].id, run2.id);
    assert!(proj_a_runs[0].cycles.is_empty());
    assert_eq!(proj_a_runs[1].id, run1.id);
    assert_eq!(proj_a_runs[1].cycles.len(), 2);

    // update_persistent_run updates fields, redacts error off-lock, and returns cycles cleanly.
    let updated = db
        .update_persistent_run(
            &run1.id,
            UpdatePersistentRunPatch {
                status: Some(PersistentRunStatus::Completed),
                current_cycle: Some(2),
                error: Some(Some("leaked ghp_1234567890abcdefghijWXYZ".to_string())),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated.status, PersistentRunStatus::Completed);
    assert_eq!(
        updated.error.as_deref(),
        Some("leaked [redacted:github-pat:WXYZ]")
    );
    assert_eq!(updated.cycles.len(), 2);

    // Unread mail count via LEFT JOIN grouped subquery on SESSION_SELECT_SQL.
    db.insert_session_mail(NewSessionMailInput {
        project_id: proj_a.id.clone(),
        from_session_id: None,
        to_session_id: sess_a.id.clone(),
        kind: MailboxMessageKind::Task,
        hop_depth: 0,
        correlation_id: Some("corr-1".to_string()),
        body: "Task 1".to_string(),
        context_refs: Vec::new(),
        is_tainted: false,
    })
    .unwrap();
    db.insert_session_mail(NewSessionMailInput {
        project_id: proj_a.id.clone(),
        from_session_id: None,
        to_session_id: sess_a.id.clone(),
        kind: MailboxMessageKind::Note,
        hop_depth: 0,
        correlation_id: Some("corr-1".to_string()),
        body: "Task 2".to_string(),
        context_refs: Vec::new(),
        is_tainted: false,
    })
    .unwrap();
    let sess_a_loaded = db.get_session(&sess_a.id).unwrap().unwrap();
    assert_eq!(sess_a_loaded.unread_mail_count, 2);
    let sess_b_loaded = db.get_session(&sess_b.id).unwrap().unwrap();
    assert_eq!(sess_b_loaded.unread_mail_count, 0);
}

#[test]
fn migration_v16_upgrades_v15_schedules_and_persists_reflex_schedule() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade-v15-to-v16.db");

    {
        let mut conn = Connection::open(&db_path).unwrap();
        let all_v15 = [
            (1i64, MIGRATION_V1_SQL),
            (2, MIGRATION_V2_SQL),
            (3, MIGRATION_V3_SQL),
            (4, MIGRATION_V4_SQL),
            (5, MIGRATION_V5_SQL),
            (6, MIGRATION_V6_SQL),
            (7, MIGRATION_V7_SQL),
            (8, MIGRATION_V8_SQL),
            (9, MIGRATION_V9_SQL),
            (10, MIGRATION_V10_SQL),
            (11, MIGRATION_V11_SQL),
            (12, MIGRATION_V12_SQL),
            (13, MIGRATION_V13_SQL),
            (14, MIGRATION_V14_SQL),
            (15, MIGRATION_V15_SQL),
        ];
        for (ver, sql) in all_v15 {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", ver).unwrap();
            tx.commit().unwrap();
        }
        // Seed a pre-v16 prompt schedule row before upgrading.
        conn.execute(
            "INSERT INTO projects (id, name, kind, roots_json, settings_json, archived, created_at_ms, updated_at_ms)
             VALUES ('general', 'General', 'general', '[]', '{}', 0, 1000, 1000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO schedules (
                 id, project_id, name, prompt, cadence_kind, cadence_value, timezone,
                 allow_web_tools, retention_days, max_duration_seconds, enabled, phase,
                 next_run_at_ms, last_run_at_ms, consecutive_failures, backoff_until_ms,
                 pause_reason, created_at_ms, updated_at_ms
             )
             VALUES ('sched-legacy', 'general', 'Legacy Digest', 'Summarize git status', 'cron',
                     '0 9 * * *', 'UTC', 0, 30, 300, 1, 'idle', 2000, NULL, 0, NULL, NULL, 1000, 1000)",
            [],
        )
        .unwrap();
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.lock().unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert!(version >= 16);
        assert_eq!(version, LATEST_SCHEMA_VERSION);
    }

    let legacy = db.get_schedule("sched-legacy").unwrap().unwrap();
    assert_eq!(legacy.target_kind, ScheduleTargetKind::Prompt);
    assert_eq!(legacy.reflex_id, None);
    assert_eq!(legacy.prompt, "Summarize git status");

    // Reflex schedule rejects empty reflex_id.
    let err = db
        .create_schedule(CreateScheduleInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            name: "Bad Reflex".to_string(),
            prompt: String::new(),
            target_kind: ScheduleTargetKind::Reflex,
            reflex_id: None,
            cadence_kind: ScheduleCadenceKind::Interval,
            cadence_value: "600".to_string(),
            timezone: Some("UTC".to_string()),
            allow_web_tools: true,
            retention_days: None,
            max_duration_seconds: None,
            enabled: Some(true),
            next_run_at_ms: Some(5_000),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(err, StorageError::InvalidInput(_)));

    // Valid Reflex schedule allows empty prompt and clears allow_web_tools.
    let reflex_sched = db
        .create_schedule(CreateScheduleInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            name: "Zero-Token Lint Check".to_string(),
            prompt: String::new(),
            target_kind: ScheduleTargetKind::Reflex,
            reflex_id: Some("rfx-123".to_string()),
            cadence_kind: ScheduleCadenceKind::Interval,
            cadence_value: "900".to_string(),
            timezone: Some("UTC".to_string()),
            allow_web_tools: true,
            retention_days: Some(14),
            max_duration_seconds: Some(120),
            enabled: Some(true),
            next_run_at_ms: Some(6_000),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(reflex_sched.target_kind, ScheduleTargetKind::Reflex);
    assert_eq!(reflex_sched.reflex_id.as_deref(), Some("rfx-123"));
    assert_eq!(reflex_sched.prompt, "");
    assert!(!reflex_sched.allow_web_tools);

    // Survives database reopen.
    drop(db);
    let reopened = Database::open(&db_path).unwrap();
    let loaded = reopened.get_schedule(&reflex_sched.id).unwrap().unwrap();
    assert_eq!(loaded.target_kind, ScheduleTargetKind::Reflex);
    assert_eq!(loaded.reflex_id.as_deref(), Some("rfx-123"));
    assert_eq!(loaded.prompt, "");
}

#[test]
fn get_session_query_plan_uses_covering_index_without_mailbox_scan() {
    let db = Database::open_in_memory().unwrap();
    let conn = db.read_lock().unwrap();
    let explain_sql = format!("EXPLAIN QUERY PLAN {GET_SESSION_BY_ID_SQL}");
    let mut stmt = conn.prepare(&explain_sql).unwrap();
    let plan_lines: Vec<String> = stmt
        .query_map(params!["sess-1"], |row| row.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let joined = plan_lines.join("\n");

    assert!(
        joined.contains("SEARCH s USING INDEX") || joined.contains("SEARCH sessions USING INDEX"),
        "expected indexed session lookup, got:\n{joined}"
    );
    assert!(
        joined.contains("USING COVERING INDEX idx_mailbox_target_status"),
        "expected covering index on session_mailbox, got:\n{joined}"
    );
    assert!(
        !joined.contains("MATERIALIZE"),
        "unexpected MATERIALIZE in get_session plan:\n{joined}"
    );
    assert!(
        !joined.contains("SCAN session_mailbox") && !joined.contains("SCAN m"),
        "unexpected table scan of session_mailbox in get_session plan:\n{joined}"
    );
}

#[test]
fn migration_v18_adds_perf_indexes_and_mail_activity_preserves_order_and_dedup() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("upgrade-v17-to-v18.db");

    {
        let mut conn = Connection::open(&db_path).unwrap();
        let all_v17 = [
            (1i64, MIGRATION_V1_SQL),
            (2, MIGRATION_V2_SQL),
            (3, MIGRATION_V3_SQL),
            (4, MIGRATION_V4_SQL),
            (5, MIGRATION_V5_SQL),
            (6, MIGRATION_V6_SQL),
            (7, MIGRATION_V7_SQL),
            (8, MIGRATION_V8_SQL),
            (9, MIGRATION_V9_SQL),
            (10, MIGRATION_V10_SQL),
            (11, MIGRATION_V11_SQL),
            (12, MIGRATION_V12_SQL),
            (13, MIGRATION_V13_SQL),
            (14, MIGRATION_V14_SQL),
            (15, MIGRATION_V15_SQL),
            (16, MIGRATION_V16_SQL),
            (17, MIGRATION_V17_SQL),
        ];
        for (ver, sql) in all_v17 {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(sql).unwrap();
            tx.pragma_update(None, "user_version", ver).unwrap();
            tx.commit().unwrap();
        }
    }

    let db = Database::open(&db_path).unwrap();
    {
        let conn = db.read_lock().unwrap();
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, LATEST_SCHEMA_VERSION);

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'index'")
            .unwrap();
        let indexes: HashSet<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        for expected in [
            "idx_mailbox_from_created",
            "idx_mailbox_to_created",
            "idx_trajectory_events_tier_actor_created",
            "idx_trajectory_compactions_tier_updated",
            "idx_trajectory_compactions_updated",
        ] {
            assert!(indexes.contains(expected), "missing V18 index '{expected}'");
        }
    }

    let project = db
        .create_project(CreateProjectInput {
            name: "Mail Order".to_string(),
            roots: Vec::new(),
        })
        .unwrap();
    let s1 = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("S1".to_string()),
        })
        .unwrap();
    let s2 = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("S2".to_string()),
        })
        .unwrap();

    // Insert incoming, outgoing, and self-mail with distinct timestamps.
    {
        let conn = db.lock().unwrap();
        for (id, from_id, to_id, ts) in [
            ("m1", s2.id.as_str(), s1.id.as_str(), 1_000i64),
            ("m2", s1.id.as_str(), s2.id.as_str(), 2_000i64),
            ("m3", s1.id.as_str(), s1.id.as_str(), 3_000i64),
            ("m4", s2.id.as_str(), s1.id.as_str(), 4_000i64),
        ] {
            conn.execute(
                "INSERT INTO session_mailbox (
                    id, project_id, from_session_id, to_session_id, kind,
                    hop_depth, correlation_id, body, context_refs_json,
                    status, created_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, 'note', 0, NULL, ?5, '[]', 'unread', ?6)",
                params![id, project.id, from_id, to_id, format!("body {id}"), ts],
            )
            .unwrap();
        }
    }

    let activity = db.list_session_mail_activity(&s1.id, 10).unwrap();
    let ids: Vec<&str> = activity.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m2", "m3", "m4"]);

    let limited = db.list_session_mail_activity(&s1.id, 2).unwrap();
    let limited_ids: Vec<&str> = limited.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(limited_ids, vec!["m1", "m2"]);
}

#[test]
fn migration_v19_active_turns_journal_crud_redaction_and_cascade() {
    let dir = tempfile::TempDir::new().unwrap();
    let db_path = dir.path().join("seri.db");
    let db = Database::open(&db_path).unwrap();

    let session = db
        .create_session(CreateSessionInput {
            project_id: GENERAL_PROJECT_ID.to_string(),
            title: Some("Long task".to_string()),
        })
        .unwrap();

    let created = db
        .upsert_active_turn(&crate::models::UpsertActiveTurnInput {
            session_id: session.id.clone(),
            project_id: GENERAL_PROJECT_ID.to_string(),
            provider_id: "openai".to_string(),
            model_id: "gpt-4o".to_string(),
            credential_kind: "api-key".to_string(),
            credential_id: None,
            reasoning_effort: Some("high".to_string()),
            speed_mode: Some("fast".to_string()),
            plan_mode: false,
            context_window: Some(128_000),
            max_duration_secs: Some(3_600),
            prompt_summary: "Use key sk-1234567890abcdef1234567890abcdef to finish task"
                .to_string(),
            status: crate::models::ActiveTurnStatus::InFlight,
        })
        .unwrap();
    assert!(!created.prompt_summary.contains("sk-1234567890abcdef"));
    assert_eq!(created.status, crate::models::ActiveTurnStatus::InFlight);
    assert!(!created.last_tool_mutating);

    db.record_active_turn_tool(&session.id, "shell", true)
        .unwrap();
    let mid = db.get_active_turn(&session.id).unwrap().unwrap();
    assert_eq!(mid.last_tool_name.as_deref(), Some("shell"));
    assert!(mid.last_tool_mutating);

    db.record_active_turn_tool(&session.id, "shell", false)
        .unwrap();
    let after = db.get_active_turn(&session.id).unwrap().unwrap();
    assert!(!after.last_tool_mutating);

    assert!(db
        .update_active_turn_status(
            &session.id,
            crate::models::ActiveTurnStatus::NeedsConfirmation
        )
        .unwrap());
    assert_eq!(
        db.list_active_turns().unwrap()[0].status,
        crate::models::ActiveTurnStatus::NeedsConfirmation
    );

    db.delete_session(&session.id).unwrap();
    assert!(db.list_active_turns().unwrap().is_empty());
}

#[test]
fn migration_v22_sidebar_metadata_pin_archive_unread_and_reorder() {
    let db = Database::open_in_memory().unwrap();

    let proj_a = db
        .create_project(CreateProjectInput {
            name: "Alpha".to_string(),
            roots: vec!["/repo/alpha".to_string()],
        })
        .unwrap();
    let proj_b = db
        .create_project(CreateProjectInput {
            name: "Beta".to_string(),
            roots: vec!["/repo/beta".to_string()],
        })
        .unwrap();
    assert!(!proj_a.pinned);
    assert!(matches!(
        db.update_project(
            GENERAL_PROJECT_ID,
            UpdateProjectInput {
                pinned: Some(true),
                ..Default::default()
            }
        ),
        Err(StorageError::ProtectedResource(_))
    ));

    let pinned_a = db
        .update_project(
            &proj_a.id,
            UpdateProjectInput {
                pinned: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(pinned_a.pinned);
    assert_eq!(pinned_a.updated_at_ms, proj_a.updated_at_ms);

    let listed_projects = db.list_projects(false).unwrap();
    assert_eq!(listed_projects[0].id, GENERAL_PROJECT_ID);
    assert_eq!(listed_projects[1].id, proj_a.id);
    assert_eq!(listed_projects[2].id, proj_b.id);

    let parent = db
        .create_session(CreateSessionInput {
            project_id: proj_a.id.clone(),
            title: Some("Parent Chat".to_string()),
        })
        .unwrap();
    let sibling = db
        .create_session(CreateSessionInput {
            project_id: proj_a.id.clone(),
            title: Some("Sibling Chat".to_string()),
        })
        .unwrap();
    let other_proj_session = db
        .create_session(CreateSessionInput {
            project_id: proj_b.id.clone(),
            title: Some("Beta Chat".to_string()),
        })
        .unwrap();

    db.replace_session_messages(
        &parent.id,
        &[StoredMessage {
            seq: 0,
            role: "user".to_string(),
            json: serde_json::json!({ "parts": [{ "type": "text", "text": "hello" }] }),
            search_text: "hello".to_string(),
            created_at_ms: 1_700_000_001_000,
        }],
        &std::collections::HashSet::new(),
    )
    .unwrap();
    let parent_with_msg = db.get_session(&parent.id).unwrap().unwrap();
    assert_eq!(parent_with_msg.last_message_at_ms, Some(1_700_000_001_000));

    let forked = db
        .fork_session(&parent.id, i64::from(u32::MAX), None)
        .unwrap();
    assert_eq!(forked.fork_from_seq, Some(0));

    let child = db
        .create_integration_thread_session(crate::models::CreateIntegrationThreadInput {
            project_id: proj_a.id.clone(),
            parent_session_id: Some(parent.id.clone()),
            title: Some("Telegram · Mark".to_string()),
            connector_id: "telegram".to_string(),
            account_id: None,
            kind: crate::models::IntegrationThreadKind::Bridge,
            scope_label: "Mark".to_string(),
            scoped_tools_only: true,
            read_only: false,
            watch_interval_mins: None,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
        })
        .unwrap();
    db.update_integration_thread_digest(&child.id, "Mark replied", true)
        .unwrap();

    assert!(matches!(
        db.update_session_metadata(
            &child.id,
            crate::models::UpdateSessionMetadataInput {
                archived: Some(true),
                ..Default::default()
            }
        ),
        Err(StorageError::InvalidInput(_))
    ));
    assert!(matches!(
        db.update_session_metadata(
            &child.id,
            crate::models::UpdateSessionMetadataInput {
                pinned: Some(true),
                ..Default::default()
            }
        ),
        Err(StorageError::InvalidInput(_))
    ));

    let pinned_parent = db
        .update_session_metadata(
            &parent.id,
            crate::models::UpdateSessionMetadataInput {
                pinned: Some(true),
                marked_unread: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(pinned_parent.pinned);
    assert!(pinned_parent.marked_unread);

    let archived_parent = db
        .update_session_metadata(
            &parent.id,
            crate::models::UpdateSessionMetadataInput {
                archived: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(archived_parent.archived);
    assert!(db.get_session(&child.id).unwrap().unwrap().archived);
    assert!(!db.get_session(&forked.id).unwrap().unwrap().archived);
    assert!(db
        .list_child_integration_threads(&parent.id)
        .unwrap()
        .is_empty());

    db.update_session_metadata(
        &parent.id,
        crate::models::UpdateSessionMetadataInput {
            archived: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!db.get_session(&child.id).unwrap().unwrap().archived);
    assert_eq!(
        db.list_child_integration_threads(&parent.id).unwrap().len(),
        1
    );

    let single_read = db.mark_session_read(&parent.id, true).unwrap();
    assert_eq!(single_read.sessions_cleared, 1);
    assert_eq!(single_read.integration_threads_cleared, 1);
    assert!(!db.get_session(&parent.id).unwrap().unwrap().marked_unread);
    assert_eq!(
        db.get_session(&child.id)
            .unwrap()
            .unwrap()
            .integration_thread
            .unwrap()
            .unread_count,
        0
    );

    db.update_session_metadata(
        &sibling.id,
        crate::models::UpdateSessionMetadataInput {
            marked_unread: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    db.update_session_metadata(
        &other_proj_session.id,
        crate::models::UpdateSessionMetadataInput {
            marked_unread: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    db.update_integration_thread_digest(&child.id, "Second reply", true)
        .unwrap();

    let proj_read = db.mark_project_read(&proj_a.id).unwrap();
    assert_eq!(proj_read.sessions_cleared, 1);
    assert_eq!(proj_read.integration_threads_cleared, 1);
    assert!(!db.get_session(&sibling.id).unwrap().unwrap().marked_unread);
    assert!(
        db.get_session(&other_proj_session.id)
            .unwrap()
            .unwrap()
            .marked_unread
    );

    let all_read = db.mark_all_sessions_read().unwrap();
    assert_eq!(all_read.sessions_cleared, 1);
    assert!(
        !db.get_session(&other_proj_session.id)
            .unwrap()
            .unwrap()
            .marked_unread
    );

    let reordered = db
        .reorder_sessions(
            &proj_a.id,
            &[sibling.id.clone(), forked.id.clone(), parent.id.clone()],
        )
        .unwrap();
    let order_map: std::collections::HashMap<String, Option<i64>> = reordered
        .into_iter()
        .map(|s| (s.id, s.sort_order))
        .collect();
    assert_eq!(order_map.get(&sibling.id), Some(&Some(0)));
    assert_eq!(order_map.get(&forked.id), Some(&Some(1)));
    assert_eq!(order_map.get(&parent.id), Some(&Some(2)));
}

#[test]
fn project_default_route_and_parent_child_cascade_behave_atomically() {
    let db = Database::open_in_memory().unwrap();

    let proj = db
        .create_project(CreateProjectInput {
            name: "Client Acme".to_string(),
            roots: vec!["/repo/acme".to_string()],
        })
        .unwrap();
    assert!(proj.default_route.is_none());

    let work_route = crate::models::ProjectDefaultRoute {
        provider_id: "openai".to_string(),
        model_id: "gpt-5.4".to_string(),
        credential_kind: "subscription".to_string(),
        credential_id: Some("acct-work".to_string()),
        reasoning_effort: Some("high".to_string()),
    };

    let updated_proj = db
        .update_project(
            &proj.id,
            UpdateProjectInput {
                default_route: Some(Some(work_route.clone())),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated_proj.default_route.as_ref(), Some(&work_route));

    // General workspace also accepts default_route.
    let updated_general = db
        .update_project(
            GENERAL_PROJECT_ID,
            UpdateProjectInput {
                default_route: Some(Some(work_route.clone())),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(updated_general.default_route.as_ref(), Some(&work_route));

    // New parent session inherits the project default route automatically.
    let parent = db
        .create_session(CreateSessionInput {
            project_id: proj.id.clone(),
            title: Some("Launch Ops".to_string()),
        })
        .unwrap();
    assert_eq!(parent.model_provider.as_deref(), Some("openai"));
    assert_eq!(parent.model_id.as_deref(), Some("gpt-5.4"));
    assert_eq!(parent.credential_kind.as_deref(), Some("subscription"));
    assert_eq!(parent.credential_id.as_deref(), Some("acct-work"));
    assert_eq!(parent.reasoning_effort.as_deref(), Some("high"));

    // New agent session without explicit route also inherits project default.
    let agent = db
        .create_agent_session(crate::models::CreateAgentSessionInput {
            project_id: proj.id.clone(),
            agent_name: Some("lead".to_string()),
            title: Some("Lead".to_string()),
            system_prompt_override: None,
            parent_session_id: None,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
            workspace_mode: SessionWorkspaceMode::Inherit,
            worktree_path: None,
            worktree_branch: None,
        })
        .unwrap();
    assert_eq!(agent.credential_id.as_deref(), Some("acct-work"));

    // Child 1 inherits parent route (route_inherited = true).
    let child_inherited = db
        .create_integration_thread_session(crate::models::CreateIntegrationThreadInput {
            project_id: proj.id.clone(),
            parent_session_id: Some(parent.id.clone()),
            title: Some("#dev-alerts".to_string()),
            connector_id: "slack".to_string(),
            account_id: None,
            kind: crate::models::IntegrationThreadKind::Bridge,
            scope_label: "#dev-alerts".to_string(),
            scoped_tools_only: false,
            read_only: false,
            watch_interval_mins: None,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
        })
        .unwrap();
    assert_eq!(child_inherited.credential_id.as_deref(), Some("acct-work"));
    assert!(
        child_inherited
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Child 2 has explicit override (route_inherited = false).
    let child_pinned = db
        .create_integration_thread_session(crate::models::CreateIntegrationThreadInput {
            project_id: proj.id.clone(),
            parent_session_id: Some(parent.id.clone()),
            title: Some("Sprint 16".to_string()),
            connector_id: "linear".to_string(),
            account_id: None,
            kind: crate::models::IntegrationThreadKind::McpThread,
            scope_label: "Sprint 16".to_string(),
            scoped_tools_only: true,
            read_only: false,
            watch_interval_mins: None,
            model_provider: Some("xai".to_string()),
            model_id: Some("grok-4".to_string()),
            credential_kind: Some("subscription".to_string()),
            credential_id: Some("acct-grok".to_string()),
            reasoning_effort: None,
        })
        .unwrap();
    assert_eq!(child_pinned.credential_id.as_deref(), Some("acct-grok"));
    assert!(
        !child_pinned
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Changing parent route cascades ONLY to route_inherited = true children.
    let cascade = db
        .set_session_route_and_cascade(
            &parent.id,
            Some("openai"),
            Some("gpt-5.4"),
            Some("subscription"),
            Some("acct-personal"),
            Some("medium"),
            false,
        )
        .unwrap();
    assert_eq!(
        cascade.session.credential_id.as_deref(),
        Some("acct-personal")
    );
    assert_eq!(cascade.cascaded_children.len(), 1);
    assert_eq!(cascade.cascaded_children[0].id, child_inherited.id);
    assert_eq!(
        cascade.cascaded_children[0].credential_id.as_deref(),
        Some("acct-personal")
    );
    assert!(
        cascade.cascaded_children[0]
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Pinned child must remain untouched on acct-grok.
    let pinned_after = db.get_session(&child_pinned.id).unwrap().unwrap();
    assert_eq!(pinned_after.credential_id.as_deref(), Some("acct-grok"));
    assert!(
        !pinned_after
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Explicitly switching child 1 detaches it from parent inheritance.
    let detached = db
        .set_session_route_and_cascade(
            &child_inherited.id,
            Some("xai"),
            Some("grok-4-fast"),
            Some("subscription"),
            Some("acct-grok"),
            None,
            false,
        )
        .unwrap();
    assert!(detached.cascaded_children.is_empty());
    assert!(
        !detached
            .session
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Resetting child 1 back to inherit copies parent's current route and re-enables cascade.
    let reattached = db
        .set_session_route_and_cascade(&child_inherited.id, None, None, None, None, None, true)
        .unwrap();
    assert_eq!(
        reattached.session.credential_id.as_deref(),
        Some("acct-personal")
    );
    assert!(
        reattached
            .session
            .integration_thread
            .as_ref()
            .unwrap()
            .route_inherited
    );

    // Clearing project default route removes it cleanly.
    let cleared = db
        .update_project(
            &proj.id,
            UpdateProjectInput {
                default_route: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(cleared.default_route.is_none());
}
