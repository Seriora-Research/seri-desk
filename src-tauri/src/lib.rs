use std::sync::Arc;

use seri_storage::models::ScheduleRunStatus;
#[cfg(any(debug_assertions, test))]
use specta_typescript::Typescript;
use tauri::{Emitter, Manager};
use tauri_specta::{collect_commands, Builder};
use tokio::sync::Semaphore;

const MAX_CONCURRENT_ARTIFACT_READS: usize = 16;

pub mod acp;
pub mod acp_mcp_bridge;
pub mod arena;
pub mod automation;
pub mod automation_catalog;
pub mod chat;
pub mod commands;
pub mod connectors;
pub mod credentials;
pub mod daemon;
pub mod desktop;
pub mod diagnostics;
pub mod extensions;
pub mod mcp_apps;
pub mod mesh;
pub mod mode_runner;
pub mod os_watchers;
pub mod permissions;
pub mod persistent;
pub mod preview_tunnel;
pub mod recovery;
pub mod reflex;
pub mod remote;
pub mod settings;
pub mod ssh_tunnel;
pub mod state;
pub mod swarm;
pub mod sync;
pub mod terminal;
pub mod voice;
pub mod wakelock;

pub use commands::{app_info, AppInfo};

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            commands::app_info,
            commands::list_projects,
            commands::create_project,
            commands::update_project,
            commands::delete_project,
            commands::list_sessions,
            commands::create_session,
            commands::create_agent_session,
            commands::send_session_mail,
            commands::list_session_mail,
            commands::list_session_mail_activity,
            commands::update_session_agent_config,
            commands::get_session_worktree_status,
            commands::apply_session_worktree,
            commands::discard_session_worktree,
            commands::prune_orphan_worktrees,
            commands::delete_session,
            commands::load_session_transcript,
            commands::send_chat_message,
            commands::cancel_turn,
            commands::list_queued_messages,
            commands::enqueue_chat_message,
            commands::update_queued_message,
            commands::remove_queued_message,
            commands::pop_next_queued_message,
            commands::send_queued_message_early,
            commands::compact_session,
            commands::fork_session,
            commands::update_session_title,
            commands::update_session_route,
            commands::update_session_metadata,
            commands::mark_session_read,
            commands::mark_project_read,
            commands::mark_all_sessions_read,
            commands::reorder_sessions,
            commands::generate_session_title,
            commands::attach_session_image,
            commands::export_session_markdown,
            commands::search_messages,
            commands::list_provider_statuses,
            commands::list_credential_accounts,
            commands::add_api_key_account,
            commands::test_api_key_account,
            commands::rename_credential_account,
            commands::set_default_credential_account,
            commands::delete_credential_account,
            commands::list_local_endpoints,
            commands::create_local_endpoint,
            commands::update_local_endpoint,
            commands::delete_local_endpoint,
            commands::discover_local_endpoints,
            commands::upsert_local_model_override,
            commands::delete_local_model_override,
            commands::list_catalog_models,
            commands::get_model_visibility,
            commands::update_model_visibility,
            commands::get_permission_policy,
            commands::update_permission_policy,
            commands::reset_project_permission_policy,
            commands::get_session_permission_mode,
            commands::set_session_permission_mode,
            commands::resolve_interrupt,
            commands::list_checkpoints,
            commands::preview_restore_checkpoint,
            commands::restore_checkpoint,
            commands::undo_last_checkpoint,
            commands::undo_to_message,
            commands::open_path_in_os,
            commands::read_workspace_file_preview,
            commands::save_local_file_as,
            commands::list_session_plans,
            commands::decide_plan,
            commands::list_pending_reviews,
            commands::approve_review_proposal,
            commands::reject_review_proposal,
            commands::get_memory_contents,
            commands::save_memory_content,
            commands::get_archivist_config,
            commands::update_archivist_config,
            commands::list_memory_auto_writes,
            commands::undo_memory_auto_write,
            commands::consolidate_memory,
            commands::get_policy_overview,
            commands::save_policy_content,
            commands::rollback_policy_version,
            commands::preview_policy_evolve,
            commands::run_policy_evolve,
            commands::list_active_skills,
            commands::list_plugins,
            commands::install_plugin_from_folder,
            commands::install_plugin_from_github,
            commands::set_plugin_enabled,
            commands::uninstall_plugin,
            commands::list_mcp_servers,
            commands::list_session_mcp_app_views,
            commands::open_mcp_app_link,
            commands::call_mcp_app_tool,
            commands::update_mcp_app_model_context,
            commands::sanitize_mcp_app_message,
            commands::approve_mcp_stdio_server,
            commands::refresh_mcp_server_tools,
            commands::save_user_mcp_server,
            commands::set_user_mcp_server_enabled,
            commands::delete_user_mcp_server,
            commands::search_mcp_registry,
            commands::list_schedules,
            commands::create_schedule,
            commands::update_schedule,
            commands::delete_schedule,
            commands::pause_schedule,
            commands::resume_schedule,
            commands::run_schedule_now,
            commands::run_schedule_preview,
            commands::cancel_schedule_run,
            commands::promote_automation_session,
            commands::list_automation_capabilities,
            commands::draft_automation_from_prompt,
            commands::list_schedule_runs,
            commands::list_project_hooks,
            commands::approve_hooks_dir,
            commands::revoke_hooks_dir,
            commands::run_diagnostics,
            commands::run_storage_gc,
            commands::run_secret_scrub,
            commands::get_trajectory_config,
            commands::set_trajectory_config,
            commands::get_trajectory_stats,
            commands::export_trajectories_jsonl,
            commands::clear_trajectories,
            commands::get_desktop_preferences,
            commands::update_desktop_preferences,
            commands::check_for_updates,
            commands::install_available_update,
            commands::relaunch_app,
            commands::finish_startup,
            commands::get_web_search_config,
            commands::save_web_search_config,
            commands::get_subagent_role_routes,
            commands::save_subagent_role_routes,
            commands::list_external_runtimes,
            commands::refresh_external_runtime_models,
            commands::start_external_runtime_login,
            commands::add_external_runtime_account,
            commands::rename_external_runtime_account,
            commands::set_default_external_runtime_account,
            commands::remove_external_runtime_account,
            commands::set_external_runtime_binary_path,
            commands::test_custom_acp_agent,
            commands::add_custom_acp_agent,
            commands::remove_custom_acp_agent,
            commands::get_lsp_status,
            commands::update_lsp_config,
            commands::get_browser_runtime_status,
            commands::update_browser_config,
            commands::clear_browser_profile_data,
            commands::close_session_browser,
            commands::start_browser_screencast,
            commands::stop_browser_screencast,
            commands::browser_navigate_url,
            commands::browser_navigate_history,
            commands::browser_dispatch_input,
            commands::browser_resize_viewport,
            commands::compile_reflex_from_session,
            commands::list_reflexes,
            commands::save_reflex,
            commands::delete_reflex,
            commands::run_reflex,
            commands::cancel_reflex_run,
            commands::list_reflex_runs,
            commands::list_reflex_suggestions,
            commands::dismiss_reflex_suggestion,
            commands::apply_reflex_overlay,
            commands::discard_reflex_overlay,
            commands::list_execution_modes,
            commands::get_arena_defaults,
            commands::save_arena_defaults,
            commands::run_arena,
            commands::get_arena_run,
            commands::cancel_arena_run,
            commands::discard_arena_run,
            commands::apply_arena_lane,
            commands::graft_arena_lanes,
            commands::apply_arena_graft,
            commands::get_persistent_defaults,
            commands::save_persistent_defaults,
            commands::start_persistent_run,
            commands::resume_persistent_run,
            commands::pause_persistent_run,
            commands::steer_persistent_run,
            commands::cancel_persistent_run,
            commands::apply_persistent_run,
            commands::discard_persistent_run,
            commands::get_persistent_run_by_session,
            commands::get_swarm_defaults,
            commands::save_swarm_defaults,
            commands::run_swarm,
            commands::cancel_swarm_run,
            commands::cancel_swarm_worker,
            commands::send_swarm_message,
            commands::apply_swarm_run,
            commands::discard_swarm_run,
            commands::get_swarm_run_by_session,
            commands::get_recovery_state,
            commands::resume_recovery_task,
            commands::dismiss_recovery_task,
            commands::list_background_processes,
            commands::get_background_process_logs,
            commands::stop_background_process,
            commands::dismiss_background_process,
            commands::terminal_list_shells,
            commands::terminal_list,
            commands::terminal_create,
            commands::terminal_attach,
            commands::terminal_detach,
            commands::terminal_write_user,
            commands::terminal_resize,
            commands::terminal_ack,
            commands::terminal_take_control,
            commands::terminal_hand_back,
            commands::terminal_set_share,
            commands::terminal_signal,
            commands::terminal_close,
            commands::get_terminal_config,
            commands::update_terminal_config,
            commands::get_voice_config,
            commands::save_voice_config,
            commands::list_audio_input_devices,
            commands::get_voice_session_state,
            commands::start_voice_recording,
            commands::stop_voice_recording,
            commands::cancel_voice_recording,
            commands::download_voice_model,
            commands::cancel_voice_download,
            commands::delete_voice_model,
            commands::unload_voice_model,
            commands::list_connectors_overview,
            commands::start_connector_oauth,
            commands::connect_connector_secret,
            commands::import_connector_local,
            commands::cancel_connector_auth,
            commands::test_connector_account,
            commands::update_connector_account,
            commands::delete_connector_account,
            commands::upsert_connector_binding,
            commands::delete_connector_binding,
            commands::list_connector_tools,
            commands::start_connector_pairing,
            commands::list_pending_pairings,
            commands::confirm_connector_pairing,
            commands::attach_integration_thread,
            commands::update_integration_thread,
            commands::mark_integration_thread_read,
            commands::list_tree_blueprints,
            commands::save_tree_blueprint_from_session,
            commands::instantiate_tree_blueprint,
            commands::delete_tree_blueprint,
            commands::get_remote_host_status,
            commands::set_remote_host_enabled,
            commands::update_remote_host_config,
            commands::start_remote_pairing,
            commands::cancel_remote_pairing,
            commands::confirm_remote_pairing,
            commands::reject_remote_pairing,
            commands::rename_paired_device,
            commands::revoke_paired_device,
            commands::get_sync_status,
            commands::initialize_sync_vault,
            commands::join_sync_vault,
            commands::get_sync_recovery_code,
            commands::bind_project_local_roots,
            commands::claim_schedule_ownership,
            commands::claim_connector_ownership,
            commands::probe_sync_folder,
            commands::configure_sync_folder,
            commands::configure_sync_s3,
            commands::configure_sync_webdav,
            commands::configure_sync_google_drive,
            commands::cancel_sync_google_drive_auth,
            commands::disable_sync,
            commands::run_sync_now,
            commands::start_computer_pairing,
            commands::cancel_computer_pairing,
            commands::pair_with_computer,
            commands::list_trusted_p2p_peers,
            commands::remove_trusted_p2p_peer,
            commands::get_execution_environments,
            commands::refresh_mesh_capabilities,
            commands::update_session_execution_target,
            commands::fork_session_to_environment,
            commands::switch_local_git_branch,
            commands::mesh_fetch_project_file,
            commands::mesh_proxy_local_model,
            commands::list_ssh_hosts,
            commands::configure_ssh_host,
            commands::connect_ssh_host,
            commands::disconnect_ssh_host,
            commands::create_preview_tunnel,
            commands::list_preview_tunnels,
            commands::revoke_preview_tunnel,
            commands::peek_terminal_snapshot,
            commands::get_webauthn_status,
            commands::transcribe_remote_audio,
            commands::get_os_watcher_status,
            commands::send_wake_on_lan,
            commands::toggle_quick_overlay,
        ])
        .typ::<crate::reflex::ReflexRunEvent>()
        .typ::<seri_core::ModeProgressEvent>()
        .typ::<desktop::UpdateProgressEvent>()
        .typ::<recovery::RecoveryStateSnapshot>()
        .typ::<recovery::WakeLockChangedPayload>()
        .typ::<seri_terminal::TerminalMeta>()
        .typ::<seri_terminal::TerminalStreamEvent>()
        .typ::<seri_terminal::ShellProfile>()
        .typ::<seri_tools::TerminalToolConfig>()
        .typ::<seri_tools::BackgroundProcessSummary>()
        .typ::<seri_core::SessionQueueChangedPayload>()
        .typ::<seri_voice::VoiceSessionEvent>()
        .typ::<seri_voice::VoiceDownloadProgressEvent>()
        .typ::<seri_connectors::ConnectorStatusChangedEvent>()
        .typ::<seri_connectors::ConnectorAuthProgressEvent>()
        .typ::<seri_connectors::PairingChallengeView>()
        .typ::<seri_connectors::PendingPairingCandidate>()
        .typ::<seri_remote::RemoteHostStatus>()
        .typ::<seri_remote::RemotePairingChallenge>()
        .typ::<seri_remote::PendingRemoteDevice>()
        .typ::<seri_remote::RemoteHostConfig>()
        .typ::<seri_remote::UpdateRemoteConfigInput>()
        .typ::<seri_remote::RemoteBindMode>()
        .typ::<seri_sync::SyncStatusView>()
        .typ::<seri_sync::SyncTransportKind>()
        .typ::<seri_sync::InitSyncVaultResult>()
        .typ::<seri_sync::SyncRunReport>()
        .typ::<seri_sync::SyncFolderProbe>()
        .typ::<crate::sync::ConfigureSyncFolderInput>()
        .typ::<crate::sync::ConfigureSyncS3Input>()
        .typ::<crate::sync::ConfigureSyncWebDavInput>()
        .typ::<crate::sync::ConfigureSyncGoogleDriveInput>()
        .typ::<crate::sync::ConfigureSyncResult>()
        .typ::<seri_sync::ComputerPairingInvite>()
        .typ::<seri_sync::TrustedPeerRecord>()
        .typ::<seri_sync::NodeCapabilities>()
        .typ::<seri_sync::NodeProjectGitState>()
        .typ::<seri_sync::MeshOsKind>()
        .typ::<seri_sync::MeshNodeRole>()
        .typ::<seri_sync::MeshFetchedFile>()
        .typ::<seri_storage::models::WorkspaceIsolationMode>()
        .typ::<seri_storage::models::UpdateSessionExecutionTargetInput>()
        .typ::<mesh::ExecutionEnvironmentOption>()
        .typ::<mesh::ExecutionEnvironmentsView>()
        .typ::<mesh::ExecutionTargetUpdateOutcome>()
        .typ::<mesh::SwitchLocalGitBranchResult>()
        .typ::<mesh::MeshProxyLocalModelResponse>()
        .typ::<ssh_tunnel::SshHostOption>()
        .typ::<ssh_tunnel::ConfigureSshHostInput>()
        .typ::<ssh_tunnel::SshTunnelConnectionStatus>()
        .typ::<seri_remote::CreatePreviewTunnelInput>()
        .typ::<seri_remote::PreviewTunnelView>()
        .typ::<seri_remote::WebAuthnStatusView>()
        .typ::<preview_tunnel::TerminalPeekSnapshot>()
        .typ::<preview_tunnel::RemoteAudioTranscriptionView>()
        .typ::<seri_os::OsEventTriggerConfig>()
        .typ::<seri_os::OsEventPayload>()
        .typ::<seri_os::OsWatcherRuntimeStatus>()
        .typ::<seri_os::OsWatcherStatusEntry>()
        .typ::<seri_os::OsTriggerKind>()
        .typ::<seri_os::ProcessTriggerCondition>()
        .typ::<seri_os::PortTriggerCondition>()
        .typ::<seri_os::ResourceMetricKind>()
        .typ::<seri_os::WolResult>()
        .typ::<seri_storage::models::ScheduleTriggerKind>()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    #[cfg(debug_assertions)]
    {
        let bindings_path =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/bindings/tauri.ts");
        builder
            .export(Typescript::default(), bindings_path)
            .expect("failed to export TypeScript bindings");
    }

    let artifact_semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_ARTIFACT_READS));

    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        desktop::reveal_main_window(app);
                        let _ = app.emit(os_watchers::QUICK_OVERLAY_TOGGLE_EVENT, true);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                if window.label() == "main" {
                    let state = window.app_handle().state::<state::AppState>();
                    if desktop::should_hide_on_close_request(&state) {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        state
                            .quitting
                            .store(true, std::sync::atomic::Ordering::SeqCst);
                        state.scheduler_cancel.cancel();
                        state.trajectories.flush_blocking_if_outside_runtime();
                        let acp = state.acp.clone();
                        let lsp = state.lsp.clone();
                        let browser = state.browser.clone();
                        let terminals = state.terminals.clone();
                        let voice = state.voice.clone();
                        let remote = state.remote.clone();
                        let preview_tunnels = state.preview_tunnels.clone();
                        let os_watchers = state.os_watchers.clone();
                        let ssh_tunnels = state.ssh_tunnels.clone();
                        let state_for_sync_shutdown = state.inner().clone();
                        let connectors_sup = state.connectors_supervisor();
                        let screencast_tasks = state.browser_screencast_tasks.clone();
                        let trajectories = state.trajectories.clone();
                        if let Some(splash) = window.app_handle().get_webview_window("splash") {
                            let _ = splash.close();
                        }
                        tauri::async_runtime::spawn(async move {
                            for (_, handle) in screencast_tasks.lock().await.drain() {
                                handle.abort();
                            }
                            if let Some(sup) = connectors_sup {
                                sup.shutdown_all().await;
                            }
                            remote.stop_server().await;
                            preview_tunnels.shutdown_all().await;
                            os_watchers.shutdown_all().await;
                            ssh_tunnels.shutdown_all().await;
                            crate::sync::shutdown_p2p_node(&state_for_sync_shutdown).await;
                            voice.shutdown().await;
                            trajectories.shutdown().await;
                            acp.shutdown().await;
                            lsp.shutdown_all().await;
                            browser.shutdown_all().await;
                            terminals.shutdown_all().await;
                        });
                    }
                }
            }
            tauri::WindowEvent::Focused(true) if window.label() == "main" => {
                let app = window.app_handle().clone();
                let state = window
                    .app_handle()
                    .state::<state::AppState>()
                    .inner()
                    .clone();
                desktop::trigger_focus_background_update_check(&app, &state);
            }
            _ => {}
        })
        .register_asynchronous_uri_scheme_protocol(
            "seri-artifact",
            move |ctx, request, responder| {
                let app_handle = ctx.app_handle().clone();
                let uri = request.uri().to_string();
                let semaphore = Arc::clone(&artifact_semaphore);
                tauri::async_runtime::spawn(async move {
                    let response = match app_handle
                        .try_state::<state::AppState>()
                        .map(|s| s.inner().clone())
                    {
                        None => state::artifact_error_response(
                            tauri::http::StatusCode::SERVICE_UNAVAILABLE,
                            "application state unavailable",
                        ),
                        Some(app_state) => match semaphore.acquire_owned().await {
                            Err(_) => state::artifact_error_response(
                                tauri::http::StatusCode::SERVICE_UNAVAILABLE,
                                "artifact protocol unavailable",
                            ),
                            Ok(_permit) => match tokio::task::spawn_blocking(move || {
                                state::handle_artifact_request(&app_state, &uri)
                            })
                            .await
                            {
                                Ok(resp) => resp,
                                Err(_) => state::artifact_error_response(
                                    tauri::http::StatusCode::INTERNAL_SERVER_ERROR,
                                    "artifact worker failed",
                                ),
                            },
                        },
                    };
                    responder.respond(response);
                });
            },
        )
        .register_asynchronous_uri_scheme_protocol(
            "seri-mcp-app",
            move |ctx, request, responder| {
                let app_handle = ctx.app_handle().clone();
                let uri = request.uri().to_string();
                tauri::async_runtime::spawn(async move {
                    let response = match app_handle
                        .try_state::<state::AppState>()
                        .map(|s| s.inner().clone())
                    {
                        None => mcp_apps::mcp_app_error_response(
                            tauri::http::StatusCode::SERVICE_UNAVAILABLE,
                            "application state unavailable",
                        ),
                        Some(app_state) => match tokio::task::spawn_blocking(move || {
                            mcp_apps::handle_mcp_app_request(&app_state, &uri)
                        })
                        .await
                        {
                            Ok(resp) => resp,
                            Err(_) => mcp_apps::mcp_app_error_response(
                                tauri::http::StatusCode::INTERNAL_SERVER_ERROR,
                                "MCP App protocol worker failed",
                            ),
                        },
                    };
                    responder.respond(response);
                });
            },
        )
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            let data_dir = state::resolve_data_dir(app.handle())?;
            let app_state = state::AppState::init(data_dir).map_err(|err| err.to_string())?;
            let remote_bridge =
                remote::AppRemoteHostBridge::new(app_state.clone(), Some(app.handle().clone()));
            app_state.remote.set_bridge(remote_bridge);
            let event_handle = app.handle().clone();
            let remote_for_events = Arc::clone(&app_state.remote);
            app_state.set_ui_event_emitter(Arc::new(move |event_name, payload| {
                if remote::should_forward_event_to_remote(event_name) {
                    remote_for_events.broadcast_event(event_name, payload.clone());
                }
                let _ = event_handle.emit(event_name, payload);
            }));
            let desktop_prefs =
                desktop::get_desktop_preferences_impl(&app_state).unwrap_or_default();
            let scheduler_cancel = app_state.scheduler_cancel.clone();
            let sync_cancel = app_state.scheduler_cancel.clone();
            let sync_state = app_state.clone();
            let trajectories_bg = app_state.trajectories.clone();
            let recovery_state = app_state.clone();
            let recovery_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                trajectories_bg.ensure_background_writer();
                crate::sync::start_p2p_if_configured(&sync_state).await;
                crate::sync::spawn_sync_loop(sync_state, sync_cancel);
                if let Err(err) = recovery_state.remote.ensure_started_if_enabled().await {
                    eprintln!("[seri-remote] startup listener error: {err}");
                }
                recovery_state.reconcile_connectors().await;
                let _ = crate::os_watchers::reconcile_os_watchers_impl(&recovery_state).await;
                crate::recovery::run_startup_recovery(recovery_state, Some(recovery_app)).await;
            });
            let state_for_updates = app_state.clone();
            app.manage(app_state);
            desktop::register_updater_if_configured(app.handle())?;
            desktop::sync_system_tray(app.handle(), desktop_prefs.tray_enabled);
            desktop::sync_autostart(app.handle(), desktop_prefs.autostart_enabled);
            if let Err(err) = desktop::sync_quick_launcher_shortcut(
                app.handle(),
                desktop_prefs.quick_launcher_shortcut.as_deref(),
            ) {
                eprintln!("[seri-desktop] {err}");
            }
            automation::spawn_scheduler_loop(
                app.handle().clone(),
                scheduler_cancel,
                Arc::new(|handle, schedule, run| {
                    let app_state = handle.state::<state::AppState>();
                    let failed = !matches!(
                        run.status,
                        ScheduleRunStatus::Ok | ScheduleRunStatus::Skipped
                    );
                    if !failed
                        && !automation_catalog::should_send_desktop_notification(
                            schedule,
                            run.was_quiet,
                        )
                    {
                        return;
                    }
                    let (title, body) = match run.status {
                        ScheduleRunStatus::Ok => (
                            format!("Automation finished: {}", schedule.name),
                            run.summary
                                .clone()
                                .unwrap_or_else(|| "Completed successfully.".to_string()),
                        ),
                        ScheduleRunStatus::Skipped => return,
                        _ => (
                            format!("Automation needs attention: {}", schedule.name),
                            run.error
                                .clone()
                                .unwrap_or_else(|| "Run did not complete.".to_string()),
                        ),
                    };
                    desktop::notify_automation_event(handle, &app_state, &title, &body, failed);
                }),
            );
            builder.mount_events(app);
            desktop::spawn_startup_update_gate(app.handle().clone(), state_for_updates.clone());
            desktop::spawn_background_update_poller(app.handle().clone(), state_for_updates);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Seri");
}

