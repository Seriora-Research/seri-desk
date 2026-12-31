use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_providers::{ChatMessage, ContentPart, ToolDefinition};

use crate::error::CoreError;

pub const TODO_TOOL_NAME: &str = "todo";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Done,
}

impl TodoStatus {
    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::InProgress => "in progress",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub id: String,
    pub content: String,
    pub status: TodoStatus,
}

#[derive(Debug, Deserialize)]
struct TodoArgsEnvelope {
    items: Vec<TodoItem>,
}

pub fn validate_todo_items(items: &[TodoItem]) -> Result<Vec<TodoItem>, CoreError> {
    let mut normalized = Vec::with_capacity(items.len());
    let mut seen_ids = HashSet::with_capacity(items.len());

    for (index, item) in items.iter().enumerate() {
        let id = item.id.trim();
        if id.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "todo item at index {index} has an empty id"
            )));
        }
        let content = item.content.trim();
        if content.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "todo item '{id}' has empty content"
            )));
        }
        if !seen_ids.insert(id.to_string()) {
            return Err(CoreError::InvalidState(format!(
                "duplicate todo item id '{id}'"
            )));
        }
        normalized.push(TodoItem {
            id: id.to_string(),
            content: content.to_string(),
            status: item.status,
        });
    }

    Ok(normalized)
}

pub fn todo_tool_definition() -> ToolDefinition {
    ToolDefinition {
        name: TODO_TOOL_NAME.to_string(),
        description: "Show a live checklist ONLY for complex multi-phase or multi-deliverable work (3+ substantial workstreams such as cross-file implementation + verification, refactors, or multi-stage workflows). Do NOT call `todo` for simple questions, single-goal read-only lookups, listing/summarizing items, or 1-2 step tasks — never invent synthetic fetch/inspect/summarize steps. When used, pass the full ordered list with stable ids, update only at real phase transitions, and mark all items 'done' when complete.".to_string(),
        parameters: json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "description": "Full replacement checklist in display order.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {
                                "type": "string",
                                "description": "Stable unique identifier for the checklist item."
                            },
                            "content": {
                                "type": "string",
                                "description": "Short actionable description of the task."
                            },
                            "status": {
                                "type": "string",
                                "enum": ["pending", "in_progress", "done"]
                            }
                        },
                        "required": ["id", "content", "status"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["items"],
            "additionalProperties": false
        }),
    }
}

pub fn execute_todo_tool(args: &Value) -> Result<Vec<TodoItem>, CoreError> {
    let raw_items = parse_raw_todo_items(args)?;
    validate_todo_items(&raw_items)
}

pub fn format_todo_tool_output(items: &[TodoItem]) -> String {
    serde_json::to_string(&json!({ "items": items }))
        .unwrap_or_else(|_| "{\"items\":[]}".to_string())
}

pub fn todo_list_from_messages(messages: &[ChatMessage]) -> Vec<TodoItem> {
    let mut todo_call_args: HashMap<&str, &Value> = HashMap::new();
    let mut current: Vec<TodoItem> = Vec::new();

    for message in messages {
        for part in &message.parts {
            match part {
                ContentPart::ToolCall {
                    id,
                    name,
                    arguments,
                } if name == TODO_TOOL_NAME => {
                    todo_call_args.insert(id.as_str(), arguments);
                }
                ContentPart::ToolResult {
                    tool_call_id,
                    content,
                    is_error,
                } if !*is_error => {
                    let Some(call_args) = todo_call_args.get(tool_call_id.as_str()) else {
                        continue;
                    };
                    if let Ok(parsed_json) = serde_json::from_str::<Value>(content) {
                        if let Ok(items) = execute_todo_tool(&parsed_json) {
                            current = items;
                            continue;
                        }
                    }
                    if let Ok(items) = execute_todo_tool(call_args) {
                        current = items;
                    }
                }
                _ => {}
            }
        }
    }

    current
}

pub fn format_todo_lines(items: &[TodoItem]) -> Vec<String> {
    items
        .iter()
        .enumerate()
        .map(|(i, item)| format!("{}. {} ({})", i + 1, item.content, item.status.as_label()))
        .collect()
}

pub fn format_open_todo_lines(items: &[TodoItem]) -> Vec<String> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.status != TodoStatus::Done)
        .map(|(i, item)| format!("{}. {} ({})", i + 1, item.content, item.status.as_label()))
        .collect()
}

