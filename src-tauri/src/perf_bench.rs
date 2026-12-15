use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::json;
use seri_core::{ConversationArchive, InterruptGate};
use seri_extensions::{
    preview_evolve_run, HookDecision, HookRunner, HookVerificationCache, HooksTrustManager,
};
use seri_providers::{ChatMessage, ContentPart, MessageRole, ModelTier};
use seri_storage::models::{
    CheckpointEntryState, CheckpointKind, CreateProjectInput, CreateSessionInput,
    NewCheckpointEntry, NewCheckpointInput, StoredMessage, UpsertTrajectoryCompactionInput,
};
use seri_storage::secrets::MemorySecretStore;
use seri_storage::Database;
use seri_tools::checkpoint::normalize_checkpoint_path;
use seri_tools::suite::MutationTarget;
use seri_tools::tools::search::glob_files;
use seri_tools::tools::web::build_web_http_client;
use seri_tools::{CheckpointStore, PermissionPolicy, ToolSuite};
use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use crate::extensions::get_policy_overview_impl;
use crate::reflex::list_reflex_suggestions_impl;
use crate::state::AppState;

const TIMED_RUNS: usize = 7;
const SLOW_TIMED_RUNS: usize = 5;
const SLOW_THRESHOLD_MS: f64 = 500.0;

#[derive(Debug, Clone, Serialize)]
struct BenchResult {
    name: String,
    runs: usize,
    warmup_runs: usize,
    median_ms: f64,
    min_ms: f64,
    max_ms: f64,
    samples_ms: Vec<f64>,
    errors: usize,
    work_units: BTreeMap<String, u64>,
}

#[derive(Debug, Serialize)]
struct BenchReport {
    suite: String,
    profile: String,
    os: String,
    arch: String,
    benchmarks: Vec<BenchResult>,
}

fn round3(val: f64) -> f64 {
    (val * 1000.0).round() / 1000.0
}

fn summarize(
    name: &str,
    samples: Vec<f64>,
    errors: usize,
    work_units: BTreeMap<String, u64>,
) -> BenchResult {
    let mut sorted = samples.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    let median = if sorted.is_empty() {
        0.0
    } else if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    };
    BenchResult {
        name: name.to_string(),
        runs: samples.len(),
        warmup_runs: 1,
        median_ms: round3(median),
        min_ms: round3(sorted.first().copied().unwrap_or(0.0)),
        max_ms: round3(sorted.last().copied().unwrap_or(0.0)),
        samples_ms: samples.into_iter().map(round3).collect(),
        errors,
        work_units,
    }
}

fn run_bench<Ctx, Setup, Run>(name: &str, mut setup: Setup, mut run: Run) -> BenchResult
where
    Setup: FnMut(isize) -> Ctx,
    Run: FnMut(&mut Ctx, isize) -> Result<BTreeMap<String, u64>, String>,
{
    let mut warmup_ctx = setup(-1);
    let warmup_start = Instant::now();
    let warmup_res = run(&mut warmup_ctx, -1);
    let warmup_ms = warmup_start.elapsed().as_secs_f64() * 1000.0;
    if let Err(err) = warmup_res {
        panic!("benchmark '{name}' failed during warmup: {err}");
    }

    let timed_runs = if warmup_ms > SLOW_THRESHOLD_MS {
        SLOW_TIMED_RUNS
    } else {
        TIMED_RUNS
    };

    let mut samples = Vec::with_capacity(timed_runs);
    let mut errors = 0usize;
    let mut last_units = BTreeMap::new();

    for iter in 0..timed_runs {
        let mut ctx = setup(iter as isize);
        let start = Instant::now();
        match run(&mut ctx, iter as isize) {
            Ok(units) => {
                samples.push(start.elapsed().as_secs_f64() * 1000.0);
                last_units = units;
            }
            Err(err) => {
                eprintln!("[perf_bench] {name} iter {iter} error: {err}");
                errors += 1;
            }
        }
    }

    summarize(name, samples, errors, last_units)
}

fn backdate_file(path: &Path, age: Duration) {
    let target = SystemTime::now() - age;
    OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open file for mtime backdate")
        .set_modified(target)
        .expect("set_modified on synthetic file");
}

