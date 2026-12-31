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
        let expected_ids = [
            // Chat Bridges (4)
            "telegram",
            "slack",
            "discord",
            "whatsapp",
            // Productivity & Knowledge (22)
            "google-workspace",
            "linear",
            "notion",
            "atlassian",
            "asana",
            "clickup",
            "monday",
            "airtable",
            "todoist",
            "granola",
            "dropbox",
            "box",
            "pandadoc",
            "trello",
            "coda",
            "tally",
            "fireflies",
            "jotform",
            "read-ai",
            "basecamp",
            "bamboohr",
            "shortcut",
            // Finance & Billing (22)
            "stripe",
            "lapyme",
            "mercadopago",
            "wise",
            "paypal",
            "square",
            "holded",
            "paddle",
            "orb",
            "chartmogul",
            "baremetrics",
            "remote",
            "plaid",
            "mercury",
            "ramp",
            "expensify",
            "polar",
            "revenuecat",
            "mollie",
            "airwallex",
            "gusto",
            "deel",
            // Business, Sales & Support (19)
            "hubspot",
            "intercom",
            "zapier",
            "tiendanube",
            "calendly",
            "calcom",
            "klaviyo",
            "mailchimp",
            "attio",
            "clay",
            "helpscout",
            "brevo",
            "customerio",
            "ahrefs",
            "semrush",
            "make",
            "pipedrive",
            "close",
            "apollo",
            // Product & Design (14)
            "figma",
            "canva",
            "miro",
            "webflow",
            "framer",
            "elevenlabs",
            "mux",
            "productboard",
            "lucid",
            "whimsical",
            "wix",
            "contentful",
            "cloudinary",
            "dovetail",
            // Developer & Cloud (38)
            "github",
            "sentry",
            "vercel",
            "cloudflare",
            "supabase",
            "posthog",
            "neon",
            "netlify",
            "render",
            "gitlab",
            "datadog",
            "honeycomb",
            "railway",
            "clerk",
            "resend",
            "upstash",
            "grafana",
            "digitalocean",
            "prisma",
            "turso",
            "planetscale",
            "convex",
            "mongodb",
            "sanity",
            "amplitude",
            "mixpanel",
            "incidentio",
            "launchdarkly",
            "snyk",
            "axiom",
            "betterstack",
            "newrelic",
            "circleci",
            "buildkite",
            "algolia",
            "jam",
            "hex",
            "flyio",
            // Research & Docs (6)
            "context7",
            "firecrawl",
            "exa",
            "huggingface",
            "tavily",
            "deepwiki",
        ];
        assert_eq!(descs.len(), expected_ids.len());
        let unique: std::collections::HashSet<&str> = descs.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(unique.len(), descs.len(), "connector ids must be unique");
        for id in expected_ids {
            assert!(reg.get(id).is_some(), "missing builtin connector '{id}'");
        }
        assert_eq!(
            reg.get("lapyme").unwrap().descriptor().category,
            crate::descriptor::ConnectorCategory::Finance
        );
        assert_eq!(
            reg.get("stripe").unwrap().descriptor().category,
            crate::descriptor::ConnectorCategory::Finance
        );
        assert!(matches!(
            reg.get("deel")
                .unwrap()
                .descriptor()
                .auth_modes
                .first()
                .map(|m| &m.flow),
            Some(crate::descriptor::AuthFlowSpec::PublicMcp { .. })
        ));
        assert!(matches!(
            reg.get("deepwiki")
                .unwrap()
                .descriptor()
                .auth_modes
                .first()
                .map(|m| &m.flow),
            Some(crate::descriptor::AuthFlowSpec::PublicMcp { .. })
        ));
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
