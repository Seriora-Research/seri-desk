use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use super::{now_ms, Database};
use crate::error::StorageError;
use crate::models::{McpAppViewRecord, UpsertMcpAppViewInput};

fn map_row(row: &Row<'_>) -> rusqlite::Result<McpAppViewRecord> {
    Ok(McpAppViewRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        project_id: row.get(2)?,
        tool_call_id: row.get(3)?,
        source_kind: row.get(4)?,
        server_key: row.get(5)?,
        connector_id: row.get(6)?,
        account_id: row.get(7)?,
        tool_name: row.get(8)?,
        resource_uri: row.get(9)?,
        title: row.get(10)?,
        html_sha256: row.get(11)?,
        input_json: row.get(12)?,
        result_json: row.get(13)?,
        csp_json: row.get(14)?,
        permissions_json: row.get(15)?,
        prefers_border: row.get::<_, i64>(16)? != 0,
        is_error: row.get::<_, i64>(17)? != 0,
        created_at_ms: row.get(18)?,
    })
}

impl Database {
    pub fn upsert_mcp_app_view(
        &self,
        input: UpsertMcpAppViewInput,
    ) -> Result<McpAppViewRecord, StorageError> {
        let id = input
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let created_at_ms = now_ms();
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO mcp_app_views (
                id, session_id, project_id, tool_call_id, source_kind, server_key,
                connector_id, account_id, tool_name, resource_uri, title, html_sha256,
                input_json, result_json, csp_json, permissions_json,
                prefers_border, is_error, created_at_ms
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6,
                ?7, ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16,
                ?17, ?18, ?19
             )
             ON CONFLICT(session_id, tool_call_id) DO UPDATE SET
                html_sha256 = excluded.html_sha256,
                input_json = excluded.input_json,
                result_json = excluded.result_json,
                csp_json = excluded.csp_json,
                permissions_json = excluded.permissions_json,
                prefers_border = excluded.prefers_border,
                is_error = excluded.is_error",
            params![
                id,
                input.session_id,
                input.project_id,
                input.tool_call_id,
                input.source_kind,
                input.server_key,
                input.connector_id,
                input.account_id,
                input.tool_name,
                input.resource_uri,
                input.title,
                input.html_sha256,
                input.input_json,
                input.result_json,
                input.csp_json,
                input.permissions_json,
                if input.prefers_border { 1i64 } else { 0i64 },
                if input.is_error { 1i64 } else { 0i64 },
                created_at_ms,
            ],
        )?;
        let record = conn.query_row(
            "SELECT id, session_id, project_id, tool_call_id, source_kind, server_key,
                    connector_id, account_id, tool_name, resource_uri, title, html_sha256,
                    input_json, result_json, csp_json, permissions_json,
                    prefers_border, is_error, created_at_ms
             FROM mcp_app_views
             WHERE session_id = ?1 AND tool_call_id = ?2",
            params![input.session_id, input.tool_call_id],
            map_row,
        )?;
        Ok(record)
    }

    pub fn get_mcp_app_view(&self, id: &str) -> Result<Option<McpAppViewRecord>, StorageError> {
        let conn = self.read_lock()?;
        let row = conn
            .query_row(
                "SELECT id, session_id, project_id, tool_call_id, source_kind, server_key,
                        connector_id, account_id, tool_name, resource_uri, title, html_sha256,
                        input_json, result_json, csp_json, permissions_json,
                        prefers_border, is_error, created_at_ms
                 FROM mcp_app_views
                 WHERE id = ?1",
                params![id],
                map_row,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_mcp_app_views_for_session(
        &self,
        session_id: &str,
    ) -> Result<Vec<McpAppViewRecord>, StorageError> {
        let conn = self.read_lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, session_id, project_id, tool_call_id, source_kind, server_key,
                    connector_id, account_id, tool_name, resource_uri, title, html_sha256,
                    input_json, result_json, csp_json, permissions_json,
                    prefers_border, is_error, created_at_ms
             FROM mcp_app_views
             WHERE session_id = ?1
             ORDER BY created_at_ms ASC",
        )?;
        let rows = stmt
            .query_map(params![session_id], map_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}