fn bench_1_sqlite_get_session_mailbox_20k() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let db_path = tmp.path().join("bench_mailbox_20k.db");
    let db = Database::open(&db_path).expect("open db");
    let project = db
        .create_project(CreateProjectInput {
            name: "Bench Mailbox 20k".to_string(),
            roots: vec![tmp.path().to_string_lossy().to_string()],
        })
        .expect("create project");

    let mut session_ids = Vec::with_capacity(50);
    for idx in 0..50 {
        let s = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some(format!("Session {idx}")),
            })
            .expect("create session");
        session_ids.push(s.id);
    }

    let target_sid = session_ids[0].clone();
    {
        let mut conn = Connection::open(&db_path).expect("open raw sqlite");
        let tx = conn.transaction().expect("begin tx");
        let mut stmt = tx
            .prepare(
                "INSERT INTO session_mailbox (
                    id, project_id, from_session_id, to_session_id, kind,
                    hop_depth, correlation_id, body, context_refs_json,
                    status, created_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, 'task', 0, NULL, ?5, '[]', ?6, ?7)",
            )
            .expect("prepare mailbox insert");
        let base_ts = 1_750_000_000_000i64;
        for row in 0..20_000usize {
            let to_sid = &session_ids[row % session_ids.len()];
            let from_sid = &session_ids[(row + 7) % session_ids.len()];
            let status = if row % 4 == 0 { "unread" } else { "processed" };
            stmt.execute(params![
                format!("mail-20k-{row}"),
                project.id,
                from_sid,
                to_sid,
                format!("Mailbox payload #{row} for performance benchmark"),
                status,
                base_ts + (row as i64) * 10,
            ])
            .expect("insert mailbox row");
        }
        drop(stmt);
        tx.commit().expect("commit 20k mailbox rows");
    }

    run_bench(
        "sqlite_get_session_mailbox_20k",
        |_| (),
        |(), _| {
            let mut total_unread: u64 = 0;
            for _ in 0..500 {
                let summary = db
                    .get_session(&target_sid)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "target session missing".to_string())?;
                if summary.unread_mail_count == 0 {
                    return Err("expected unread_mail_count > 0".to_string());
                }
                total_unread += u64::from(summary.unread_mail_count);
            }
            let mut units = BTreeMap::new();
            units.insert("calls".to_string(), 500);
            units.insert("mailbox_rows".to_string(), 20_000);
            units.insert("sessions".to_string(), 50);
            units.insert("total_unread_sum".to_string(), total_unread);
            Ok(units)
        },
    )
}

fn bench_2_sqlite_list_session_mail_activity_25k() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let db_path = tmp.path().join("bench_mail_activity_25k.db");
    let db = Database::open(&db_path).expect("open db");
    let project = db
        .create_project(CreateProjectInput {
            name: "Bench Activity 25k".to_string(),
            roots: vec![tmp.path().to_string_lossy().to_string()],
        })
        .expect("create project");

    let mut session_ids = Vec::with_capacity(100);
    for idx in 0..100 {
        let s = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some(format!("Agent {idx}")),
            })
            .expect("create session");
        session_ids.push(s.id);
    }

    let target_sid = session_ids[0].clone();
    {
        let mut conn = Connection::open(&db_path).expect("open raw sqlite");
        let tx = conn.transaction().expect("begin tx");
        let mut stmt = tx
            .prepare(
                "INSERT INTO session_mailbox (
                    id, project_id, from_session_id, to_session_id, kind,
                    hop_depth, correlation_id, body, context_refs_json,
                    status, created_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, 'note', 0, NULL, ?5, '[]', ?6, ?7)",
            )
            .expect("prepare mailbox insert");
        let base_ts = 1_750_000_000_000i64;
        for row in 0..25_000usize {
            let to_sid = &session_ids[row % session_ids.len()];
            let from_sid = &session_ids[(row + 13) % session_ids.len()];
            let status = if row % 5 == 0 { "unread" } else { "processed" };
            stmt.execute(params![
                format!("mail-25k-{row}"),
                project.id,
                from_sid,
                to_sid,
                format!("Activity record #{row} between sessions"),
                status,
                base_ts + (row as i64) * 5,
            ])
            .expect("insert mailbox row");
        }
        drop(stmt);
        tx.commit().expect("commit 25k mailbox rows");
    }

    run_bench(
        "sqlite_list_session_mail_activity_25k",
        |_| (),
        |(), _| {
            let mut total_rows: u64 = 0;
            for _ in 0..200 {
                let rows = db
                    .list_session_mail_activity(&target_sid, 50)
                    .map_err(|e| e.to_string())?;
                if rows.is_empty() {
                    return Err("expected non-empty mail activity".to_string());
                }
                total_rows += rows.len() as u64;
            }
            let mut units = BTreeMap::new();
            units.insert("calls".to_string(), 200);
            units.insert("mailbox_rows".to_string(), 25_000);
            units.insert("sessions".to_string(), 100);
            units.insert("total_rows_returned".to_string(), total_rows);
            Ok(units)
        },
    )
}

