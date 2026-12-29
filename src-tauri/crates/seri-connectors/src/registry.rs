use std::collections::HashMap;
use std::sync::Arc;

use crate::builtins::builtin_native_connectors;
use crate::descriptor::ConnectorDescriptor;
use crate::presets::builtin_mcp_connectors;
use crate::traits::Connector;

#[derive(Clone, Default)]
pub struct ConnectorRegistry {
    ordered: Vec<Arc<dyn Connector>>,
    by_id: HashMap<String, Arc<dyn Connector>>,
}

impl ConnectorRegistry {
    pub fn with_builtins() -> Self {
        let mut registry = Self::default();
        for connector in builtin_native_connectors() {
            registry.register(connector);
        }
        for connector in builtin_mcp_connectors() {
            registry.register(connector);
        }
        registry
    }

    pub fn register(&mut self, connector: Arc<dyn Connector>) {
        let id = connector.descriptor().id.clone();
        if let Some(pos) = self.ordered.iter().position(|c| c.descriptor().id == id) {
            self.ordered[pos] = Arc::clone(&connector);
        } else {
            self.ordered.push(Arc::clone(&connector));
        }
        self.by_id.insert(id, connector);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Connector>> {
        self.by_id.get(id).cloned()
    }

    pub fn descriptors(&self) -> Vec<ConnectorDescriptor> {
        self.ordered
            .iter()
            .map(|c| c.descriptor().clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_registry_exposes_declarative_mcp_and_native_connectors_with_unique_ids() {
        let reg = ConnectorRegistry::with_builtins();
        let descs = reg.descriptors();
        assert!(descs.len() >= 15);
        for id in [
            "telegram",
            "slack",
            "discord",
            "whatsapp",
            "google-workspace",
            "linear",
            "notion",
            "github",
            "sentry",
            "vercel",
            "cloudflare",
            "supabase",
            "posthog",
            "figma",
            "atlassian",
        ] {
            assert!(reg.get(id).is_some(), "missing builtin connector '{id}'");
        }
        assert!(reg.get("telegram").unwrap().as_channel().is_some());
        assert!(reg.get("slack").unwrap().as_channel().is_some());
        assert!(reg.get("discord").unwrap().as_channel().is_some());
        assert!(reg.get("whatsapp").unwrap().as_channel().is_some());
        assert!(reg
            .get("telegram")
            .unwrap()
            .as_approval_renderer()
            .is_some());
        assert!(reg.get("slack").unwrap().as_approval_renderer().is_some());
        assert!(reg.get("discord").unwrap().as_approval_renderer().is_some());
        assert!(reg
            .get("whatsapp")
            .unwrap()
            .as_approval_renderer()
            .is_some());
        for desc in &descs {
            assert!(!desc.auth_modes.is_empty());
        }
    }
}
