use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use seri_extensions::injection_scan::scan_for_injection;
use seri_extensions::memory::{MemoryScope, MemoryStore};
use seri_extensions::policy::{validate_policy_content, PolicyStore};
use seri_extensions::review::ReviewInbox;
use seri_extensions::skills::{is_valid_skill_name, parse_skill_markdown, SKILL_FILENAME};
use seri_providers::ModelTier;
use seri_storage::artifacts::ArtifactStore;
use seri_storage::fs::atomic_write;
use seri_storage::models::{
    NewReviewProposalInput, PortableMessageRecord, ReviewProposalKind, SessionSummary,
    SyncMessageApplyOutcome, SyncedProjectPayload, SyncedSessionPayload, GENERAL_PROJECT_ID,
};
use seri_storage::redact::redact_text;
use seri_storage::secrets::{SecretKey, SecretStore};
use seri_storage::Database;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::crypto::VaultKey;
use crate::error::SyncError;
use crate::hlc::{now_ms, Hlc};
use crate::memory_merge::merge_memory_documents;
use crate::protocol::{
    InitSyncVaultResult, SyncOp, SyncRunReport, SyncSegmentEnvelope, SYNC_PROTOCOL_VERSION,
};
use crate::transport::SyncTransport;

const VAULT_SECRET_ID: &str = "primary";
const SYNC_LAST_EXPORT_HASH_KEY: &str = "sync.last_export_digest";
const PROTECTED_BLOB_TTL_MS: i64 = 15 * 60 * 1_000;

pub struct SyncEngine {
    db: Database,
    artifacts: ArtifactStore,
    memories: MemoryStore,
    policies: PolicyStore,
    skills_dir: PathBuf,
    secrets: Arc<dyn SecretStore>,
    sync_lock: Mutex<()>,
}

impl SyncEngine {
    pub fn new(
        db: Database,
        artifacts: ArtifactStore,
        memories: MemoryStore,
        policies: PolicyStore,
        skills_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        Self {
            db,
            artifacts,
            memories,
            policies,
            skills_dir,
            secrets,
            sync_lock: Mutex::new(()),
        }
    }

    pub fn initialize_vault(&self, device_name: &str) -> Result<InitSyncVaultResult, SyncError> {
        let state = self.db.ensure_sync_device_state(device_name)?;
        let vault_id = format!("vault-{}", Uuid::new_v4().simple());
        let key = VaultKey::generate()?;
        let recovery_code = key.to_recovery_code();
        let secret_key = SecretKey::sync_vault_key(VAULT_SECRET_ID)?;
        self.secrets.set(&secret_key, &recovery_code)?;
        self.db
            .update_sync_device_vault(Some(&vault_id), Some(device_name))?;
        Ok(InitSyncVaultResult {
            vault_id,
            recovery_code,
            device_id: state.device_id,
        })
    }

    pub fn join_vault(
        &self,
        vault_id: &str,
        recovery_code: &str,
        device_name: &str,
    ) -> Result<String, SyncError> {
        let clean_vault = vault_id.trim();
        if clean_vault.is_empty() {
            return Err(SyncError::InvalidInput(
                "Vault ID cannot be empty.".to_string(),
            ));
        }
        let key = VaultKey::from_recovery_code(recovery_code)?;
        let normalized_code = key.to_recovery_code();
        let secret_key = SecretKey::sync_vault_key(VAULT_SECRET_ID)?;
        self.secrets.set(&secret_key, &normalized_code)?;
        let updated = self
            .db
            .update_sync_device_vault(Some(clean_vault), Some(device_name))?;
        Ok(updated.device_id)
    }

    pub fn export_recovery_code(&self) -> Result<String, SyncError> {
        let secret_key = SecretKey::sync_vault_key(VAULT_SECRET_ID)?;
        let raw = self.secrets.get(&secret_key)?.ok_or_else(|| {
            SyncError::NotConfigured("Sync vault has not been set up on this computer.".to_string())
        })?;
        // Validate round-trip before returning.
        let key = VaultKey::from_recovery_code(&raw)?;
        Ok(key.to_recovery_code())
    }

    fn load_vault_context(&self) -> Result<(String, String, String, VaultKey), SyncError> {
        let state = self
            .db
            .get_sync_device_state()?
            .ok_or_else(|| SyncError::NotConfigured("Sync device state missing.".to_string()))?;
        let vault_id = state
            .vault_id
            .ok_or_else(|| SyncError::NotConfigured("Sync vault is not linked yet.".to_string()))?;
        let secret_key = SecretKey::sync_vault_key(VAULT_SECRET_ID)?;
        let raw = self.secrets.get(&secret_key)?.ok_or_else(|| {
            SyncError::NotConfigured("Sync recovery key missing from OS Keychain.".to_string())
        })?;
        let key = VaultKey::from_recovery_code(&raw)?;
        Ok((vault_id, state.device_id, state.device_name, key))
    }

    fn load_hlc(&self, device_id: &str) -> Result<Hlc, SyncError> {
        let state = self
            .db
            .get_sync_device_state()?
            .ok_or_else(|| SyncError::NotConfigured("Sync device state missing.".to_string()))?;
        Ok(Hlc::new(
            state.hlc_last_ms,
            state.hlc_last_counter,
            device_id.to_string(),
        ))
    }

    pub async fn sync_once(
        &self,
        transport: &dyn SyncTransport,
    ) -> Result<SyncRunReport, SyncError> {
        let mut report = self.pull(transport).await?;
        let pushed = self.push(transport).await?;
        report.pushed_segment = pushed.pushed_segment;
        report.pushed_ops = pushed.pushed_ops;
        report.pushed_blobs = pushed.pushed_blobs;
        report.synced_at_ms = now_ms();
        Ok(report)
    }