fn build_reflex_session_messages(session_idx: usize) -> Vec<StoredMessage> {
    let payload_4kb: String = format!(
        "stdout: build verified for session {session_idx}\n{}",
        "line: ok checking crate module symbols and latency invariants\n".repeat(66)
    );
    let mut rows = Vec::with_capacity(60);
    let base_ts = 1_750_000_000_000i64 + (session_idx as i64) * 100_000;
    let pattern = session_idx % 3;

    // 10 turns × 6 messages per turn = 60 messages per session.
    for turn in 0..10usize {
        let turn_base_seq = (turn * 6) as i64;
        let ts = base_ts + (turn as i64) * 5_000;

        let (tool_a, args_a, tool_b, args_b) = match (turn % 2, pattern) {
            (0, 0) => (
                "glob",
                json!({ "pattern": "src/**/*.rs" }),
                "shell",
                json!({ "command": "cargo test --workspace" }),
            ),
            (0, 1) => (
                "grep",
                json!({ "pattern": "AppState", "path": "src-tauri/src" }),
                "shell",
                json!({ "command": "cargo clippy --workspace --all-targets" }),
            ),
            (0, _) => (
                "read_file",
                json!({ "path": "package.json" }),
                "shell",
                json!({ "command": "pnpm test" }),
            ),
            _ => (
                "read_file",
                json!({ "path": format!("src/mod_{session_idx}_{turn}.ts") }),
                "grep",
                json!({ "pattern": format!("sym_{session_idx}_{turn}"), "path": "src" }),
            ),
        };

        let call_a_id = format!("call-{session_idx}-{turn}-a");
        let call_b_id = format!("call-{session_idx}-{turn}-b");

        let msgs = [
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: format!("Run workflow step {turn} for session {session_idx}"),
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: call_a_id.clone(),
                    name: tool_a.to_string(),
                    arguments: args_a,
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: call_a_id,
                    content: payload_4kb.clone(),
                    is_error: false,
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: call_b_id.clone(),
                    name: tool_b.to_string(),
                    arguments: args_b,
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: call_b_id,
                    content: payload_4kb.clone(),
                    is_error: false,
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::Text {
                    text: format!("Completed turn {turn} cleanly with zero errors."),
                }],
            },
        ];

        for (offset, msg) in msgs.into_iter().enumerate() {
            let role = match msg.role {
                MessageRole::System => "system",
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
                MessageRole::Tool => "tool",
            };
            rows.push(StoredMessage {
                seq: turn_base_seq + (offset as i64),
                role: role.to_string(),
                json: serde_json::to_value(&msg).expect("serialize ChatMessage"),
                search_text: String::new(),
                created_at_ms: ts + (offset as i64) * 100,
            });
        }
    }
    rows
}

fn bench_3_and_4_reflex_suggestions() -> (BenchResult, BenchResult) {
    let tmp = tempdir().expect("tempdir");
    let data_dir = tmp.path().to_path_buf();
    let seed_state =
        AppState::init_with_secrets(data_dir.clone(), Arc::new(MemorySecretStore::new()))
            .expect("init seed AppState");
    let project = seed_state
        .db
        .create_project(CreateProjectInput {
            name: "Bench Reflex".to_string(),
            roots: vec![tmp.path().to_string_lossy().to_string()],
        })
        .expect("create project");

    let empty_withheld = HashSet::new();
    for idx in 0..100usize {
        let session = seed_state
            .db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some(format!("Workflow Session {idx}")),
            })
            .expect("create session");
        let rows = build_reflex_session_messages(idx);
        seed_state
            .db
            .replace_session_messages(&session.id, &rows, &empty_withheld)
            .expect("seed session messages");
    }
    drop(seed_state);

    let project_id_cold = project.id.clone();
    let data_dir_cold = data_dir.clone();
    let mut cold_count: usize = 0;

    let cold_res = run_bench(
        "reflex_list_suggestions_cold",
        |_| {
            AppState::init_with_secrets(data_dir_cold.clone(), Arc::new(MemorySecretStore::new()))
                .expect("fresh AppState for cold run")
        },
        |state, _| {
            let suggestions = list_reflex_suggestions_impl(state, &project_id_cold)?;
            if suggestions.is_empty() {
                return Err("expected suggestions.len() >= 1".to_string());
            }
            cold_count = suggestions.len();
            let mut units = BTreeMap::new();
            units.insert("sessions".to_string(), 100);
            units.insert("messages_per_session".to_string(), 60);
            units.insert("suggestions_found".to_string(), suggestions.len() as u64);
            Ok(units)
        },
    );

    let warm_state = AppState::init_with_secrets(data_dir, Arc::new(MemorySecretStore::new()))
        .expect("init warm AppState");
    let project_id_warm = project.id;

    let warm_res = run_bench(
        "reflex_list_suggestions_warm",
        |_| (),
        |(), _| {
            let suggestions = list_reflex_suggestions_impl(&warm_state, &project_id_warm)?;
            if suggestions.len() != cold_count || suggestions.is_empty() {
                return Err(format!(
                    "warm suggestion count {} != cold count {}",
                    suggestions.len(),
                    cold_count
                ));
            }
            let mut units = BTreeMap::new();
            units.insert("sessions".to_string(), 100);
            units.insert("messages_per_session".to_string(), 60);
            units.insert("suggestions_found".to_string(), suggestions.len() as u64);
            Ok(units)
        },
    );

    (cold_res, warm_res)
}

