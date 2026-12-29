pub mod slack;
pub mod telegram;

use std::sync::Arc;

use crate::traits::Connector;

pub fn builtin_native_connectors() -> Vec<Arc<dyn Connector>> {
    vec![
        Arc::new(telegram::TelegramConnector::new()),
        Arc::new(slack::SlackConnector::new()),
    ]
}