    pub async fn push(&self, transport: &dyn SyncTransport) -> Result<SyncRunReport, SyncError> {
        let (vault_id, device_id, device_name, key) = self.load_vault_context()?;
        let mut report = SyncRunReport {
            synced_at_ms: now_ms(),
            ..Default::default()
        };

        let (ops, blob_uploads, digest_hex, next_seq, hlc_ms, hlc_counter) = {
            let _guard = self
                .sync_lock
                .lock()
                .map_err(|_| SyncError::InvalidInput("sync lock poisoned".to_string()))?;
            let state = self.db.get_sync_device_state()?.ok_or_else(|| {
                SyncError::NotConfigured("Sync device state missing.".to_string())
            })?;
            let mut hlc = Hlc::new(state.hlc_last_ms, state.hlc_last_counter, device_id.clone());
            let mut ops = Vec::new();
            let mut blob_uploads: Vec<(String, String, Vec<u8>)> = Vec::new();

            // 1. Projects (portable metadata only — OS roots are NEVER pushed).
            let projects = self.db.list_projects(true)?;
            for proj in &projects {
                let op_hlc = hlc.tick(proj.updated_at_ms.max(now_ms()));
                ops.push(SyncOp::UpsertProject {
                    hlc: op_hlc,
                    project: SyncedProjectPayload {
                        id: proj.id.clone(),
                        name: proj.name.clone(),
                        kind: proj.kind,
                        archived: proj.archived,
                        pinned: proj.pinned,
                        default_route: proj.default_route.clone(),
                        created_at_ms: proj.created_at_ms,
                        updated_at_ms: proj.updated_at_ms,
                    },
                });
            }

            // 2. Sessions in topological order (parents before children).
            let mut all_sessions = Vec::new();
            for proj in &projects {
                let list = self.db.list_sessions(&proj.id)?;
                all_sessions.extend(list);
            }
            let ordered_sessions = topological_sort_sessions(all_sessions);

            for sess in &ordered_sessions {
                let op_hlc = hlc.tick(sess.updated_at_ms.max(now_ms()));
                let (compact_window_start, compact_recap_json, archivist_cursor) =
                    self.db.get_session_sync_extras(&sess.id)?;
                ops.push(SyncOp::UpsertSession {
                    hlc: op_hlc.clone(),
                    session: SyncedSessionPayload {
                        id: sess.id.clone(),
                        project_id: sess.project_id.clone(),
                        parent_session_id: sess.parent_session_id.clone(),
                        fork_from_seq: sess.fork_from_seq.and_then(|v| u32::try_from(v).ok()),
                        title: sess.title.clone(),
                        agent_name: sess.agent_name.clone(),
                        system_prompt_override: sess.system_prompt_override.clone(),
                        model_provider: sess.model_provider.clone(),
                        model_id: sess.model_id.clone(),
                        credential_kind: sess.credential_kind.clone(),
                        reasoning_effort: sess.reasoning_effort.clone(),
                        compact_window_start,
                        compact_recap_json,
                        archivist_cursor,
                        pinned: sess.pinned,
                        archived: sess.archived,
                        marked_unread: sess.marked_unread,
                        sort_order: sess.sort_order,
                        execution_device_id: sess.execution_device_id.clone(),
                        execution_ssh_host: sess.execution_ssh_host.clone(),
                        isolation_mode: sess.isolation_mode,
                        created_at_ms: sess.created_at_ms,
                        updated_at_ms: sess.updated_at_ms,
                    },
                });

                let messages = self
                    .db
                    .list_portable_session_messages(&sess.id, &device_id)?;
                if !messages.is_empty() {
                    let msg_hlc = hlc.tick(now_ms());
                    ops.push(SyncOp::SyncSessionMessages {
                        hlc: msg_hlc,
                        session_id: sess.id.clone(),
                        origin_device_name: device_name.clone(),
                        messages,
                    });
                }

                // Artifacts referenced by this session.
                let arts = self.db.list_session_artifacts(&sess.id)?;
                for art in arts {
                    if let Ok((mime, bytes)) =
                        self.artifacts
                            .read_artifact(&self.db, &sess.id, &art.sha256)
                    {
                        let art_hlc = hlc.tick(art.created_at_ms.max(now_ms()));
                        ops.push(SyncOp::ArtifactRef {
                            hlc: art_hlc,
                            session_id: sess.id.clone(),
                            sha256: art.sha256.clone(),
                            mime,
                            bytes: bytes.len() as i64,
                        });
                        blob_uploads.push((art.sha256, sess.id.clone(), bytes));
                    }
                }
            }

            // 3. Plans & Tree Blueprints.
            for plan in self.db.list_all_plans()? {
                let plan_hlc = hlc.tick(plan.updated_at_ms.max(now_ms()));
                ops.push(SyncOp::UpsertPlan {
                    hlc: plan_hlc,
                    plan,
                });
            }
            for bp in self.db.list_tree_blueprints()? {
                let bp_hlc = hlc.tick(bp.updated_at_ms.max(now_ms()));
                ops.push(SyncOp::UpsertTreeBlueprint {
                    hlc: bp_hlc,
                    blueprint: bp,
                });
            }

            // 4. Memories: USER.md, global MEMORY.md, and per-project MEMORY.md.
            for scope in collect_memory_scopes(&projects) {
                if let Ok(doc) = self.memories.read_scope(&scope) {
                    if !doc.content.trim().is_empty() {
                        let mem_hlc = hlc.tick(now_ms());
                        ops.push(SyncOp::UpsertMemory {
                            hlc: mem_hlc,
                            scope_key: scope.scope_key().to_string(),
                            project_id: scope.project_id().map(ToOwned::to_owned),
                            content: doc.content,
                        });
                    }
                }
            }

            // 5. Policies per tier.
            for tier in ModelTier::ALL {
                let versions = self.db.list_policy_versions(tier.as_str(), 1)?;
                if let Some(latest) = versions.into_iter().next() {
                    let pol_hlc = hlc.tick(latest.promoted_at_ms.max(now_ms()));
                    ops.push(SyncOp::UpsertPolicy {
                        hlc: pol_hlc,
                        tier: tier.as_str().to_string(),
                        version: latest.version,
                        content: latest.content,
                        note: latest.note,
                        active: latest.active,
                    });
                }
            }

            // 6. Global skills under `<SERI_DATA_DIR>/skills/`.
            for (skill_name, content) in read_global_skills(&self.skills_dir) {
                let sk_hlc = hlc.tick(now_ms());
                ops.push(SyncOp::UpsertGlobalSkill {
                    hlc: sk_hlc,
                    skill_name,
                    content,
                });
            }

            // 7. Portable ReviewInbox proposals (logical_target).
            for prop in self.db.list_portable_review_proposals()? {
                let prop_hlc = hlc.tick(prop.created_at_ms.max(now_ms()));
                ops.push(SyncOp::UpsertReviewProposal {
                    hlc: prop_hlc,
                    proposal: prop,
                });
            }

            // 8. Tombstones (deletions).
            for tomb in self.db.list_sync_tombstones()? {
                match tomb.entity_type.as_str() {
                    "project" => ops.push(SyncOp::DeleteProject {
                        hlc: tomb.deleted_hlc,
                        project_id: tomb.entity_id,
                    }),
                    "session" => ops.push(SyncOp::DeleteSession {
                        hlc: tomb.deleted_hlc,
                        session_id: tomb.entity_id,
                    }),
                    _ => {}
                }
            }

            // Compute stable content digest (ignoring freshly ticked HLC strings) so idle syncs are no-ops.
            let content_fingerprint = compute_ops_fingerprint(&ops);
            let prev_fingerprint = self
                .db
                .get_setting(SYNC_LAST_EXPORT_HASH_KEY)?
                .and_then(|v| v.as_str().map(ToOwned::to_owned));

            if prev_fingerprint.as_deref() == Some(content_fingerprint.as_str()) {
                return Ok(report);
            }

            (
                ops,
                blob_uploads,
                content_fingerprint,
                state.last_pushed_seq + 1,
                hlc.wall_ms,
                hlc.counter,
            )
        };

        // Upload blobs BEFORE the segment so no receiver ever observes a dangling artifact ref.
        let mut seen_blobs = HashSet::new();
        for (sha256, _sid, bytes) in blob_uploads {
            if !seen_blobs.insert(sha256.clone()) {
                continue;
            }
            let blob_key = format!("vault/{vault_id}/blobs/{sha256}.blob.enc");
            let encrypted_blob = key.encrypt_blob(&sha256, &bytes)?;
            if transport.put_if_absent(blob_key, encrypted_blob).await? {
                report.pushed_blobs += 1;
            }
        }

        let envelope = SyncSegmentEnvelope {
            protocol_version: SYNC_PROTOCOL_VERSION,
            vault_id: vault_id.clone(),
            origin_device_id: device_id.clone(),
            origin_device_name: device_name,
            segment_seq: next_seq,
            created_at_ms: now_ms(),
            ops,
        };
        let raw_json = serde_json::to_string(&envelope)
            .map_err(|err| SyncError::InvalidInput(err.to_string()))?;
        let redacted_json = redact_text(&raw_json).text;
        let aad = format!("{vault_id}|{device_id}|{next_seq}|v{SYNC_PROTOCOL_VERSION}");
        let (ciphertext, blake3_hash) =
            key.encrypt_segment(aad.as_bytes(), redacted_json.as_bytes())?;
        let short_hash = &blake3_hash[..16.min(blake3_hash.len())];
        let seg_key =
            format!("vault/{vault_id}/segments/{device_id}/{next_seq:012}_{short_hash}.seg.enc");

        transport.put_if_absent(seg_key, ciphertext).await?;

        self.db
            .advance_sync_hlc_state(hlc_ms, hlc_counter, Some(next_seq), Some(now_ms()))?;
        self.db.set_setting(
            SYNC_LAST_EXPORT_HASH_KEY,
            &serde_json::Value::String(digest_hex),
        )?;

        report.pushed_segment = true;
        report.pushed_ops = u32::try_from(envelope.ops.len()).unwrap_or(u32::MAX);
        report.synced_at_ms = now_ms();
        Ok(report)
    }