fn bench_5_policy_overview_and_evolve_preview() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let data_dir = tmp.path().to_path_buf();
    let state = AppState::init_with_secrets(data_dir.clone(), Arc::new(MemorySecretStore::new()))
        .expect("init AppState");

    let mut project_ids = Vec::new();
    for p in 0..3 {
        let proj = state
            .db
            .create_project(CreateProjectInput {
                name: format!("Policy Project {p}"),
                roots: vec![tmp.path().to_string_lossy().to_string()],
            })
            .expect("create project");
        project_ids.push(proj.id);
    }

    let mut session_ids = Vec::with_capacity(60);
    for s in 0..60usize {
        let sess = state
            .db
            .create_session(CreateSessionInput {
                project_id: project_ids[s % project_ids.len()].clone(),
                title: Some(format!("Trajectory Session {s}")),
            })
            .expect("create session");
        session_ids.push((sess.id, project_ids[s % project_ids.len()].clone()));
    }

    // Seed 6 policy versions for Frontier tier.
    for v in 1..=6u32 {
        let content = format!(
            "# Frontier Policy v{v}\n- Verify tool output before editing files.\n- Prefer focused diffs over full rewrites (rev {v}).\n"
        );
        state
            .policies
            .save_version(
                &state.db,
                ModelTier::Frontier,
                &content,
                Some(&format!("bench policy v{v}")),
            )
            .expect("save policy version");
    }

    let base_ts = 1_750_000_000_000i64;
    let db_path = data_dir.join("seri.db");
    {
        let mut conn = Connection::open(&db_path).expect("open raw sqlite");
        let tx = conn.transaction().expect("begin tx");

        // Align policy_versions timestamps cleanly across 6 hourly windows (v6 active at base_ts + 5h).
        for v in 1..=6i64 {
            tx.execute(
                "UPDATE policy_versions SET promoted_at_ms = ?1 WHERE tier = 'frontier' AND version = ?2",
                params![base_ts + (v - 1) * 3_600_000, v],
            )
            .expect("update policy version promoted_at_ms");
        }

        // Seed 25,000 trajectory_events across 60 sessions (~416-417 events per session).
        let mut stmt = tx
            .prepare(
                "INSERT INTO trajectory_events (
                    v, session_id, project_id, seq, kind, actor,
                    provider_id, model_id, model_tier, credential_kind,
                    payload_json, created_at_ms
                 ) VALUES (1, ?1, ?2, ?3, ?4, 'parent', 'openai', 'gpt-5', 'frontier', 'api_key', ?5, ?6)",
            )
            .expect("prepare trajectory insert");

        let total_events = 25_000usize;
        let base_per_session = total_events / session_ids.len();
        let remainder = total_events % session_ids.len();

        for (s_idx, (sid, pid)) in session_ids.iter().enumerate() {
            let count = base_per_session + usize::from(s_idx < remainder);
            // Sessions 0..30 fall in v5 window (before v6 promoted_at_ms); 30..60 fall in v6 window (after).
            let session_start_ts = if s_idx < 30 {
                base_ts + 4 * 3_600_000 + (s_idx as i64) * 30_000 + 5_000
            } else {
                base_ts + 5 * 3_600_000 + ((s_idx - 30) as i64) * 30_000 + 5_000
            };

            for seq_zero in 0..count {
                let seq = (seq_zero + 1) as i64;
                let (kind, payload) = match seq_zero % 5 {
                    0 => ("turn_start", r#"{"turn":1}"#),
                    1 => ("tool_call", r#"{"tool":"read_file","callId":"c1"}"#),
                    2 => {
                        if seq_zero % 25 == 2 {
                            (
                                "tool_result",
                                r#"{"tool":"read_file","result":{"isError":true}}"#,
                            )
                        } else {
                            (
                                "tool_result",
                                r#"{"tool":"read_file","result":{"isError":false}}"#,
                            )
                        }
                    }
                    3 => ("usage", r#"{"inputTokens":1200,"outputTokens":320}"#),
                    _ => (
                        "done",
                        r#"{"reason":"stop","inputTokens":1200,"outputTokens":320}"#,
                    ),
                };
                stmt.execute(params![
                    sid,
                    pid,
                    seq,
                    kind,
                    payload,
                    session_start_ts + (seq_zero as i64) * 10,
                ])
                .expect("insert trajectory event");
            }
        }
        drop(stmt);
        tx.commit().expect("commit 25k trajectory events");
    }

    // Seed 30 trajectory_compactions (for sessions 0..30; leaving 30..60 uncompacted).
    let total_events = 25_000usize;
    let base_per_session = total_events / session_ids.len();
    let remainder = total_events % session_ids.len();
    for (s_idx, (sid, pid)) in session_ids.iter().take(30).enumerate() {
        let session_event_count = base_per_session + usize::from(s_idx < remainder);
        state
            .db
            .upsert_trajectory_compaction(UpsertTrajectoryCompactionInput {
                session_id: sid.clone(),
                project_id: pid.clone(),
                schema_version: 1,
                last_event_seq: session_event_count as u32,
                primary_model_id: Some("gpt-5".to_string()),
                primary_provider_id: Some("openai".to_string()),
                effective_tier: ModelTier::Frontier.as_str().to_string(),
                tier_mixed: false,
                metrics_json: r#"{"effectiveTier":"frontier","turnCount":83,"toolErrors":4}"#
                    .to_string(),
                narrative_json: r#"{"summary":"Compacted synthetic session trajectory."}"#
                    .to_string(),
            })
            .expect("upsert trajectory compaction");
    }

    run_bench(
        "policy_overview_and_evolve_preview",
        |_| (),
        |(), _| {
            let overview = get_policy_overview_impl(&state, ModelTier::Frontier)?;
            let preview = preview_evolve_run(
                &state.db,
                ModelTier::Frontier,
                ModelTier::Frontier,
                Some(3.0),
                Some(15.0),
            )
            .map_err(|e| e.to_string())?;

            let turn_count = overview
                .verification
                .as_ref()
                .and_then(|v| v.active_metrics.as_ref())
                .map(|m| m.turn_count)
                .unwrap_or(0);
            if turn_count == 0 {
                return Err("expected policy verification active turn_count > 0".to_string());
            }
            let eligible_total =
                preview.eligible_compacted_sessions + preview.pending_uncompacted_sessions;
            if eligible_total == 0 {
                return Err("expected evolve preview eligible candidate count > 0".to_string());
            }

            let mut units = BTreeMap::new();
            units.insert("trajectory_events".to_string(), 25_000);
            units.insert("sessions".to_string(), 60);
            units.insert("policy_versions".to_string(), 6);
            units.insert("compactions".to_string(), 30);
            units.insert("verified_turn_count".to_string(), u64::from(turn_count));
            units.insert("eligible_sessions".to_string(), u64::from(eligible_total));
            Ok(units)
        },
    )
}

fn bench_6_archive_load_200_msgs() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let db = Database::open(&tmp.path().join("bench_archive_200.db")).expect("open db");
    let project = db
        .create_project(CreateProjectInput {
            name: "Bench Archive".to_string(),
            roots: vec![tmp.path().to_string_lossy().to_string()],
        })
        .expect("create project");
    let session = db
        .create_session(CreateSessionInput {
            project_id: project.id,
            title: Some("Large 200-message session".to_string()),
        })
        .expect("create session");

    // 200 messages × ~30KB each ~= 6MB total JSON with tool calls and tool results.
    let large_tool_output =
        "diff --git a/src/lib.rs b/src/lib.rs\n+pub fn measured_work(x: usize) -> usize { x + 1 }\n"
            .repeat(340);
    let large_reply =
        "Detailed architectural verification note covering SQLite read paths and IPC serialization. "
            .repeat(330);

    let mut rows = Vec::with_capacity(200);
    let mut total_json_bytes: u64 = 0;
    let base_ts = 1_750_000_000_000i64;
    for seq in 0..200usize {
        let msg = match seq % 4 {
            0 => ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: format!(
                        "Turn {seq}: inspect workspace and run verification checks.\n{large_reply}"
                    ),
                }],
            },
            1 => ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::Text {
                        text: format!("Invoking tool for seq {seq}.\n{}", &large_reply[..4_096]),
                    },
                    ContentPart::ToolCall {
                        id: format!("tc-{seq}"),
                        name: "read_file".to_string(),
                        arguments: json!({
                            "path": format!("src-tauri/src/module_{seq}.rs"),
                            "context": &large_reply[..8_192],
                        }),
                    },
                ],
            },
            2 => ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: format!("tc-{}", seq - 1),
                    content: large_tool_output.clone(),
                    is_error: false,
                }],
            },
            _ => ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::Text {
                    text: format!("Summary for step {seq}:\n{large_reply}"),
                }],
            },
        };

        let role = match msg.role {
            MessageRole::System => "system",
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::Tool => "tool",
        };
        let val = serde_json::to_value(&msg).expect("serialize message");
        total_json_bytes += serde_json::to_string(&val).expect("measure json").len() as u64;
        rows.push(StoredMessage {
            seq: seq as i64,
            role: role.to_string(),
            json: val,
            search_text: String::new(),
            created_at_ms: base_ts + (seq as i64) * 500,
        });
    }

    db.replace_session_messages(&session.id, &rows, &HashSet::new())
        .expect("seed 200 messages");

    run_bench(
        "archive_load_200_msgs",
        |_| (),
        |(), _| {
            let mut total_loaded: u64 = 0;
            for _ in 0..30 {
                let archive = ConversationArchive::load_from_db(&db, &session.id)
                    .map_err(|e| e.to_string())?;
                if archive.messages.len() != 200 {
                    return Err(format!(
                        "expected 200 messages, got {}",
                        archive.messages.len()
                    ));
                }
                total_loaded += archive.messages.len() as u64;
            }
            let mut units = BTreeMap::new();
            units.insert("calls".to_string(), 30);
            units.insert("messages_per_call".to_string(), 200);
            units.insert("total_messages_loaded".to_string(), total_loaded);
            units.insert("total_json_bytes".to_string(), total_json_bytes);
            Ok(units)
        },
    )
}