fn parse_raw_todo_items(value: &Value) -> Result<Vec<TodoItem>, CoreError> {
    if value.is_array() {
        return serde_json::from_value::<Vec<TodoItem>>(value.clone())
            .map_err(|err| CoreError::InvalidState(format!("invalid todo items array: {err}")));
    }

    let envelope = serde_json::from_value::<TodoArgsEnvelope>(value.clone())
        .map_err(|err| CoreError::InvalidState(format!("invalid todo arguments: {err}")))?;
    Ok(envelope.items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_providers::MessageRole;

    fn item(id: &str, content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            id: id.to_string(),
            content: content.to_string(),
            status,
        }
    }

    #[test]
    fn validate_todo_items_normalizes_and_rejects_empty_or_duplicate_entries() {
        let valid = validate_todo_items(&[
            item(" t1 ", " Inspect storage ", TodoStatus::Done),
            item("t2", "Add tests", TodoStatus::InProgress),
        ])
        .unwrap();
        assert_eq!(
            valid,
            vec![
                item("t1", "Inspect storage", TodoStatus::Done),
                item("t2", "Add tests", TodoStatus::InProgress),
            ]
        );

        assert!(validate_todo_items(&[]).unwrap().is_empty());

        assert!(validate_todo_items(&[item("   ", "Task", TodoStatus::Pending)]).is_err());
        assert!(validate_todo_items(&[item("t1", "   ", TodoStatus::Pending)]).is_err());
        assert!(validate_todo_items(&[
            item("t1", "First", TodoStatus::Pending),
            item(" t1 ", "Duplicate", TodoStatus::Done),
        ])
        .is_err());
    }

    #[test]
    fn execute_todo_tool_parses_object_and_array_and_rejects_bad_status() {
        let obj_items = execute_todo_tool(&json!({
            "items": [
                { "id": "a", "content": "Read code", "status": "in_progress" },
                { "id": "b", "content": "Write tests", "status": "pending" }
            ]
        }))
        .unwrap();
        assert_eq!(obj_items.len(), 2);
        assert_eq!(obj_items[0].status, TodoStatus::InProgress);

        let arr_items = execute_todo_tool(&json!([
            { "id": "a", "content": "Read code", "status": "done" }
        ]))
        .unwrap();
        assert_eq!(arr_items, vec![item("a", "Read code", TodoStatus::Done)]);

        let bad_status = execute_todo_tool(&json!({
            "items": [{ "id": "a", "content": "Read code", "status": "blocked" }]
        }));
        assert!(bad_status.is_err());

        let missing_items = execute_todo_tool(&json!({ "wrong": [] }));
        assert!(missing_items.is_err());
    }

    #[test]
    fn todo_list_from_messages_reconstructs_latest_valid_checklist_and_ignores_unrelated_or_failed_calls(
    ) {
        let first_items = vec![
            item("1", "Inspect crates", TodoStatus::InProgress),
            item("2", "Implement feature", TodoStatus::Pending),
        ];
        let second_items = vec![
            item("1", "Inspect crates", TodoStatus::Done),
            item("2", "Implement feature", TodoStatus::InProgress),
        ];

        let messages = vec![
            ChatMessage {
                role: MessageRole::User,
                parts: vec![ContentPart::Text {
                    text: "Build plan mode".to_string(),
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![
                    ContentPart::ToolCall {
                        id: "call-1".to_string(),
                        name: TODO_TOOL_NAME.to_string(),
                        arguments: json!({ "items": first_items }),
                    },
                    ContentPart::ToolCall {
                        id: "call-other".to_string(),
                        name: "read_file".to_string(),
                        arguments: json!({ "path": "todos.json" }),
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![
                    ContentPart::ToolResult {
                        tool_call_id: "call-1".to_string(),
                        content: format_todo_tool_output(&first_items),
                        is_error: false,
                    },
                    ContentPart::ToolResult {
                        tool_call_id: "call-other".to_string(),
                        content: json!({
                            "items": [{ "id": "fake", "content": "Not a todo tool", "status": "done" }]
                        })
                        .to_string(),
                        is_error: false,
                    },
                ],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: "call-2".to_string(),
                    name: TODO_TOOL_NAME.to_string(),
                    arguments: json!({ "items": second_items }),
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "call-2".to_string(),
                    content: format_todo_tool_output(&second_items),
                    is_error: false,
                }],
            },
            ChatMessage {
                role: MessageRole::Assistant,
                parts: vec![ContentPart::ToolCall {
                    id: "call-3-err".to_string(),
                    name: TODO_TOOL_NAME.to_string(),
                    arguments: json!({ "items": [] }),
                }],
            },
            ChatMessage {
                role: MessageRole::Tool,
                parts: vec![ContentPart::ToolResult {
                    tool_call_id: "call-3-err".to_string(),
                    content: "duplicate todo item id".to_string(),
                    is_error: true,
                }],
            },
        ];

        let reconstructed = todo_list_from_messages(&messages);
        assert_eq!(reconstructed, second_items);
        assert_eq!(
            format_todo_lines(&reconstructed),
            vec![
                "1. Inspect crates (done)".to_string(),
                "2. Implement feature (in progress)".to_string(),
            ]
        );
        assert_eq!(
            format_open_todo_lines(&reconstructed),
            vec!["2. Implement feature (in progress)".to_string()]
        );

        let mut cleared_messages = messages;
        cleared_messages.push(ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![ContentPart::ToolCall {
                id: "call-4-clear".to_string(),
                name: TODO_TOOL_NAME.to_string(),
                arguments: json!({ "items": [] }),
            }],
        });
        cleared_messages.push(ChatMessage {
            role: MessageRole::Tool,
            parts: vec![ContentPart::ToolResult {
                tool_call_id: "call-4-clear".to_string(),
                content: format_todo_tool_output(&[]),
                is_error: false,
            }],
        });
        assert!(todo_list_from_messages(&cleared_messages).is_empty());
    }
}
