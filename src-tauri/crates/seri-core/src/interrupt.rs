use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use seri_storage::models::IntegrationThreadKind;
use tokio::sync::{oneshot, Mutex};
use tokio_util::sync::CancellationToken;

use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanQuestionPrompt {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
    pub allow_other: bool,
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanQuestionAnswer {
    pub id: String,
    pub selected: Vec<String>,
    pub other_text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionDecisionKind {
    AllowOnce,
    AllowProject,
    AllowPrefix,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PlanReviewAction {
    Approve,
    RequestChanges,
    Decline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserHandoffReason {
    Login,
    Captcha,
    Payment,
    Confirmation,
    ManualStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserHandoffAction {
    Continue,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalHandoffReason {
    SecretPrompt,
    InteractiveAuth,
    TuiInteraction,
    ManualStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalHandoffAction {
    Continue,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationProposalAccountOption {
    pub id: String,
    pub label: String,
    pub masked_hint: Option<String>,
    pub account_read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationProposalBridgeTarget {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationThreadProposalSpec {
    pub interrupt_id: String,
    pub call_id: String,
    pub connector_id: String,
    pub display_name: String,
    pub thread_kind: IntegrationThreadKind,
    pub available_accounts: Vec<IntegrationProposalAccountOption>,
    pub selected_account_id: Option<String>,
    pub scope_label: String,
    pub scoped_tools_only: bool,
    pub read_only: bool,
    pub watch_interval_mins: Option<u32>,
    pub available_bridge_targets: Vec<IntegrationProposalBridgeTarget>,
    pub selected_external_chat_id: Option<String>,
    pub will_enable_project_binding: bool,
    pub will_redirect_bridge_parent: bool,
    pub initial_task_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum InterruptRequest {
    PermissionApproval {
        interrupt_id: String,
        call_id: String,
        tool_name: String,
        category: String,
        summary: String,
        detail: String,
        allow_project_grant: bool,
        suggested_shell_prefix: Option<String>,
    },
    AskUser {
        interrupt_id: String,
        question: String,
        options: Vec<String>,
        allow_other: bool,
        multi_select: bool,
    },
    PlanQuestions {
        interrupt_id: String,
        questions: Vec<PlanQuestionPrompt>,
    },
    PlanReview {
        interrupt_id: String,
        plan_id: String,
        title: String,
        markdown: String,
    },
    BrowserHandoff {
        interrupt_id: String,
        reason: BrowserHandoffReason,
        title: String,
        instructions: String,
        current_url: Option<String>,
    },
    TerminalHandoff {
        interrupt_id: String,
        terminal_id: String,
        reason: TerminalHandoffReason,
        title: String,
        instructions: String,
        detected_prompt: Option<String>,
    },
    IntegrationThreadProposal(Box<IntegrationThreadProposalSpec>),
}

impl InterruptRequest {
    pub fn interrupt_id(&self) -> &str {
        match self {
            Self::PermissionApproval { interrupt_id, .. }
            | Self::AskUser { interrupt_id, .. }
            | Self::PlanQuestions { interrupt_id, .. }
            | Self::PlanReview { interrupt_id, .. }
            | Self::BrowserHandoff { interrupt_id, .. }
            | Self::TerminalHandoff { interrupt_id, .. } => interrupt_id,
            Self::IntegrationThreadProposal(spec) => &spec.interrupt_id,
        }
    }

    pub fn matches_response(&self, response: &InterruptResponse) -> bool {
        matches!(
            (self, response),
            (
                Self::PermissionApproval { .. },
                InterruptResponse::PermissionDecision { .. }
            ) | (
                Self::AskUser { .. },
                InterruptResponse::AskUserAnswer { .. }
            ) | (
                Self::PlanQuestions { .. },
                InterruptResponse::PlanQuestionsAnswer { .. }
            ) | (
                Self::PlanReview { .. },
                InterruptResponse::PlanReviewDecision { .. }
            ) | (
                Self::BrowserHandoff { .. },
                InterruptResponse::BrowserHandoffDecision { .. }
            ) | (
                Self::TerminalHandoff { .. },
                InterruptResponse::TerminalHandoffDecision { .. }
            ) | (
                Self::IntegrationThreadProposal(_),
                InterruptResponse::IntegrationThreadDecision { .. }
            )
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum InterruptResponse {
    PermissionDecision {
        decision: PermissionDecisionKind,
        note: Option<String>,
        granted_prefix: Option<String>,
    },
    AskUserAnswer {
        selected: Vec<String>,
        other_text: Option<String>,
        cancelled: bool,
    },
    PlanQuestionsAnswer {
        answers: Vec<PlanQuestionAnswer>,
        cancelled: bool,
    },
    PlanReviewDecision {
        action: PlanReviewAction,
        feedback: Option<String>,
    },
    BrowserHandoffDecision {
        action: BrowserHandoffAction,
        note: Option<String>,
    },
    TerminalHandoffDecision {
        action: TerminalHandoffAction,
        note: Option<String>,
    },
    IntegrationThreadDecision {
        approved: bool,
        account_id: Option<String>,
        scope_label: Option<String>,
        scoped_tools_only: Option<bool>,
        read_only: Option<bool>,
        watch_interval_mins: Option<u32>,
        external_chat_id: Option<String>,
        note: Option<String>,
    },
}

struct PendingInterrupt {
    request: InterruptRequest,
    responder: oneshot::Sender<InterruptResponse>,
}

struct PendingCleanupGuard {
    pending: Arc<Mutex<HashMap<String, PendingInterrupt>>>,
    session_id: String,
    interrupt_id: String,
    armed: bool,
}

impl PendingCleanupGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PendingCleanupGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut map) = self.pending.try_lock() {
            if map
                .get(&self.session_id)
                .is_some_and(|entry| entry.request.interrupt_id() == self.interrupt_id)
            {
                map.remove(&self.session_id);
            }
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let pending = Arc::clone(&self.pending);
            let session_id = std::mem::take(&mut self.session_id);
            let interrupt_id = std::mem::take(&mut self.interrupt_id);
            handle.spawn(async move {
                let mut map = pending.lock().await;
                if map
                    .get(&session_id)
                    .is_some_and(|entry| entry.request.interrupt_id() == interrupt_id)
                {
                    map.remove(&session_id);
                }
            });
        }
    }
}

#[derive(Clone, Default)]
pub struct InterruptGate {
    pending: Arc<Mutex<HashMap<String, PendingInterrupt>>>,
}

impl InterruptGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn pending_request(&self, session_id: &str) -> Option<InterruptRequest> {
        let map = self.pending.lock().await;
        map.get(session_id)
            .filter(|entry| !entry.responder.is_closed())
            .map(|entry| entry.request.clone())
    }

    pub async fn request(
        &self,
        session_id: impl Into<String>,
        req: InterruptRequest,
        cancel_token: &CancellationToken,
    ) -> Result<InterruptResponse, CoreError> {
        let session_id = session_id.into();
        if session_id.trim().is_empty() {
            return Err(CoreError::InvalidState(
                "interrupt session_id must not be empty".to_string(),
            ));
        }
        let interrupt_id = req.interrupt_id().to_string();
        if interrupt_id.trim().is_empty() {
            return Err(CoreError::InvalidState(
                "interrupt_id must not be empty".to_string(),
            ));
        }
        if cancel_token.is_cancelled() {
            return Err(CoreError::Cancelled);
        }

        let (tx, rx) = oneshot::channel();
        {
            let mut map = self.pending.lock().await;
            if let Some(existing) = map.get(&session_id) {
                if !existing.responder.is_closed() {
                    return Err(CoreError::InvalidState(format!(
                        "session \"{session_id}\" already has a pending interrupt \"{}\"",
                        existing.request.interrupt_id()
                    )));
                }
                map.remove(&session_id);
            }
            map.insert(
                session_id.clone(),
                PendingInterrupt {
                    request: req,
                    responder: tx,
                },
            );
        }

        let mut guard = PendingCleanupGuard {
            pending: Arc::clone(&self.pending),
            session_id: session_id.clone(),
            interrupt_id: interrupt_id.clone(),
            armed: true,
        };

        let result = tokio::select! {
            biased;
            _ = cancel_token.cancelled() => Err(CoreError::Cancelled),
            received = rx => received.map_err(|_| CoreError::Cancelled),
        };

        let mut map = self.pending.lock().await;
        if map
            .get(&session_id)
            .is_some_and(|entry| entry.request.interrupt_id() == interrupt_id)
        {
            map.remove(&session_id);
        }
        guard.disarm();

        result
    }

    pub async fn resolve(
        &self,
        session_id: &str,
        interrupt_id: &str,
        response: InterruptResponse,
    ) -> Result<(), CoreError> {
        let mut map = self.pending.lock().await;
        let Some(entry) = map.get(session_id) else {
            return Err(CoreError::InvalidState(format!(
                "no pending interrupt for session \"{session_id}\""
            )));
        };
        if entry.request.interrupt_id() != interrupt_id {
            return Err(CoreError::InvalidState(format!(
                "interrupt_id mismatch for session \"{session_id}\": expected \"{}\", got \"{interrupt_id}\"",
                entry.request.interrupt_id()
            )));
        }
        if !entry.request.matches_response(&response) {
            return Err(CoreError::InvalidState(format!(
                "interrupt response kind does not match pending request \"{interrupt_id}\""
            )));
        }
        let pending = map
            .remove(session_id)
            .expect("entry checked above under lock");
        pending
            .responder
            .send(response)
            .map_err(|_| CoreError::Cancelled)
    }

    pub async fn cancel_session(&self, session_id: &str) -> bool {
        let mut map = self.pending.lock().await;
        map.remove(session_id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::time::Duration;

    use super::*;
    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

    struct PassthroughFormat;

    impl Format for PassthroughFormat {
        fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
            Ok(Cow::Owned(types.clone()))
        }

        fn map_type(
            &'_ self,
            _types: &Types,
            dt: &DataType,
        ) -> Result<Cow<'_, DataType>, FormatError> {
            Ok(Cow::Owned(dt.clone()))
        }
    }

    fn sample_permission_request(interrupt_id: &str) -> InterruptRequest {
        InterruptRequest::PermissionApproval {
            interrupt_id: interrupt_id.to_string(),
            call_id: "call-1".to_string(),
            tool_name: "shell".to_string(),
            category: "shell".to_string(),
            summary: "Run cargo test".to_string(),
            detail: "cargo test --workspace".to_string(),
            allow_project_grant: false,
            suggested_shell_prefix: Some("cargo test".to_string()),
        }
    }

    #[test]
    fn interrupt_types_export_cleanly_with_specta_and_serde() {
        let types = Types::default()
            .register::<PlanQuestionPrompt>()
            .register::<PlanQuestionAnswer>()
            .register::<PermissionDecisionKind>()
            .register::<PlanReviewAction>()
            .register::<InterruptRequest>()
            .register::<InterruptResponse>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("export type InterruptRequest"));
        assert!(exported.contains("export type InterruptResponse"));
        assert!(exported.contains("export type PermissionDecisionKind"));
        assert!(exported.contains("export type PlanReviewAction"));

        let req = sample_permission_request("int-1");
        let serialized = serde_json::to_value(&req).unwrap();
        assert_eq!(serialized["kind"], "permission-approval");
        assert_eq!(serialized["interruptId"], "int-1");
        assert_eq!(serialized["allowProjectGrant"], false);
        assert_eq!(serialized["suggestedShellPrefix"], "cargo test");
        let roundtrip: InterruptRequest = serde_json::from_value(serialized).unwrap();
        assert_eq!(roundtrip, req);

        let resp = InterruptResponse::PermissionDecision {
            decision: PermissionDecisionKind::AllowPrefix,
            note: Some("tests are safe".to_string()),
            granted_prefix: Some("cargo test".to_string()),
        };
        let resp_json = serde_json::to_value(&resp).unwrap();
        assert_eq!(resp_json["kind"], "permission-decision");
        assert_eq!(resp_json["decision"], "allow-prefix");
        assert_eq!(resp_json["grantedPrefix"], "cargo test");
        let resp_roundtrip: InterruptResponse = serde_json::from_value(resp_json).unwrap();
        assert_eq!(resp_roundtrip, resp);
    }

    #[tokio::test]
    async fn resolves_pending_interrupt_and_clears_slot() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();

        let gate_req = gate.clone();
        let cancel_req = cancel.clone();
        let handle = tokio::spawn(async move {
            gate_req
                .request("sess-1", sample_permission_request("int-1"), &cancel_req)
                .await
        });

        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            gate.pending_request("sess-1")
                .await
                .map(|r| r.interrupt_id().to_string()),
            Some("int-1".to_string())
        );

        let expected = InterruptResponse::PermissionDecision {
            decision: PermissionDecisionKind::AllowOnce,
            note: None,
            granted_prefix: None,
        };
        gate.resolve("sess-1", "int-1", expected.clone())
            .await
            .unwrap();

        let received = handle.await.unwrap().unwrap();
        assert_eq!(received, expected);
        assert!(gate.pending_request("sess-1").await.is_none());
    }

    #[tokio::test]
    async fn enforces_per_session_mutual_exclusion_and_isolates_sessions() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();

        let gate_a = gate.clone();
        let cancel_a = cancel.clone();
        let first = tokio::spawn(async move {
            gate_a
                .request("sess-1", sample_permission_request("int-1"), &cancel_a)
                .await
        });

        tokio::time::sleep(Duration::from_millis(20)).await;

        let second_err = gate
            .request("sess-1", sample_permission_request("int-2"), &cancel)
            .await
            .unwrap_err();
        assert!(matches!(second_err, CoreError::InvalidState(_)));

        let gate_b = gate.clone();
        let cancel_b = cancel.clone();
        let other_session = tokio::spawn(async move {
            gate_b
                .request(
                    "sess-2",
                    InterruptRequest::AskUser {
                        interrupt_id: "int-b".to_string(),
                        question: "Continue?".to_string(),
                        options: vec!["Yes".to_string(), "No".to_string()],
                        allow_other: false,
                        multi_select: false,
                    },
                    &cancel_b,
                )
                .await
        });

        tokio::time::sleep(Duration::from_millis(20)).await;

        gate.resolve(
            "sess-2",
            "int-b",
            InterruptResponse::AskUserAnswer {
                selected: vec!["Yes".to_string()],
                other_text: None,
                cancelled: false,
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            other_session.await.unwrap().unwrap(),
            InterruptResponse::AskUserAnswer { .. }
        ));

        gate.resolve(
            "sess-1",
            "int-1",
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                note: Some("no".to_string()),
                granted_prefix: None,
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            first.await.unwrap().unwrap(),
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::Deny,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn rejects_mismatched_id_and_response_kind_without_dropping_slot() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();

        let gate_req = gate.clone();
        let cancel_req = cancel.clone();
        let handle = tokio::spawn(async move {
            gate_req
                .request("sess-1", sample_permission_request("int-1"), &cancel_req)
                .await
        });

        tokio::time::sleep(Duration::from_millis(20)).await;

        let bad_id = gate
            .resolve(
                "sess-1",
                "wrong-id",
                InterruptResponse::PermissionDecision {
                    decision: PermissionDecisionKind::AllowOnce,
                    note: None,
                    granted_prefix: None,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(bad_id, CoreError::InvalidState(_)));

        let bad_kind = gate
            .resolve(
                "sess-1",
                "int-1",
                InterruptResponse::AskUserAnswer {
                    selected: vec![],
                    other_text: None,
                    cancelled: false,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(bad_kind, CoreError::InvalidState(_)));

        gate.resolve(
            "sess-1",
            "int-1",
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                note: None,
                granted_prefix: None,
            },
        )
        .await
        .unwrap();
        assert!(handle.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn cleans_up_on_cancellation_token_drop_and_cancel_session() {
        let gate = InterruptGate::new();

        let cancel = CancellationToken::new();
        let gate_req = gate.clone();
        let cancel_req = cancel.clone();
        let handle = tokio::spawn(async move {
            gate_req
                .request("sess-1", sample_permission_request("int-1"), &cancel_req)
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        cancel.cancel();
        assert!(matches!(handle.await.unwrap(), Err(CoreError::Cancelled)));
        assert!(gate.pending_request("sess-1").await.is_none());

        let cancel2 = CancellationToken::new();
        let gate_req2 = gate.clone();
        let cancel_req2 = cancel2.clone();
        let handle2 = tokio::spawn(async move {
            gate_req2
                .request("sess-1", sample_permission_request("int-2"), &cancel_req2)
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(gate.cancel_session("sess-1").await);
        assert!(matches!(handle2.await.unwrap(), Err(CoreError::Cancelled)));
        assert!(gate.pending_request("sess-1").await.is_none());

        let cancel3 = CancellationToken::new();
        let gate_req3 = gate.clone();
        let cancel_req3 = cancel3.clone();
        let handle3 = tokio::spawn(async move {
            gate_req3
                .request("sess-1", sample_permission_request("int-3"), &cancel_req3)
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        handle3.abort();
        let _ = handle3.await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(gate.pending_request("sess-1").await.is_none());

        let cancel4 = CancellationToken::new();
        let gate_req4 = gate.clone();
        let cancel_req4 = cancel4.clone();
        let handle4 = tokio::spawn(async move {
            gate_req4
                .request("sess-1", sample_permission_request("int-4"), &cancel_req4)
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        gate.resolve(
            "sess-1",
            "int-4",
            InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                note: None,
                granted_prefix: None,
            },
        )
        .await
        .unwrap();
        assert!(handle4.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn resolves_browser_handoff_request_and_matches_response_kind() {
        let gate = InterruptGate::new();
        let cancel = CancellationToken::new();
        let req = InterruptRequest::BrowserHandoff {
            interrupt_id: "int-browser-1".to_string(),
            reason: BrowserHandoffReason::Login,
            title: "Sign in to PedidosYa".to_string(),
            instructions: "Complete sign in and click Done, continue.".to_string(),
            current_url: Some("https://www.pedidosya.com.ar/login".to_string()),
        };
        assert_eq!(req.interrupt_id(), "int-browser-1");
        let resp = InterruptResponse::BrowserHandoffDecision {
            action: BrowserHandoffAction::Continue,
            note: Some("Logged in".to_string()),
        };
        assert!(req.matches_response(&resp));
        assert!(
            !req.matches_response(&InterruptResponse::PermissionDecision {
                decision: PermissionDecisionKind::AllowOnce,
                note: None,
                granted_prefix: None,
            })
        );

        let gate_req = gate.clone();
        let cancel_req = cancel.clone();
        let handle =
            tokio::spawn(async move { gate_req.request("sess-b", req, &cancel_req).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        gate.resolve("sess-b", "int-browser-1", resp.clone())
            .await
            .unwrap();
        let received = handle.await.unwrap().unwrap();
        assert_eq!(received, resp);
    }
}