fn bench_7_hook_runner_30_turns() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    let hooks_dir = workspace.join(".seri").join("hooks");
    fs::create_dir_all(&hooks_dir).expect("create hooks dir");

    fs::write(
        hooks_dir.join("hooks.yaml"),
        "\
pre_tool_use:
  - tool: shell
    script: check_shell.mjs
    command: node
  - tool: write_file
    script: check_write.mjs
    command: node
  - tool: edit_file
    script: check_edit.mjs
    command: node
  - tool: delete_file
    script: check_delete.mjs
    command: node
  - tool: git_*
    script: check_git.mjs
    command: node
",
    )
    .expect("write hooks.yaml");

    for script in [
        "check_shell.mjs",
        "check_write.mjs",
        "check_edit.mjs",
        "check_delete.mjs",
        "check_git.mjs",
    ] {
        let body = format!(
            "// Hook script {script}\n{}\nprocess.exit(0);\n",
            "const rule = 'verify policy invariants before execution';\n".repeat(35)
        );
        fs::write(hooks_dir.join(script), body).expect("write hook script");
    }

    let db = Database::open(&tmp.path().join("bench_hooks.db")).expect("open db");
    let project = db
        .create_project(CreateProjectInput {
            name: "Bench Hooks".to_string(),
            roots: vec![workspace.to_string_lossy().to_string()],
        })
        .expect("create project");
    HooksTrustManager::approve_hooks_dir(&db, &project.id, &hooks_dir).expect("approve hooks dir");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let cancel = CancellationToken::new();
    let args = json!({ "path": "src/lib.rs" });

    run_bench(
        "hook_runner_30_turns",
        |_| HookVerificationCache::new(),
        |hook_cache, _| {
            let mut allows: u64 = 0;
            for _ in 0..30 {
                let runner = HookRunner::with_shared_cache(
                    db.clone(),
                    project.id.clone(),
                    vec![workspace.clone()],
                    Vec::new(),
                    hook_cache.clone(),
                );
                let decision = rt.block_on(runner.run_pre_tool_use("read_file", &args, &cancel));
                if !matches!(decision, HookDecision::Allow) {
                    return Err(format!("expected HookDecision::Allow, got {decision:?}"));
                }
                allows += 1;
            }
            let mut units = BTreeMap::new();
            units.insert("turns".to_string(), 30);
            units.insert("hook_scripts".to_string(), 5);
            units.insert("allows".to_string(), allows);
            Ok(units)
        },
    )
}

