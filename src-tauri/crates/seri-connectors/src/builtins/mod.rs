pub mod discord;
pub mod google_workspace;
pub mod slack;
pub mod telegram;
pub mod whatsapp;

use std::sync::Arc;

use crate::traits::Connector;

pub fn builtin_native_connectors() -> Vec<Arc<dyn Connector>> {
    vec![
        Arc::new(telegram::TelegramConnector::new()),
        Arc::new(slack::SlackConnector::new()),
        Arc::new(discord::DiscordConnector::new()),
        Arc::new(whatsapp::WhatsAppConnector::new()),
        Arc::new(google_workspace::GoogleWorkspaceConnector::new()),
    ]
}
