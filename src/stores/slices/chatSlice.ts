import type { AttachedImageView, DoneReason, TokenUsage } from "../../bindings/tauri";
import {
  type ActiveStreamState,
  clampContextWindow,
  clampSpeedMode,
  effortToRequestParam,
  MAX_IMAGE_BYTES,
  readFileAsDataUrl,
  supportsFastMode,
} from "../../features/chat/chatModels";
import { formatError } from "../../lib/ipc";
import { deriveInitialSessionTitle } from "../../lib/sessionTitle";
import { createStreamBuffer } from "../../lib/streamBuffer";
import { type ChatSlice, type SliceCreator, setFlagInRecord } from "./types";

export const createChatSlice: SliceCreator<ChatSlice> = (ctx) => {
  const {
    client,
    liveStreamStore,
    set,
    get,
    foregroundCompletedAt,
    foregroundActiveSessions,
    inFlightCheckpoints,
    inFlightTranscripts,
    inFlightMail,
    disposeBackgroundStreamBuffer,
    cleanupSessionSideEffects,
    applyTranscriptLru,
    applyNonDeltaTurnEvent,
    upsertSessionInList,
    reconcileCachedSessionModel,
  } = ctx;

  return {
    async loadTranscript(sessionId) {
      const existing = inFlightTranscripts.get(sessionId);
      if (existing) {
        return existing;
      }
      const promise = client
        .loadSessionTranscript(sessionId)
        .then((transcript) => {
          const evicted: string[] = [];
          set((state) => {
            const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript);
            evicted.push(...evictedIds);
            return {
              ...patch,
              plansBySession: {
                ...(patch.plansBySession ?? state.plansBySession),
                [sessionId]: transcript.plans ?? [],
              },
              todosBySession: {
                ...(patch.todosBySession ?? state.todosBySession),
                [sessionId]: transcript.todos ?? [],
              },
              sessionPermissionModeBySession: {
                ...state.sessionPermissionModeBySession,
                [sessionId]: transcript.permissionMode ?? null,
              },
            };
          });
          for (const id of evicted) {
            cleanupSessionSideEffects(id);
          }
          upsertSessionInList(transcript.session);
          if (get().activeSessionId === sessionId) {
            reconcileCachedSessionModel(transcript.session);
          }
          return transcript;
        })
        .catch((err) => {
          set({ error: formatError(err) });
          return null;
        })
        .finally(() => {
          if (inFlightTranscripts.get(sessionId) === promise) {
            inFlightTranscripts.delete(sessionId);
          }
        });
      inFlightTranscripts.set(sessionId, promise);
      return promise;
    },

    async sendMessage(
      text,
      attachmentShas = [],
      optimisticAttachments = [],
      pendingFiles = [],
      options,
    ) {
      const trimmed = text.trim();
      if (trimmed.length === 0 && attachmentShas.length === 0 && pendingFiles.length === 0) {
        return;
      }

      const model = get().selectedModel;
      if (!model) {
        set({
          error:
            "No model route is configured. Add a provider, subscription, or local model in Settings.",
        });
        return;
      }

      let sessionId = options?.targetSessionId ?? get().activeSessionId;
      let createdLazily = false;
      const resolvedShas = [...attachmentShas];
      const resolvedOptimisticAttachments = [...optimisticAttachments];

      if (!sessionId) {
        const initialTitle = deriveInitialSessionTitle(
          trimmed,
          resolvedShas.length + pendingFiles.length,
        );
        const created = await get().createSession(initialTitle);
        if (!created) {
          return;
        }
        sessionId = created.id;
        createdLazily = true;
      }

      if (pendingFiles.length > 0) {
        for (const file of pendingFiles) {
          const attached = await get().attachImage(sessionId, file);
          if (attached && !resolvedShas.includes(attached.sha256)) {
            resolvedShas.push(attached.sha256);
            resolvedOptimisticAttachments.push(attached);
          }
        }
        if (trimmed.length === 0 && resolvedShas.length === 0) {
          return;
        }
      }

      if (liveStreamStore.getState().streamingBySession[sessionId]?.turnActive) {
        return;
      }

      const existingTranscript = get().transcriptsBySession[sessionId];
      const prevMaxSeq =
        existingTranscript?.messages[existingTranscript.messages.length - 1]?.seq ?? 0;
      const isFirstMessageInSession = createdLazily || prevMaxSeq === 0;

      liveStreamStore.getState().startSessionStream(sessionId, {
        optimisticUserText: trimmed,
        optimisticAttachments: resolvedOptimisticAttachments,
      });

      set((state) => ({
        error: null,
        pendingInterruptBySession: {
          ...state.pendingInterruptBySession,
          [sessionId]: null,
        },
        subagentsBySession: {
          ...state.subagentsBySession,
          [sessionId]: [],
        },
        activeStreamingSessionIds: setFlagInRecord(
          state.activeStreamingSessionIds,
          sessionId,
          true,
        ),
        queuePausedBySession: setFlagInRecord(state.queuePausedBySession, sessionId, false),
        ...(state.streamErrorBySession[sessionId]
          ? {
              streamErrorBySession: {
                ...state.streamErrorBySession,
                [sessionId]: null,
              },
            }
          : {}),
      }));

      let accumulatedReasoning = "";
      let lastUsage: TokenUsage | null = null;
      let lastCost: ActiveStreamState["lastCost"] = null;
      let servedProvider: string | null = null;
      let latencyMs: number | null = null;
      let doneReason: DoneReason | null = null;

      const streamBuffer = createStreamBuffer(({ text: textChunk, reasoning: reasoningChunk }) => {
        liveStreamStore.getState().appendStreamChunk(sessionId, textChunk, reasoningChunk);
      });

      foregroundActiveSessions.add(sessionId);
      disposeBackgroundStreamBuffer(sessionId);

      try {
        const effortParam = effortToRequestParam(model.reasoning, get().selectedEffort);
        const contextWindowParam =
          model.contextTiers.length > 1
            ? clampContextWindow(model, get().selectedContextWindow)
            : null;
        const speedModeParam = supportsFastMode(model)
          ? clampSpeedMode(model, get().selectedSpeedMode)
          : null;
        const transcript = await client.sendChatMessage(
          {
            sessionId,
            text: trimmed,
            attachmentShas: resolvedShas,
            providerId: model.providerId,
            modelId: model.modelId,
            credentialKind: model.credentialKind,
            credentialId: model.credentialId ?? null,
            reasoningEffort: effortParam,
            maxDurationSecs: null,
            planMode: get().planMode,
            contextWindow: contextWindowParam,
            speedMode: speedModeParam,
          },
          (event) => {
            if (event.type === "text-delta") {
              streamBuffer.pushText(event.text);
              return;
            }
            if (event.type === "reasoning-delta") {
              accumulatedReasoning += event.text;
              streamBuffer.pushReasoning(event.text);
              return;
            }

            streamBuffer.flush();

            if (event.type === "usage") {
              lastUsage = event.usage;
              lastCost = {
                amountUsd: event.cost.amountUsd ?? null,
                status: event.cost.status,
                source: event.cost.source,
              };
              servedProvider = event.servedProvider;
              latencyMs = event.latencyMs;
            } else if (event.type === "done") {
              lastUsage = event.totalUsage;
              lastCost = {
                amountUsd: event.totalCost.amountUsd ?? null,
                status: event.totalCost.status,
                source: event.totalCost.source,
              };
              doneReason = event.reason;
            }

            applyNonDeltaTurnEvent(sessionId, event);
          },
        );

        streamBuffer.flush();
        streamBuffer.dispose();
        foregroundActiveSessions.delete(sessionId);
        foregroundCompletedAt.set(sessionId, Date.now());

        const assistantMsg = [...transcript.messages]
          .reverse()
          .find((msg) => msg.role === "assistant" && msg.seq > prevMaxSeq);

        // Atomically clear ephemeral live buffers BEFORE committing the persisted transcript
        // so the live bubble and committed assistant message never render simultaneously.
        liveStreamStore.getState().clearSessionLiveState(sessionId);

        const evictedAfterSend: string[] = [];
        set((state) => {
          const { patch, evictedIds } = applyTranscriptLru(state, sessionId, transcript);
          evictedAfterSend.push(...evictedIds);
          const baseTurnMeta = patch.turnMetaBySession ?? state.turnMetaBySession;
          const existingSessionMeta = baseTurnMeta[sessionId] ?? {};
          const nextTurnMeta = assistantMsg
            ? {
                ...baseTurnMeta,
                [sessionId]: {
                  ...existingSessionMeta,
                  [assistantMsg.seq]: {
                    modelId: model.modelId,
                    modelDisplayName: model.displayName,
                    providerId: model.providerId,
                    credentialKind: model.credentialKind,
                    credentialId: model.credentialId,
                    accountLabel: model.accountLabel,
                    servedProvider,
                    usage: lastUsage,
                    cost: lastCost,
                    latencyMs,
                    reasoning: accumulatedReasoning,
                    doneReason,
                  },
                },
              }
            : baseTurnMeta;

          const basePlans = patch.plansBySession ?? state.plansBySession;
          const baseTodos = patch.todosBySession ?? state.todosBySession;
          const baseInterrupts = patch.pendingInterruptBySession ?? state.pendingInterruptBySession;
          const baseStreamErrors = patch.streamErrorBySession ?? state.streamErrorBySession;

          return {
            ...patch,
            plansBySession: {
              ...basePlans,
              [sessionId]: transcript.plans ?? basePlans[sessionId] ?? [],
            },
            todosBySession: {
              ...baseTodos,
              [sessionId]: transcript.todos ?? baseTodos[sessionId] ?? [],
            },
            sessionPermissionModeBySession: {
              ...state.sessionPermissionModeBySession,
              [sessionId]: transcript.permissionMode ?? null,
            },
            turnMetaBySession: nextTurnMeta,
            pendingInterruptBySession: {
              ...baseInterrupts,
              [sessionId]: null,
            },
            activeStreamingSessionIds: setFlagInRecord(
              state.activeStreamingSessionIds,
              sessionId,
              false,
            ),
            ...(baseStreamErrors[sessionId]
              ? {
                  streamErrorBySession: {
                    ...baseStreamErrors,
                    [sessionId]: null,
                  },
                }
              : {}),
          };
        });
        for (const id of evictedAfterSend) {
          cleanupSessionSideEffects(id);
        }
        upsertSessionInList(transcript.session);
        void get().loadCheckpoints(sessionId);
        if (!(transcript.session.projectId in get().projectPermissionPolicyByProject)) {
          void get().loadPermissionPolicy(transcript.session.projectId);
        }

        if (isFirstMessageInSession && doneReason !== "cancelled" && doneReason !== "aborted") {
          const expectedTitle = transcript.session.title;
          void client
            .generateSessionTitle({
              sessionId,
              providerId: model.providerId,
              modelId: model.modelId,
              credentialKind: model.credentialKind,
              credentialId: model.credentialId ?? null,
              expectedCurrentTitle: expectedTitle,
            })
            .then((updated) => {
              if (updated.title !== expectedTitle) {
                upsertSessionInList(updated);
                set((state) => {
                  const existing = state.transcriptsBySession[sessionId];
                  if (!existing) return {};
                  return {
                    transcriptsBySession: {
                      ...state.transcriptsBySession,
                      [sessionId]: {
                        ...existing,
                        session: updated,
                      },
                    },
                  };
                });
              }
            })
            .catch(() => {
              // Keep the heuristic title derived from the first message.
            });
        }
        const remainingQueued = get().queuedMessagesBySession[sessionId] ?? [];
        const cleanFinish = doneReason === null || doneReason === "no-tool-call";
        if (cleanFinish && remainingQueued.length > 0 && !get().queuePausedBySession[sessionId]) {
          void get().drainNextQueuedMessage(sessionId);
        } else if (!cleanFinish && remainingQueued.length > 0) {
          set((state) => ({
            queuePausedBySession: setFlagInRecord(state.queuePausedBySession, sessionId, true),
          }));
        }
      } catch (err) {
        streamBuffer.flush();
        streamBuffer.dispose();
        foregroundActiveSessions.delete(sessionId);
        foregroundCompletedAt.set(sessionId, Date.now());
        const message = formatError(err);
        liveStreamStore.getState().clearSessionLiveState(sessionId, {
          preserveErrorMessage: message,
        });
        set((state) => ({
          error: message,
          pendingInterruptBySession: {
            ...state.pendingInterruptBySession,
            [sessionId]: null,
          },
          activeStreamingSessionIds: setFlagInRecord(
            state.activeStreamingSessionIds,
            sessionId,
            false,
          ),
          queuePausedBySession:
            (state.queuedMessagesBySession[sessionId]?.length ?? 0) > 0
              ? setFlagInRecord(state.queuePausedBySession, sessionId, true)
              : state.queuePausedBySession,
          streamErrorBySession: {
            ...state.streamErrorBySession,
            [sessionId]: message,
          },
        }));
        await Promise.all([get().loadTranscript(sessionId), get().loadCheckpoints(sessionId)]);
      }
    },

    async loadQueuedMessages(sessionId) {
      try {
        const items = await client.listQueuedMessages(sessionId);
        set((state) => ({
          queuedMessagesBySession: {
            ...state.queuedMessagesBySession,
            [sessionId]: items,
          },
          ...(items.length === 0 && state.queuePausedBySession[sessionId]
            ? {
                queuePausedBySession: setFlagInRecord(state.queuePausedBySession, sessionId, false),
              }
            : {}),
        }));
        return items;
      } catch {
        return get().queuedMessagesBySession[sessionId] ?? [];
      }
    },

    async enqueueMessage(
      text,
      attachmentShas = [],
      _optimisticAttachments = [],
      pendingFiles = [],
      explicitSessionId,
    ) {
      const trimmed = text.trim();
      if (trimmed.length === 0 && attachmentShas.length === 0 && pendingFiles.length === 0) {
        return null;
      }
      const sessionId = explicitSessionId ?? get().activeSessionId;
      if (!sessionId) {
        return null;
      }

      const resolvedShas = [...attachmentShas];
      if (pendingFiles.length > 0) {
        for (const file of pendingFiles) {
          const attached = await get().attachImage(sessionId, file);
          if (attached && !resolvedShas.includes(attached.sha256)) {
            resolvedShas.push(attached.sha256);
          }
        }
      }
      if (trimmed.length === 0 && resolvedShas.length === 0) {
        return null;
      }

      try {
        const queued = await client.enqueueChatMessage({
          sessionId,
          text: trimmed,
          attachmentShas: resolvedShas,
        });
        set((state) => {
          const existing = state.queuedMessagesBySession[sessionId] ?? [];
          const nextItems = existing.some((item) => item.id === queued.id)
            ? existing.map((item) => (item.id === queued.id ? queued : item))
            : [...existing, queued];
          const nextPersistent = state.persistentRunsBySession[sessionId];
          const persistentPatch =
            nextPersistent && state.activeModeRunningIds.persistent[sessionId]
              ? {
                  persistentRunsBySession: {
                    ...state.persistentRunsBySession,
                    [sessionId]: {
                      ...nextPersistent,
                      pendingSteerNote:
                        nextItems
                          .filter((m) => m.status === "queued" && m.text.trim().length > 0)
                          .map((m) => m.text)
                          .join("\n\n") || null,
                    },
                  },
                }
              : {};
          return {
            error: null,
            queuedMessagesBySession: {
              ...state.queuedMessagesBySession,
              [sessionId]: nextItems,
            },
            queuePausedBySession: setFlagInRecord(state.queuePausedBySession, sessionId, false),
            ...persistentPatch,
          };
        });
        return queued;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async updateQueuedMessage(sessionId, messageId, text) {
      try {
        const updated = await client.updateQueuedMessage(sessionId, messageId, text);
        set((state) => {
          const existing = state.queuedMessagesBySession[sessionId] ?? [];
          const nextItems = existing.map((item) => (item.id === updated.id ? updated : item));
          const nextPersistent = state.persistentRunsBySession[sessionId];
          const persistentPatch =
            nextPersistent && state.activeModeRunningIds.persistent[sessionId]
              ? {
                  persistentRunsBySession: {
                    ...state.persistentRunsBySession,
                    [sessionId]: {
                      ...nextPersistent,
                      pendingSteerNote:
                        nextItems
                          .filter((m) => m.status === "queued" && m.text.trim().length > 0)
                          .map((m) => m.text)
                          .join("\n\n") || null,
                    },
                  },
                }
              : {};
          return {
            error: null,
            queuedMessagesBySession: {
              ...state.queuedMessagesBySession,
              [sessionId]: nextItems,
            },
            ...persistentPatch,
          };
        });
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async removeQueuedMessage(sessionId, messageId) {
      try {
        const removed = await client.removeQueuedMessage(sessionId, messageId);
        set((state) => {
          const existing = state.queuedMessagesBySession[sessionId] ?? [];
          const nextItems = existing.filter((item) => item.id !== messageId);
          const nextPersistent = state.persistentRunsBySession[sessionId];
          const persistentPatch =
            nextPersistent && state.activeModeRunningIds.persistent[sessionId]
              ? {
                  persistentRunsBySession: {
                    ...state.persistentRunsBySession,
                    [sessionId]: {
                      ...nextPersistent,
                      pendingSteerNote:
                        nextItems
                          .filter((m) => m.status === "queued" && m.text.trim().length > 0)
                          .map((m) => m.text)
                          .join("\n\n") || null,
                    },
                  },
                }
              : {};
          return {
            queuedMessagesBySession: {
              ...state.queuedMessagesBySession,
              [sessionId]: nextItems,
            },
            ...(nextItems.length === 0
              ? {
                  queuePausedBySession: setFlagInRecord(
                    state.queuePausedBySession,
                    sessionId,
                    false,
                  ),
                }
              : {}),
            ...persistentPatch,
          };
        });
        return removed;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    async sendQueuedMessageEarly(sessionId, messageId) {
      try {
        const result = await client.sendQueuedMessageEarly(sessionId, messageId);
        set((state) => {
          const nextPersistent = state.persistentRunsBySession[sessionId];
          const persistentPatch =
            nextPersistent && state.activeModeRunningIds.persistent[sessionId]
              ? {
                  persistentRunsBySession: {
                    ...state.persistentRunsBySession,
                    [sessionId]: {
                      ...nextPersistent,
                      pendingSteerNote:
                        result.queue
                          .filter((m) => m.status === "queued" && m.text.trim().length > 0)
                          .map((m) => m.text)
                          .join("\n\n") || null,
                    },
                  },
                }
              : {};
          return {
            error: null,
            queuedMessagesBySession: {
              ...state.queuedMessagesBySession,
              [sessionId]: result.queue,
            },
            ...(result.queue.length === 0
              ? {
                  queuePausedBySession: setFlagInRecord(
                    state.queuePausedBySession,
                    sessionId,
                    false,
                  ),
                }
              : {}),
            ...persistentPatch,
          };
        });

        if (result.outcome === "ready-for-immediate-turn" && result.message) {
          const msg = result.message;
          if (get().activeModeRunningIds.swarm[sessionId]) {
            const mention = /^@([a-zA-Z0-9_-]+)\s+([\s\S]+)$/.exec(msg.text.trim());
            const targetHandle = mention?.[1] ? mention[1] : "all";
            const body = mention?.[2] ? mention[2].trim() : msg.text.trim();
            void get().sendSwarmMessage(targetHandle, body, sessionId);
            return result;
          }
          const attachments: AttachedImageView[] = msg.attachments.map((att) => ({
            artifactId: att.sha256,
            sha256: att.sha256,
            mime: att.mime,
            url: att.url,
            bytes: att.bytes,
          }));
          void get().sendMessage(
            msg.text,
            attachments.map((a) => a.sha256),
            attachments,
            [],
            { targetSessionId: sessionId },
          );
        } else if (
          result.outcome === "injected-mid-turn" &&
          get().activeModeRunningIds.swarm[sessionId]
        ) {
          void get().loadSwarmRunForSession(sessionId);
        }
        return result;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    handleSessionQueueChanged(payload) {
      set((state) => {
        const nextPersistent = state.persistentRunsBySession[payload.sessionId];
        const persistentPatch =
          nextPersistent && state.activeModeRunningIds.persistent[payload.sessionId]
            ? {
                persistentRunsBySession: {
                  ...state.persistentRunsBySession,
                  [payload.sessionId]: {
                    ...nextPersistent,
                    pendingSteerNote:
                      payload.items
                        .filter((m) => m.status === "queued" && m.text.trim().length > 0)
                        .map((m) => m.text)
                        .join("\n\n") || null,
                  },
                },
              }
            : {};
        return {
          queuedMessagesBySession: {
            ...state.queuedMessagesBySession,
            [payload.sessionId]: payload.items,
          },
          ...(payload.items.length === 0 && state.queuePausedBySession[payload.sessionId]
            ? {
                queuePausedBySession: setFlagInRecord(
                  state.queuePausedBySession,
                  payload.sessionId,
                  false,
                ),
              }
            : {}),
          ...persistentPatch,
        };
      });
    },

    async drainNextQueuedMessage(sessionId) {
      const state = get();
      if (state.queuePausedBySession[sessionId]) {
        return;
      }
      if (
        liveStreamStore.getState().streamingBySession[sessionId]?.turnActive ||
        state.activeStreamingSessionIds[sessionId] ||
        state.activeModeRunningIds.arena[sessionId] ||
        state.activeModeRunningIds.persistent[sessionId] ||
        state.activeModeRunningIds.swarm[sessionId] ||
        state.pendingInterruptBySession[sessionId]
      ) {
        return;
      }
      const next = await client.popNextQueuedMessage(sessionId).catch(() => null);
      if (!next) {
        return;
      }
      set((prev) => ({
        queuedMessagesBySession: {
          ...prev.queuedMessagesBySession,
          [sessionId]: (prev.queuedMessagesBySession[sessionId] ?? []).filter(
            (item) => item.id !== next.id,
          ),
        },
      }));
      const attachments: AttachedImageView[] = next.attachments.map((att) => ({
        artifactId: att.sha256,
        sha256: att.sha256,
        mime: att.mime,
        url: att.url,
        bytes: att.bytes,
      }));
      await get().sendMessage(
        next.text,
        attachments.map((a) => a.sha256),
        attachments,
        [],
        { targetSessionId: sessionId },
      );
    },

    async cancelActiveTurn(sessionId) {
      const targetId = sessionId ?? get().activeSessionId;
      if (!targetId) {
        return;
      }
      if ((get().queuedMessagesBySession[targetId]?.length ?? 0) > 0) {
        set((state) => ({
          queuePausedBySession: setFlagInRecord(state.queuePausedBySession, targetId, true),
        }));
      }
      try {
        await client.cancelTurn(targetId);
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async compactActiveSession(instructions = null) {
      const sessionId = get().activeSessionId;
      if (!sessionId) {
        return null;
      }
      set((state) => ({
        error: null,
        compactingBySession: { ...state.compactingBySession, [sessionId]: true },
      }));
      try {
        const outcome = await client.compactSession(sessionId, instructions ?? null);
        await get().loadTranscript(sessionId);
        set((state) => ({
          compactingBySession: { ...state.compactingBySession, [sessionId]: false },
        }));
        return outcome;
      } catch (err) {
        set((state) => ({
          error: formatError(err),
          compactingBySession: { ...state.compactingBySession, [sessionId]: false },
        }));
        return null;
      }
    },

    async forkFromMessage(sessionId, upToSeq, reRunWithModel = null) {
      set({ error: null });
      try {
        const sourceTranscript =
          get().transcriptsBySession[sessionId] ?? (await get().loadTranscript(sessionId));
        const targetMsg = sourceTranscript?.messages.find((msg) => msg.seq === upToSeq);

        const forkSeq = reRunWithModel ? Math.max(0, upToSeq - 1) : upToSeq;
        const child = await client.forkSession(sessionId, forkSeq, null);
        upsertSessionInList(child);
        set({ activeProjectId: child.projectId, activeSessionId: child.id });
        await get().loadTranscript(child.id);

        if (reRunWithModel && targetMsg) {
          get().setSelectedModel(reRunWithModel);
          const promptText = targetMsg.parts
            .filter((p): p is { type: "text"; text: string } => p.type === "text")
            .map((p) => p.text)
            .join("\n")
            .trim();
          const attachmentShas = targetMsg.parts
            .filter(
              (
                p,
              ): p is {
                type: "artifactImage";
                sha256: string;
                mime: string;
                url: string;
                bytes: number;
              } => p.type === "artifactImage",
            )
            .map((p) => p.sha256);
          if (promptText.length > 0 || attachmentShas.length > 0) {
            void get().sendMessage(promptText, attachmentShas);
          }
        }

        return child;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async attachImage(sessionId, file) {
      if (file.size > MAX_IMAGE_BYTES) {
        set({ error: "Image exceeds the 4 MiB attachment limit." });
        return null;
      }
      set({ error: null });
      try {
        const dataUrl = await readFileAsDataUrl(file);
        return await client.attachSessionImage(sessionId, dataUrl);
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async exportMarkdown(sessionId) {
      set({ error: null });
      try {
        return await client.exportSessionMarkdown(sessionId);
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async resolveInterrupt(sessionId, interruptId, response) {
      set({ error: null });
      try {
        await client.resolveInterrupt(sessionId, interruptId, response);
        set((state) => {
          const current = state.pendingInterruptBySession[sessionId];
          if (current && current.interruptId !== interruptId) {
            return {};
          }
          return {
            pendingInterruptBySession: {
              ...state.pendingInterruptBySession,
              [sessionId]: null,
            },
          };
        });
      } catch (err) {
        set({ error: formatError(err) });
        throw err;
      }
    },

    async loadCheckpoints(sessionId) {
      const existing = inFlightCheckpoints.get(sessionId);
      if (existing) {
        return existing;
      }
      const promise = client
        .listCheckpoints(sessionId)
        .then((checkpoints) => {
          set((state) => ({
            checkpointsBySession: {
              ...state.checkpointsBySession,
              [sessionId]: checkpoints,
            },
          }));
          return checkpoints;
        })
        .catch(() => get().checkpointsBySession[sessionId] ?? [])
        .finally(() => {
          if (inFlightCheckpoints.get(sessionId) === promise) {
            inFlightCheckpoints.delete(sessionId);
          }
        });
      inFlightCheckpoints.set(sessionId, promise);
      return promise;
    },

    async previewRestore(sessionId, checkpointId) {
      set({ error: null });
      return client.previewRestoreCheckpoint(sessionId, checkpointId);
    },

    async restoreCheckpoint(sessionId, checkpointId) {
      set({ error: null });
      const outcome = await client.restoreCheckpoint(sessionId, checkpointId);
      await get().loadCheckpoints(sessionId);
      return outcome;
    },

    async undoLastCheckpoint(sessionId) {
      set({ error: null });
      const outcome = await client.undoLastCheckpoint(sessionId);
      await get().loadCheckpoints(sessionId);
      return outcome;
    },

    async undoToMessage(sessionId, messageSeq) {
      set({ error: null });
      try {
        const outcome = await client.undoToMessage(sessionId, messageSeq);
        const evictedAfterUndo: string[] = [];
        set((state) => {
          const { patch, evictedIds } = applyTranscriptLru(state, sessionId, outcome.transcript);
          evictedAfterUndo.push(...evictedIds);
          return {
            ...patch,
            plansBySession: {
              ...(patch.plansBySession ?? state.plansBySession),
              [sessionId]: outcome.transcript.plans ?? [],
            },
            todosBySession: {
              ...(patch.todosBySession ?? state.todosBySession),
              [sessionId]: outcome.transcript.todos ?? [],
            },
            composerDraftRequest: {
              sessionId,
              text: outcome.restoredPrompt,
              nonce: Date.now(),
            },
          };
        });
        for (const id of evictedAfterUndo) {
          cleanupSessionSideEffects(id);
        }
        upsertSessionInList(outcome.transcript.session);
        await get().loadCheckpoints(sessionId);
        return outcome;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    clearComposerDraftRequest() {
      set({ composerDraftRequest: null });
    },

    setPlanMode(enabled) {
      set({ planMode: enabled });
    },

    togglePlanMode() {
      set((state) => ({ planMode: !state.planMode }));
    },

    async loadSessionPlans(sessionId) {
      try {
        const plans = await client.listSessionPlans(sessionId);
        set((state) => ({
          plansBySession: {
            ...state.plansBySession,
            [sessionId]: plans,
          },
        }));
        return plans;
      } catch {
        return get().plansBySession[sessionId] ?? [];
      }
    },

    async loadSessionMail(sessionId) {
      const existing = inFlightMail.get(sessionId);
      if (existing) {
        return existing;
      }
      const promise = client
        .listSessionMailActivity(sessionId, 50)
        .then((mail) => {
          const prevMail = get().sessionMailBySession[sessionId];
          if (prevMail !== undefined && prevMail.length === 0 && mail.length === 0) {
            return prevMail;
          }
          set((state) => ({
            sessionMailBySession: {
              ...state.sessionMailBySession,
              [sessionId]: mail,
            },
          }));
          return mail;
        })
        .catch(() => get().sessionMailBySession[sessionId] ?? [])
        .finally(() => {
          if (inFlightMail.get(sessionId) === promise) {
            inFlightMail.delete(sessionId);
          }
        });
      inFlightMail.set(sessionId, promise);
      return promise;
    },

    async decidePlan(planId, status, feedback = null) {
      set({ error: null });
      const updated = await client.decidePlan(planId, status, feedback ?? null);
      set((state) => {
        const sid = updated.sessionId;
        const existing = state.plansBySession[sid] ?? [];
        const nextPlans = existing.some((p) => p.id === updated.id)
          ? existing.map((p) => (p.id === updated.id ? updated : p))
          : [...existing, updated];
        return {
          plansBySession: {
            ...state.plansBySession,
            [sid]: nextPlans,
          },
        };
      });
      return updated;
    },

    async approveAndExecutePlan(plan) {
      try {
        await get().decidePlan(plan.id, "approved", null);
        set({ planMode: false });
        const prompt = `Approved plan: "${plan.title}"\n\nPlease implement the approved plan below:\n\n${plan.markdown}`;
        await get().sendMessage(prompt);
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async requestPlanChanges(plan, feedback) {
      const trimmed = feedback.trim();
      if (trimmed.length === 0) {
        return;
      }
      try {
        await get().decidePlan(plan.id, "superseded", trimmed);
        set({ planMode: true });
        const prompt = `Please revise the plan "${plan.title}" based on this feedback and submit an updated plan:\n\n${trimmed}`;
        await get().sendMessage(prompt);
      } catch (err) {
        set({ error: formatError(err) });
      }
    },

    async declinePlan(plan) {
      try {
        await get().decidePlan(plan.id, "declined", null);
      } catch (err) {
        set({ error: formatError(err) });
      }
    },
  };
};