fn bench_8_tool_suite_new_100x() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let root = tmp.path().to_path_buf();
    let policy = PermissionPolicy::default();
    let gate = InterruptGate::new();
    let shared_client = build_web_http_client().expect("build shared web http client");

    run_bench(
        "tool_suite_new_100x",
        |_| (),
        |(), _| {
            let mut constructed: u64 = 0;
            for _ in 0..100 {
                let suite = ToolSuite::new_with_http_client(
                    vec![root.clone()],
                    policy.clone(),
                    gate.clone(),
                    shared_client.clone(),
                );
                black_box(suite.eol_cache());
                constructed += 1;
            }
            let mut units = BTreeMap::new();
            units.insert("suites_constructed".to_string(), constructed);
            Ok(units)
        },
    )
}

fn bench_9_checkpoint_restore_plan_50x100() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    let blobs_dir = tmp.path().join("blobs");
    fs::create_dir_all(&workspace).expect("create workspace");

    let db = Database::open(&tmp.path().join("bench_checkpoint.db")).expect("open db");
    let project = db
        .create_project(CreateProjectInput {
            name: "Bench Checkpoint".to_string(),
            roots: vec![workspace.to_string_lossy().to_string()],
        })
        .expect("create project");
    let session = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("Checkpoint Restore Plan Bench".to_string()),
        })
        .expect("create session");

    let store = CheckpointStore::new(db.clone(), blobs_dir);
    let age = Duration::from_secs(60);

    // Create 80 initial touched files (20KB each) and backdate mtime outside racy-git 2s window.
    let mut base_files: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(80);
    for idx in 0..80usize {
        let p = workspace.join(format!("mod_{idx:03}.rs"));
        let mut content = format!("// initial module {idx}\n").into_bytes();
        let line = format!("pub const LINE_{idx}: usize = {idx};\n").into_bytes();
        while content.len() < 20_480 {
            content.extend_from_slice(&line);
        }
        content.truncate(20_480);
        fs::write(&p, &content).expect("write base file");
        backdate_file(&p, age);
        base_files.push((p, content));
    }

    // Store initial blobs and capture exact normalized paths + hashes for 80 touched files.
    let initial_entries: Vec<NewCheckpointEntry> = base_files
        .iter()
        .map(|(path, bytes)| {
            let hash = store.store_blob(bytes).expect("store initial blob");
            NewCheckpointEntry {
                path: normalize_checkpoint_path(path),
                state: CheckpointEntryState::Present,
                blake3_hash: Some(hash),
                bytes: Some(bytes.len() as i64),
            }
        })
        .collect();
    assert_eq!(initial_entries.len(), 80);

    // Seed 30 checkpoints × 80 touched files each.
    let mut first_cp_id = String::new();
    for cp_idx in 0..30usize {
        let entries: Vec<NewCheckpointEntry> = initial_entries
            .iter()
            .map(|e| NewCheckpointEntry {
                path: e.path.clone(),
                state: CheckpointEntryState::Present,
                blake3_hash: e.blake3_hash.clone(),
                bytes: e.bytes,
            })
            .collect();
        let rec = db
            .insert_checkpoint(NewCheckpointInput {
                session_id: session.id.clone(),
                project_id: project.id.clone(),
                kind: CheckpointKind::Mutation,
                tool_name: "edit_file".to_string(),
                summary: format!("Checkpoint #{cp_idx}"),
                entries,
            })
            .expect("insert checkpoint");
        if cp_idx == 0 {
            first_cp_id = rec.id;
        }
    }

    // Mutate 25 of the 80 files on disk so restore plan must plan real restores.
    for (idx, (path, original)) in base_files.iter().take(25).enumerate() {
        let mut modified = original.clone();
        let marker = format!("// mutated_{idx:03}").into_bytes();
        modified[..marker.len()].copy_from_slice(&marker);
        fs::write(path, &modified).expect("mutate file");
        backdate_file(path, age);
    }

    // Create 20 post-checkpoint files and record 250 write-ledger rows.
    let mut ledger_files: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(20);
    for idx in 0..20usize {
        let p = workspace.join(format!("created_after_{idx:03}.rs"));
        let mut content = format!("// created by Seri {idx}\n").into_bytes();
        let line = b"pub fn generated() -> u32 { 42 }\n";
        while content.len() < 20_480 {
            content.extend_from_slice(line);
        }
        content.truncate(20_480);
        fs::write(&p, &content).expect("write post-checkpoint file");
        backdate_file(&p, age);
        ledger_files.push((p, content));
    }

    let mut ledger_payloads: Vec<(PathBuf, Vec<u8>)> = Vec::with_capacity(250);
    for rev in 0..250usize {
        if rev < ledger_files.len() {
            ledger_payloads.push(ledger_files[rev].clone());
        } else {
            let target = &base_files[rev % base_files.len()];
            let mut synthetic_bytes = target.1.clone();
            synthetic_bytes[0] = (rev % 251) as u8;
            ledger_payloads.push((target.0.clone(), synthetic_bytes));
        }
    }
    let write_refs: Vec<(&Path, &[u8])> = ledger_payloads
        .iter()
        .map(|(p, b)| (p.as_path(), b.as_slice()))
        .collect();
    store
        .record_seri_writes_batch(&session.id, &write_refs)
        .expect("record 250 write ledger rows");

    // Warm StatHashCache once after all file writes & ledger invalidations via a separate session shell snapshot.
    let warm_session = db
        .create_session(CreateSessionInput {
            project_id: project.id.clone(),
            title: Some("Warm StatHashCache Session".to_string()),
        })
        .expect("create warm session");
    store
        .snapshot_before_mutation(
            &warm_session.id,
            &project.id,
            &MutationTarget::Shell {
                command: "warm-cache".to_string(),
                working_dir: workspace.clone(),
                workspace_roots: vec![workspace.clone()],
            },
            std::slice::from_ref(&workspace),
        )
        .expect("warm StatHashCache via shell snapshot");

    run_bench(
        "checkpoint_restore_plan_50x100",
        |_| (),
        |(), _| {
            let plan = store
                .preview_restore(&session.id, &first_cp_id)
                .map_err(|e| e.to_string())?;
            if plan.entries.is_empty() {
                return Err("expected restore plan entries > 0".to_string());
            }
            let mut units = BTreeMap::new();
            units.insert("checkpoints".to_string(), 30);
            units.insert("entries_per_checkpoint".to_string(), 80);
            units.insert("ledger_rows".to_string(), 250);
            units.insert("plan_entries".to_string(), plan.entries.len() as u64);
            Ok(units)
        },
    )
}