#[cfg(test)]
mod perf_bench;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn normalize_newlines(content: &str) -> String {
        content.replace("\r\n", "\n")
    }

    #[test]
    fn app_info_returns_package_metadata() {
        let info = app_info();
        assert_eq!(info.name, "Seri");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.platform, std::env::consts::OS);
    }

    #[test]
    fn typescript_bindings_are_up_to_date() {
        let bindings_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/bindings/tauri.ts");
        let temp_path =
            std::env::temp_dir().join(format!("seri-desk-bindings-{}.ts", std::process::id()));

        specta_builder()
            .export(Typescript::default(), &temp_path)
            .expect("failed to export TypeScript bindings");

        let generated = normalize_newlines(
            &std::fs::read_to_string(&temp_path).expect("failed to read generated bindings"),
        );
        let _ = std::fs::remove_file(&temp_path);

        if std::env::var_os("UPDATE_BINDINGS").is_some()
            || std::env::var_os("REGENERATE_BINDINGS").is_some()
        {
            if let Some(parent) = bindings_path.parent() {
                std::fs::create_dir_all(parent).expect("failed to create bindings directory");
            }
            std::fs::write(&bindings_path, &generated).expect("failed to write bindings");
            return;
        }

        let committed = normalize_newlines(&std::fs::read_to_string(&bindings_path).expect(
            "src/bindings/tauri.ts is missing; run UPDATE_BINDINGS=1 cargo test to generate it",
        ));

        assert_eq!(
            committed, generated,
            "src/bindings/tauri.ts is out of date; run UPDATE_BINDINGS=1 cargo test to regenerate"
        );
    }
}