    pub async fn pull(&self, transport: &dyn SyncTransport) -> Result<SyncRunReport, SyncError> {
        let (vault_id, local_device_id, _device_name, key) = self.load_vault_context()?;
        let mut report = SyncRunReport {
            synced_at_ms: now_ms(),
            ..Default::default()
        };

        let prefix = format!("vault/{vault_id}/segments/");
        let mut keys = transport.list_prefix(prefix.clone()).await?;
        keys.sort();

        // Parse & sort by (segment_seq, key) so causal segments apply in order.
        let mut unseen: Vec<(i64, String, String)> = Vec::new();
        for seg_key in keys {
            let Some((origin_dev, seq)) = parse_segment_key(&seg_key, &prefix) else {
                continue;
            };
            if origin_dev == local_device_id {
                continue;
            }
            if self.db.is_sync_segment_applied(&origin_dev, seq)? {
                continue;
            }
            unseen.push((seq, origin_dev, seg_key));
        }
        unseen.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));

        let mut hlc = self.load_hlc(&local_device_id)?;

        for (seq, origin_dev, seg_key) in unseen {
            let Some(ciphertext) = transport.get(seg_key.clone()).await? else {
                continue;
            };
            let blake3_hash = blake3::hash(&ciphertext).to_hex().to_string();
            let aad = format!("{vault_id}|{origin_dev}|{seq}|v{SYNC_PROTOCOL_VERSION}");
            let plaintext = key.decrypt_segment(aad.as_bytes(), &ciphertext)?;
            let envelope: SyncSegmentEnvelope = serde_json::from_slice(&plaintext)
                .map_err(|err| SyncError::InvalidInput(format!("corrupt segment JSON: {err}")))?;

            if envelope.vault_id != vault_id {
                return Err(SyncError::SecurityRejected(
                    "Segment vault_id mismatch.".to_string(),
                ));
            }

            // Pre-download any missing encrypted artifact blobs referenced by this segment.
            let mut downloaded_blobs: HashMap<String, Vec<u8>> = HashMap::new();
            for op in &envelope.ops {
                if let SyncOp::ArtifactRef { sha256, .. } = op {
                    if downloaded_blobs.contains_key(sha256) {
                        continue;
                    }
                    let blob_key = format!("vault/{vault_id}/blobs/{sha256}.blob.enc");
                    if let Some(enc_blob) = transport.get(blob_key).await? {
                        let raw_blob = key.decrypt_blob(sha256, &enc_blob)?;
                        let actual_sha = sha256_hex(&raw_blob);
                        if actual_sha != sha256.to_ascii_lowercase() {
                            return Err(SyncError::SecurityRejected(
                                "Artifact blob SHA-256 integrity mismatch.".to_string(),
                            ));
                        }
                        self.db.protect_sync_blob(sha256, PROTECTED_BLOB_TTL_MS)?;
                        downloaded_blobs.insert(sha256.clone(), raw_blob);
                        report.pulled_blobs += 1;
                    }
                }
            }

            // Apply operations in topological passes.
            let _guard = self
                .sync_lock
                .lock()
                .map_err(|_| SyncError::InvalidInput("sync lock poisoned".to_string()))?;

            for op in &envelope.ops {
                if let Some(op_hlc) = op_hlc(op) {
                    hlc.receive(op_hlc, now_ms());
                }
                match op {
                    SyncOp::UpsertProject {
                        hlc: op_hlc,
                        project,
                    } => {
                        if self.db.upsert_synced_project(project, op_hlc)? {
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::DeleteProject {
                        hlc: op_hlc,
                        project_id,
                    } => {
                        self.db
                            .record_sync_tombstone("project", project_id, op_hlc)?;
                        if project_id != GENERAL_PROJECT_ID {
                            let _ = self.db.delete_project(project_id);
                        }
                        report.applied_ops += 1;
                    }
                    _ => {}
                }
            }

            // Pass 2: Sessions (parents before children).
            let mut session_ops: Vec<(&str, &SyncedSessionPayload)> = envelope
                .ops
                .iter()
                .filter_map(|op| match op {
                    SyncOp::UpsertSession { hlc: h, session } => Some((h.as_str(), session)),
                    _ => None,
                })
                .collect();
            session_ops.sort_by_key(|(_, s)| usize::from(s.parent_session_id.is_some()));
            for (op_hlc, session) in session_ops {
                if self.db.upsert_synced_session(session, op_hlc)? {
                    report.applied_ops += 1;
                }
            }

            // Pass 3: Session deletions, messages (with deterministic auto-fork), artifacts, plans, blueprints, memories, policies, skills, reviews.
            for op in &envelope.ops {
                match op {
                    SyncOp::DeleteSession {
                        hlc: op_hlc,
                        session_id,
                    } => {
                        self.db
                            .record_sync_tombstone("session", session_id, op_hlc)?;
                        let _ = self.db.delete_session(session_id);
                        report.applied_ops += 1;
                    }
                    SyncOp::SyncSessionMessages {
                        hlc: op_hlc,
                        session_id,
                        origin_device_name,
                        messages,
                    } => {
                        if self
                            .db
                            .is_tombstoned_at_or_after("session", session_id, op_hlc)?
                        {
                            continue;
                        }
                        if self.db.get_session(session_id)?.is_none() {
                            continue;
                        }
                        match self.db.apply_synced_session_messages(
                            session_id,
                            &local_device_id,
                            messages,
                        )? {
                            SyncMessageApplyOutcome::Appended(n) if n > 0 => {
                                report.applied_ops += 1;
                            }
                            SyncMessageApplyOutcome::Diverged {
                                common_prefix_len, ..
                            } => {
                                self.create_conflict_fork_session(
                                    session_id,
                                    &local_device_id,
                                    origin_device_name,
                                    common_prefix_len,
                                    messages,
                                )?;
                                report.auto_forked_sessions += 1;
                                report.applied_ops += 1;
                            }
                            _ => {}
                        }
                    }
                    SyncOp::ArtifactRef {
                        session_id,
                        sha256,
                        mime,
                        ..
                    } => {
                        if self.db.get_session(session_id)?.is_some() {
                            if let Some(raw_bytes) = downloaded_blobs.get(sha256) {
                                let _ = self
                                    .artifacts
                                    .store_bytes(&self.db, session_id, mime, raw_bytes);
                                report.applied_ops += 1;
                            }
                        }
                    }
                    SyncOp::UpsertPlan { hlc: op_hlc, plan } => {
                        if self.db.upsert_synced_plan(plan, op_hlc)? {
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::UpsertTreeBlueprint {
                        hlc: op_hlc,
                        blueprint,
                    } => {
                        if self.db.upsert_synced_tree_blueprint(blueprint, op_hlc)? {
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::UpsertMemory {
                        scope_key,
                        project_id,
                        content,
                        ..
                    } => {
                        if let Some(scope) =
                            parse_memory_scope_key(scope_key, project_id.as_deref())
                        {
                            let local_doc = self.memories.read_scope(&scope)?;
                            let merged =
                                merge_memory_documents(&local_doc.content, content, scope.cap())?;
                            if merged != local_doc.content {
                                self.memories.write_scope_direct(&scope, &merged)?;
                                report.applied_ops += 1;
                            }
                        }
                    }
                    SyncOp::UpsertPolicy {
                        hlc: op_hlc,
                        tier,
                        content,
                        note,
                        ..
                    } => {
                        if let Some(parsed_tier) = ModelTier::parse(tier) {
                            let validated = validate_policy_content(content)?;
                            let current = self.policies.read_active(parsed_tier)?;
                            if validated.trim() == current.trim() {
                                continue;
                            }
                            if current.trim().is_empty()
                                || self
                                    .db
                                    .try_advance_field_clock("policy", tier, "active", op_hlc)?
                            {
                                if current.trim().is_empty() {
                                    self.policies.save_version(
                                        &self.db,
                                        parsed_tier,
                                        &validated,
                                        note.as_deref(),
                                    )?;
                                } else {
                                    // Non-empty diverging policy: route safely into ReviewInbox!
                                    let inbox = ReviewInbox::new(self.db.clone());
                                    let target = self.policies.path_for(parsed_tier);
                                    let rec = inbox.stage(NewReviewProposalInput {
                                        kind: ReviewProposalKind::Policy,
                                        scope: format!("policy-{}", parsed_tier.as_str()),
                                        project_id: None,
                                        target_path: target.to_string_lossy().into_owned(),
                                        title: format!(
                                            "Synced {} policy update from {}",
                                            parsed_tier.as_str(),
                                            envelope.origin_device_name
                                        ),
                                        proposed_content: validated,
                                        base_sha256: None,
                                    })?;
                                    let _ = self.db.set_review_proposal_logical_target(
                                        &rec.id,
                                        &format!("policy:policy-{}", parsed_tier.as_str()),
                                    );
                                    report.policy_conflicts_staged += 1;
                                }
                                report.applied_ops += 1;
                            }
                        }
                    }
                    SyncOp::UpsertGlobalSkill {
                        hlc: op_hlc,
                        skill_name,
                        content,
                    } => {
                        if !is_valid_skill_name(skill_name) {
                            continue;
                        }
                        scan_for_injection(content)
                            .map_err(|err| SyncError::SecurityRejected(err.to_string()))?;
                        let skill_path = self.skills_dir.join(skill_name).join(SKILL_FILENAME);
                        parse_skill_markdown(&skill_path, content)?;
                        if self
                            .db
                            .try_advance_field_clock("skill", skill_name, "body", op_hlc)?
                        {
                            let clean = redact_text(content).text;
                            atomic_write(&skill_path, clean.as_bytes())?;
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::UpsertReviewProposal {
                        hlc: op_hlc,
                        proposal,
                    } => {
                        scan_for_injection(&proposal.proposed_content)
                            .map_err(|err| SyncError::SecurityRejected(err.to_string()))?;
                        if let Some(local_path) =
                            self.resolve_logical_target(&proposal.logical_target)
                        {
                            if self.db.upsert_synced_review_proposal(
                                proposal,
                                &local_path,
                                op_hlc,
                            )? {
                                report.applied_ops += 1;
                            }
                        }
                    }
                    SyncOp::ScheduleOwner {
                        hlc: op_hlc,
                        schedule_id,
                        owner_device_id,
                    } => {
                        if self.db.try_advance_field_clock(
                            "schedule",
                            schedule_id,
                            "owner",
                            op_hlc,
                        )? {
                            let _ = self
                                .db
                                .set_schedule_owner_device(schedule_id, owner_device_id.as_deref());
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::ConnectorOwner {
                        hlc: op_hlc,
                        account_id,
                        owner_device_id,
                    } => {
                        if self.db.try_advance_field_clock(
                            "connector",
                            account_id,
                            "owner",
                            op_hlc,
                        )? {
                            let _ = self
                                .db
                                .set_connector_owner_device(account_id, owner_device_id.as_deref());
                            report.applied_ops += 1;
                        }
                    }
                    SyncOp::UpsertProject { .. }
                    | SyncOp::DeleteProject { .. }
                    | SyncOp::UpsertSession { .. }
                    | SyncOp::Unknown => {}
                }
            }

            self.db
                .record_sync_segment_applied(&origin_dev, seq, &blake3_hash)?;
            report.pulled_segments += 1;
        }

        self.db
            .advance_sync_hlc_state(hlc.wall_ms, hlc.counter, None, Some(now_ms()))?;
        let _ = self.db.prune_expired_protected_blobs();
        report.synced_at_ms = now_ms();
        Ok(report)
    }

    fn create_conflict_fork_session(
        &self,
        parent_session_id: &str,
        local_device_id: &str,
        origin_device_name: &str,
        common_prefix_len: usize,
        remote_messages: &[PortableMessageRecord],
    ) -> Result<String, SyncError> {
        let Some(parent) = self.db.get_session(parent_session_id)? else {
            return Err(SyncError::InvalidInput(
                "parent session missing".to_string(),
            ));
        };
        // Deterministic fork session ID based on (parent_id, first divergent msg_uuid) so repeated pulls are idempotent.
        let div_uuid = remote_messages
            .get(common_prefix_len)
            .map(|m| m.msg_uuid.as_str())
            .unwrap_or("branch");
        let fork_hash = blake3::hash(format!("fork:{parent_session_id}:{div_uuid}").as_bytes())
            .to_hex()
            .to_string();
        let fork_id = format!("fork-{}", &fork_hash[..24]);
        let fork_title = format!("{} (from {})", parent.title, origin_device_name);

        let now = now_ms();
        let (_, _, parent_archivist_cursor) = self.db.get_session_sync_extras(parent_session_id)?;
        self.db.upsert_synced_session(
            &SyncedSessionPayload {
                id: fork_id.clone(),
                project_id: parent.project_id,
                parent_session_id: Some(parent_session_id.to_string()),
                fork_from_seq: Some(common_prefix_len as u32),
                title: fork_title,
                agent_name: parent.agent_name,
                system_prompt_override: parent.system_prompt_override,
                model_provider: parent.model_provider,
                model_id: parent.model_id,
                credential_kind: parent.credential_kind,
                reasoning_effort: parent.reasoning_effort,
                compact_window_start: 0,
                compact_recap_json: None,
                archivist_cursor: parent_archivist_cursor,
                pinned: false,
                archived: false,
                marked_unread: true,
                sort_order: None,
                execution_device_id: parent.execution_device_id,
                execution_ssh_host: parent.execution_ssh_host,
                isolation_mode: parent.isolation_mode,
                created_at_ms: now,
                updated_at_ms: now,
            },
            &format!("{:016}-000000-{local_device_id}", now.max(0)),
        )?;

        let remapped: Vec<PortableMessageRecord> = remote_messages
            .iter()
            .enumerate()
            .map(|(idx, m)| PortableMessageRecord {
                msg_uuid: format!("{fork_id}-m-{idx}"),
                parent_msg_uuid: if idx == 0 {
                    None
                } else {
                    Some(format!("{fork_id}-m-{}", idx - 1))
                },
                origin_device_id: m.origin_device_id.clone(),
                hlc: m.hlc.clone(),
                session_id: fork_id.clone(),
                seq: idx as u32,
                role: m.role.clone(),
                json: m.json.clone(),
                search_text: m.search_text.clone(),
                created_at_ms: m.created_at_ms,
            })
            .collect();

        let _ = self
            .db
            .apply_synced_session_messages(&fork_id, local_device_id, &remapped)?;
        Ok(fork_id)
    }

    fn resolve_logical_target(&self, logical_target: &str) -> Option<String> {
        let trimmed = logical_target.trim();
        if trimmed == "memory:user" {
            return self
                .memories
                .path_for(&MemoryScope::User)
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
        }
        if trimmed == "memory:global" {
            return self
                .memories
                .path_for(&MemoryScope::Global)
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
        }
        if let Some(pid) = trimmed.strip_prefix("memory:project:") {
            return self
                .memories
                .path_for(&MemoryScope::Project {
                    project_id: pid.to_string(),
                })
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
        }
        if let Some(pol) = trimmed.strip_prefix("policy:") {
            let tier_str = pol.strip_prefix("policy-").unwrap_or(pol);
            let tier = ModelTier::parse(tier_str)?;
            return Some(self.policies.path_for(tier).to_string_lossy().into_owned());
        }
        if let Some(skill_name) = trimmed.strip_prefix("skill:global:") {
            if is_valid_skill_name(skill_name) {
                return Some(
                    self.skills_dir
                        .join(skill_name)
                        .join(SKILL_FILENAME)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
        None
    }
}

fn topological_sort_sessions(sessions: Vec<SessionSummary>) -> Vec<SessionSummary> {
    let ids: HashSet<String> = sessions.iter().map(|s| s.id.clone()).collect();
    let mut remaining = sessions;
    let mut ordered = Vec::with_capacity(remaining.len());
    let mut emitted = HashSet::new();

    for _ in 0..8 {
        if remaining.is_empty() {
            break;
        }
        let mut next_round = Vec::new();
        for sess in remaining {
            let parent_ready = match sess.parent_session_id.as_deref() {
                None => true,
                Some(pid) if !ids.contains(pid) => true,
                Some(pid) => emitted.contains(pid),
            };
            if parent_ready {
                emitted.insert(sess.id.clone());
                ordered.push(sess);
            } else {
                next_round.push(sess);
            }
        }
        remaining = next_round;
    }
    ordered.extend(remaining);
    ordered
}

fn collect_memory_scopes(projects: &[seri_storage::models::Project]) -> Vec<MemoryScope> {
    let mut scopes = vec![MemoryScope::User, MemoryScope::Global];
    for proj in projects {
        if proj.id != GENERAL_PROJECT_ID {
            scopes.push(MemoryScope::Project {
                project_id: proj.id.clone(),
            });
        }
    }
    scopes
}

fn parse_memory_scope_key(scope_key: &str, project_id: Option<&str>) -> Option<MemoryScope> {
    match scope_key {
        "user" => Some(MemoryScope::User),
        "memory-global" => Some(MemoryScope::Global),
        "memory-project" => project_id.map(|pid| MemoryScope::Project {
            project_id: pid.to_string(),
        }),
        _ => None,
    }
}

fn read_global_skills(skills_dir: &PathBuf) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(skills_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_valid_skill_name(name) {
            continue;
        }
        let skill_file = path.join(SKILL_FILENAME);
        if let Ok(raw) = std::fs::read_to_string(&skill_file) {
            out.push((name.to_string(), raw));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn parse_segment_key(key: &str, prefix: &str) -> Option<(String, i64)> {
    let rest = key.strip_prefix(prefix)?;
    let (origin_dev, filename) = rest.split_once('/')?;
    let seq_str = filename.split('_').next()?;
    let seq = seq_str.parse::<i64>().ok()?;
    Some((origin_dev.to_string(), seq))
}

fn op_hlc(op: &SyncOp) -> Option<&str> {
    match op {
        SyncOp::UpsertProject { hlc, .. }
        | SyncOp::DeleteProject { hlc, .. }
        | SyncOp::UpsertSession { hlc, .. }
        | SyncOp::DeleteSession { hlc, .. }
        | SyncOp::SyncSessionMessages { hlc, .. }
        | SyncOp::ArtifactRef { hlc, .. }
        | SyncOp::UpsertPlan { hlc, .. }
        | SyncOp::UpsertTreeBlueprint { hlc, .. }
        | SyncOp::UpsertMemory { hlc, .. }
        | SyncOp::UpsertPolicy { hlc, .. }
        | SyncOp::UpsertGlobalSkill { hlc, .. }
        | SyncOp::UpsertReviewProposal { hlc, .. }
        | SyncOp::ScheduleOwner { hlc, .. }
        | SyncOp::ConnectorOwner { hlc, .. } => Some(hlc.as_str()),
        SyncOp::Unknown => None,
    }
}

fn compute_ops_fingerprint(ops: &[SyncOp]) -> String {
    let mut hasher = blake3::Hasher::new();
    for op in ops {
        if let Ok(mut val) = serde_json::to_value(op) {
            if let Some(obj) = val.as_object_mut() {
                obj.remove("hlc");
            }
            if let Ok(s) = serde_json::to_string(&val) {
                hasher.update(s.as_bytes());
                hasher.update(b"\n");
            }
        }
    }
    hasher.finalize().to_hex().to_string()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::MemoryTransport;
    use serde_json::json;
    use seri_storage::models::{CreatePlanInput, CreateProjectInput, CreateSessionInput};
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::TempDir;

    struct DeviceRig {
        _dir: TempDir,
        db: Database,
        artifacts: ArtifactStore,
        memories: MemoryStore,
        policies: PolicyStore,
        skills_dir: PathBuf,
        engine: SyncEngine,
    }

    impl DeviceRig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Database::open(&dir.path().join("seri.db")).unwrap();
            let artifacts = ArtifactStore::new(dir.path().join("artifacts"));
            let memories = MemoryStore::from_memories_dir(dir.path().join("memories"));
            let policies = PolicyStore::from_policies_dir(dir.path().join("policies"));
            let skills_dir = dir.path().join("skills");
            let secrets = Arc::new(MemorySecretStore::new());
            let engine = SyncEngine::new(
                db.clone(),
                artifacts.clone(),
                memories.clone(),
                policies.clone(),
                skills_dir.clone(),
                secrets,
            );
            Self {
                _dir: dir,
                db,
                artifacts,
                memories,
                policies,
                skills_dir,
                engine,
            }
        }
    }

    #[tokio::test]
    async fn two_devices_converge_projects_parent_child_messages_memory_policy_skills_and_blobs() {
        let transport = MemoryTransport::new();
        let pc = DeviceRig::new();
        let mac = DeviceRig::new();

        let init = pc.engine.initialize_vault("Windows PC").unwrap();
        mac.engine
            .join_vault(&init.vault_id, &init.recovery_code, "MacBook")
            .unwrap();

        // PC creates a workspace project (with Windows path), parent + child sessions, messages, image blob, plan, memory, policy, and global skill.
        let proj = pc
            .db
            .create_project(CreateProjectInput {
                name: "Seri App".to_string(),
                roots: vec!["C:\\Users\\Lionel\\seri-desk".to_string()],
            })
            .unwrap();
        let parent = pc
            .db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Architecture Thread".to_string()),
            })
            .unwrap();
        let child = pc
            .db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Subtask".to_string()),
            })
            .unwrap();
        pc.db
            .upsert_synced_session(
                &SyncedSessionPayload {
                    id: child.id.clone(),
                    project_id: proj.id.clone(),
                    parent_session_id: Some(parent.id.clone()),
                    fork_from_seq: Some(0),
                    title: "Subtask".to_string(),
                    agent_name: Some("researcher".to_string()),
                    system_prompt_override: None,
                    model_provider: None,
                    model_id: None,
                    credential_kind: None,
                    reasoning_effort: None,
                    compact_window_start: 0,
                    compact_recap_json: None,
                    archivist_cursor: 3,
                    pinned: false,
                    archived: false,
                    marked_unread: false,
                    sort_order: None,
                    execution_device_id: None,
                    execution_ssh_host: None,
                    isolation_mode: seri_storage::models::WorkspaceIsolationMode::LocalCheckout,
                    created_at_ms: child.created_at_ms,
                    updated_at_ms: child.updated_at_ms + 10,
                },
                "0000000000000001-000001-init",
            )
            .unwrap();

        pc.db
            .append_session_message(
                &parent.id,
                "user",
                &json!({"role":"user","parts":[{"type":"text","text":"Design multi-device sync with sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789"}]}),
                "Design multi-device sync",
                1_000,
            )
            .unwrap();

        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-content";
        let art = pc
            .artifacts
            .store_bytes(&pc.db, &parent.id, "image/png", png_bytes)
            .unwrap();

        pc.db
            .insert_plan(CreatePlanInput {
                session_id: parent.id.clone(),
                project_id: proj.id.clone(),
                title: "Phase 17 Plan".to_string(),
                markdown: "- Build sync\n- Test convergence".to_string(),
            })
            .unwrap();

        pc.memories
            .write_scope_direct(&MemoryScope::User, "- [2026-12-29] Speaks Spanish.")
            .unwrap();
        mac.memories
            .write_scope_direct(&MemoryScope::User, "- [2026-12-30] Travels with MacBook.")
            .unwrap();

        pc.policies
            .save_version(
                &pc.db,
                ModelTier::Frontier,
                "- Always verify builds before opening a PR.",
                Some("v1"),
            )
            .unwrap();

        let skill_path = pc.skills_dir.join("quick-check").join(SKILL_FILENAME);
        atomic_write(
            &skill_path,
            b"---\nname: quick-check\ndescription: Run quick checks\n---\nRun cargo test.",
        )
        .unwrap();

        // Push from PC -> Pull on MacBook.
        let push_rep = pc.engine.push(&transport).await.unwrap();
        assert!(push_rep.pushed_segment);
        assert_eq!(push_rep.pushed_blobs, 1);

        // Second idle push is a 0-op no-op.
        let idle_rep = pc.engine.push(&transport).await.unwrap();
        assert!(!idle_rep.pushed_segment);

        let pull_rep = mac.engine.pull(&transport).await.unwrap();
        assert_eq!(pull_rep.pulled_segments, 1);
        assert_eq!(pull_rep.pulled_blobs, 1);

        // Verify project metadata synced, but Windows root was NOT copied to MacBook!
        let mac_proj = mac.db.get_project(&proj.id).unwrap().unwrap();
        assert_eq!(mac_proj.name, "Seri App");
        assert!(mac_proj.roots.is_empty());

        // Verify parent/child relationship & archivist_cursor survived intact.
        let mac_child = mac.db.get_session(&child.id).unwrap().unwrap();
        assert_eq!(
            mac_child.parent_session_id.as_deref(),
            Some(parent.id.as_str())
        );
        assert_eq!(mac.db.get_archivist_cursor(&child.id).unwrap(), 3);

        // Verify message synced + FTS5 indexed + secret redacted.
        let hits = mac
            .db
            .search_messages(Some(&proj.id), "multi-device", 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        let mac_msgs = mac
            .db
            .list_portable_session_messages(&parent.id, "dev-mac")
            .unwrap();
        assert!(!mac_msgs[0].json.contains("sk-ant-api03-"));

        // Verify artifact blob arrived intact on MacBook.
        let (_mime, mac_bytes) = mac
            .artifacts
            .read_artifact(&mac.db, &parent.id, &art.sha256)
            .unwrap();
        assert_eq!(mac_bytes, png_bytes);

        // Verify USER.md merged BOTH entries cleanly!
        let mac_user_mem = mac.memories.read_scope(&MemoryScope::User).unwrap().content;
        assert!(mac_user_mem.contains("Speaks Spanish."));
        assert!(mac_user_mem.contains("Travels with MacBook."));

        // Verify policy and global skill arrived on MacBook.
        let mac_policy = mac.policies.read_active(ModelTier::Frontier).unwrap();
        assert!(mac_policy.contains("Always verify builds"));
        assert!(mac
            .skills_dir
            .join("quick-check")
            .join(SKILL_FILENAME)
            .is_file());
    }

    #[tokio::test]
    async fn offline_concurrent_chat_turns_auto_fork_without_losing_messages() {
        let transport = MemoryTransport::new();
        let pc = DeviceRig::new();
        let mac = DeviceRig::new();

        let init = pc.engine.initialize_vault("Windows PC").unwrap();
        mac.engine
            .join_vault(&init.vault_id, &init.recovery_code, "MacBook")
            .unwrap();

        let sess = pc
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Travel Notes".to_string()),
            })
            .unwrap();
        pc.db
            .append_session_message(
                &sess.id,
                "user",
                &json!({"role":"user","parts":[{"type":"text","text":"Base prompt"}]}),
                "Base prompt",
                1_000,
            )
            .unwrap();

        // Initial sync so both machines share msg 0.
        pc.engine.push(&transport).await.unwrap();
        mac.engine.pull(&transport).await.unwrap();

        // Both machines go offline and append different replies to the same session!
        pc.db
            .append_session_message(
                &sess.id,
                "assistant",
                &json!({"role":"assistant","parts":[{"type":"text","text":"Reply written on PC"}]}),
                "Reply written on PC",
                2_000,
            )
            .unwrap();
        mac.db
            .append_session_message(
                &sess.id,
                "assistant",
                &json!({"role":"assistant","parts":[{"type":"text","text":"Reply written on MacBook"}]}),
                "Reply written on MacBook",
                2_100,
            )
            .unwrap();

        mac.engine.push(&transport).await.unwrap();
        let pc_pull = pc.engine.pull(&transport).await.unwrap();
        assert_eq!(pc_pull.auto_forked_sessions, 1);

        // Original session preserves PC reply; auto-forked child session preserves MacBook reply!
        let all_sessions = pc.db.list_sessions(GENERAL_PROJECT_ID).unwrap();
        assert_eq!(all_sessions.len(), 2);
        let fork = all_sessions
            .iter()
            .find(|s| s.parent_session_id.as_deref() == Some(sess.id.as_str()))
            .expect("auto-forked child session should exist");
        assert!(fork.title.contains("from MacBook"));
        let fork_msgs = pc
            .db
            .list_portable_session_messages(&fork.id, "dev-pc")
            .unwrap();
        assert_eq!(fork_msgs.len(), 2);
        assert!(fork_msgs[1].json.contains("Reply written on MacBook"));
    }

    #[tokio::test]
    async fn wrong_vault_key_cannot_decrypt_synced_segments() {
        let transport = MemoryTransport::new();
        let pc = DeviceRig::new();
        let intruder = DeviceRig::new();

        let init = pc.engine.initialize_vault("PC").unwrap();
        let wrong_key = VaultKey::generate().unwrap().to_recovery_code();
        intruder
            .engine
            .join_vault(&init.vault_id, &wrong_key, "Intruder")
            .unwrap();

        pc.engine.push(&transport).await.unwrap();
        assert!(intruder.engine.pull(&transport).await.is_err());
    }
}