fn bench_10_glob_files_10k() -> BenchResult {
    let tmp = tempdir().expect("tempdir");
    let root = tmp.path().to_path_buf();

    // 40 crates × (1 Cargo.toml + 10 subdirs × 20 files) => ~8,040 synthetic files.
    let mut created_files: u64 = 0;
    for crate_idx in 0..40usize {
        let crate_dir = root.join("crates").join(format!("crate_{crate_idx:02}"));
        fs::create_dir_all(&crate_dir).expect("create crate dir");
        fs::write(
            crate_dir.join("Cargo.toml"),
            format!("[package]\nname = \"crate_{crate_idx:02}\"\nversion = \"0.1.0\"\n"),
        )
        .expect("write Cargo.toml");
        created_files += 1;

        for sub in 0..10usize {
            let sub_dir = crate_dir.join("src").join(format!("mod_{sub:02}"));
            fs::create_dir_all(&sub_dir).expect("create sub dir");
            for f in 0..20usize {
                let ext = match f % 4 {
                    0 => "rs",
                    1 => "ts",
                    2 => "json",
                    _ => "md",
                };
                fs::write(
                    sub_dir.join(format!("file_{f:02}.{ext}")),
                    format!("// synthetic file {crate_idx}/{sub}/{f}\n"),
                )
                .expect("write synthetic workspace file");
                created_files += 1;
            }
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let cancel = CancellationToken::new();

    run_bench(
        "glob_files_10k",
        |_| (),
        |(), _| {
            let rs = rt
                .block_on(glob_files(&root, "**/*.rs", cancel.clone()))
                .map_err(|e| e.to_string())?;
            let cargo = rt
                .block_on(glob_files(&root, "Cargo.toml", cancel.clone()))
                .map_err(|e| e.to_string())?;
            if rs.files.is_empty() || cargo.files.is_empty() {
                return Err("expected non-empty glob matches".to_string());
            }
            let mut units = BTreeMap::new();
            units.insert("files_on_disk".to_string(), created_files);
            units.insert("rs_matches".to_string(), rs.files.len() as u64);
            units.insert("cargo_toml_matches".to_string(), cargo.files.len() as u64);
            Ok(units)
        },
    )
}

#[test]
#[ignore = "performance benchmark harness; run with cargo test --release --lib perf_bench -- --ignored --nocapture"]
fn run_all_rust_perf_benchmarks() {
    let mut results = Vec::with_capacity(10);
    results.push(bench_1_sqlite_get_session_mailbox_20k());
    results.push(bench_2_sqlite_list_session_mail_activity_25k());
    let (reflex_cold, reflex_warm) = bench_3_and_4_reflex_suggestions();
    results.push(reflex_cold);
    results.push(reflex_warm);
    results.push(bench_5_policy_overview_and_evolve_preview());
    results.push(bench_6_archive_load_200_msgs());
    results.push(bench_7_hook_runner_30_turns());
    results.push(bench_8_tool_suite_new_100x());
    results.push(bench_9_checkpoint_restore_plan_50x100());
    results.push(bench_10_glob_files_10k());

    println!("\n=== RUST PERFORMANCE BENCHMARK SUMMARY ===");
    println!(
        "{:<38} | {:>4} | {:>9} | {:>8} | {:>8} | {:>6} | Work Units",
        "Benchmark", "Runs", "Median ms", "Min ms", "Max ms", "Errors"
    );
    println!(
        "---------------------------------------+------+-----------+----------+----------+--------+-----------"
    );
    for r in &results {
        let units = r
            .work_units
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "{:<38} | {:>4} | {:>9.3} | {:>8.3} | {:>8.3} | {:>6} | {}",
            r.name, r.runs, r.median_ms, r.min_ms, r.max_ms, r.errors, units
        );
    }
    println!();

    for r in &results {
        assert_eq!(r.errors, 0, "benchmark '{}' recorded errors", r.name);
    }

    if let Ok(out_path) = std::env::var("SERI_BENCH_OUT") {
        let path = PathBuf::from(&out_path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create bench output directory");
        }
        let report = BenchReport {
            suite: "rust".to_string(),
            profile: if cfg!(debug_assertions) {
                "debug".to_string()
            } else {
                "release".to_string()
            },
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            benchmarks: results,
        };
        let payload = serde_json::to_string_pretty(&report).expect("serialize bench report");
        fs::write(&path, format!("{payload}\n")).expect("write rust bench JSON");
        println!("Wrote Rust benchmark JSON to {}", path.display());
    }
}
