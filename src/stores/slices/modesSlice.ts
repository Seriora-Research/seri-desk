import type {
  ArenaContenderSpec_Deserialize,
  IsolationLevel,
  ModeProgressEvent_Deserialize,
  ReflexStepResult_Serialize,
} from "../../bindings/tauri";
import {
  buildArenaSessionTitle,
  modelToContenderSpec,
  resolveDefaultArenaLineup,
} from "../../features/arena/arenaModels";
import { getAvailableCatalogModels, getVisibleCatalogModels } from "../../features/chat/chatModels";
import { formatError, GENERAL_PROJECT_ID } from "../../lib/ipc";
import {
  type LiveReflexStepProgress,
  type ModesSlice,
  type SliceCreator,
  setFlagInRecord,
} from "./types";

export const createModesSlice: SliceCreator<ModesSlice> = (ctx) => {
  const {
    client,
    liveStreamStore,
    set,
    get,
    checkedNoPersistentSessions,
    checkedNoSwarmSessions,
    clearSwarmProgressCoalescer,
    scheduleSwarmProgressSync,
  } = ctx;

  return {
    openReflexes() {
      set({ reflexesOpen: true });
      const projectId = get().activeProjectId;
      void get().loadReflexes(projectId);
      void get().loadReflexSuggestions(projectId);
    },

    closeReflexes() {
      set({ reflexesOpen: false, reflexCompileDraft: null });
    },

    async loadReflexes(projectId) {
      const targetProject = projectId === undefined ? get().activeProjectId : projectId;
      set({ reflexesLoading: true });
      try {
        const list = await client.listReflexes(targetProject);
        set({ reflexes: list, reflexesLoading: false });
      } catch (err) {
        set({ reflexesLoading: false, error: formatError(err) });
      }
    },

    async compileSessionToReflex(sessionId) {
      const targetId = sessionId ?? get().activeSessionId;
      if (!targetId) {
        set({ error: "Open a conversation with executed steps to compile a Reflex." });
        return null;
      }
      set({ error: null });
      try {
        const draft = await client.compileReflexFromSession(targetId);
        set({ reflexCompileDraft: draft, reflexesOpen: true });
        void get().loadReflexes(draft.projectId);
        return draft;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    dismissReflexCompileDraft() {
      set({ reflexCompileDraft: null });
    },

    async saveReflex(input) {
      set({ error: null });
      try {
        const saved = await client.saveReflex(input);
        set((state) => {
          const filtered = state.reflexes.filter((r) => r.id !== saved.id);
          return {
            reflexes: [saved, ...filtered],
            reflexCompileDraft: null,
          };
        });
        void get().loadReflexSuggestions(saved.projectId);
        return saved;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async deleteReflex(id) {
      set({ error: null });
      try {
        const removed = await client.deleteReflex(id);
        if (removed) {
          set((state) => {
            const nextRuns = { ...state.reflexRunsById };
            delete nextRuns[id];
            return {
              reflexes: state.reflexes.filter((r) => r.id !== id),
              reflexRunsById: nextRuns,
              liveReflexRun: state.liveReflexRun?.reflexId === id ? null : state.liveReflexRun,
            };
          });
        }
        return removed;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    async runReflex(reflexId, paramValues = {}, isolation = "live") {
      const reflex = get().reflexes.find((r) => r.id === reflexId);
      const model = get().selectedModel;
      const initialSteps: LiveReflexStepProgress[] = (reflex?.steps ?? []).map((step) => ({
        stepId: step.id,
        label: step.label,
        toolName: step.toolName,
        status: "pending",
        durationMs: 0,
        tokensUsed: 0,
        healed: false,
        healReason: null,
        assertionSummary: "",
        outputPreview: "",
        error: null,
      }));
      set({
        error: null,
        liveReflexRun: {
          runId: null,
          reflexId,
          reflexName: reflex?.name ?? "Reflex",
          running: true,
          totalSteps: initialSteps.length,
          steps: initialSteps,
          completedRun: null,
        },
      });
      try {
        const run = await client.runReflex({
          reflexId,
          paramValues,
          healRoute: model
            ? {
                providerId: model.providerId,
                modelId: model.modelId,
                credentialKind: model.credentialKind,
                credentialId: model.credentialId ?? null,
              }
            : null,
          isolation,
        });
        const mappedSteps: LiveReflexStepProgress[] = run.stepResults.map(
          (res: ReflexStepResult_Serialize) => ({
            stepId: res.stepId,
            label: res.label,
            toolName: res.toolName,
            status: res.status,
            durationMs: res.durationMs,
            tokensUsed: res.tokensUsed,
            healed: res.healed,
            healReason: res.healReason ?? null,
            assertionSummary: res.assertionSummary,
            outputPreview: res.outputPreview,
            error: res.error ?? null,
          }),
        );
        set((state) => ({
          liveReflexRun: {
            runId: run.id,
            reflexId: run.reflexId,
            reflexName: reflex?.name ?? state.liveReflexRun?.reflexName ?? "Reflex",
            running: false,
            totalSteps: mappedSteps.length,
            steps: mappedSteps,
            completedRun: run,
          },
          reflexRunsById: {
            ...state.reflexRunsById,
            [reflexId]: [
              run,
              ...(state.reflexRunsById[reflexId] ?? []).filter((r) => r.id !== run.id),
            ],
          },
        }));
        void get().loadReflexes(get().activeProjectId);
        if (run.patchProposalId) {
          void get().loadPendingReviews();
        }
        return run;
      } catch (err) {
        const msg = formatError(err);
        set((state) => ({
          error: msg,
          liveReflexRun: state.liveReflexRun ? { ...state.liveReflexRun, running: false } : null,
        }));
        return null;
      }
    },

    async cancelReflexRun(runId) {
      try {
        return await client.cancelReflexRun(runId);
      } catch {
        return false;
      }
    },

    async loadReflexRuns(reflexId, limit = 20) {
      try {
        const runs = await client.listReflexRuns(reflexId, limit);
        set((state) => ({
          reflexRunsById: {
            ...state.reflexRunsById,
            [reflexId]: runs,
          },
        }));
      } catch {
        // Non-fatal history refresh.
      }
    },

    async loadReflexSuggestions(projectId) {
      const targetProject = projectId ?? get().activeProjectId;
      if (!targetProject) return;
      set({ reflexSuggestionsLoading: true });
      try {
        const suggestions = await client.listReflexSuggestions(targetProject);
        set({ reflexSuggestions: suggestions, reflexSuggestionsLoading: false });
      } catch {
        set({ reflexSuggestionsLoading: false });
      }
    },

    async dismissReflexSuggestion(signature, projectId) {
      const targetProject = projectId ?? get().activeProjectId;
      if (!targetProject) return false;
      try {
        const ok = await client.dismissReflexSuggestion(targetProject, signature);
        set((state) => ({
          reflexSuggestions: state.reflexSuggestions.filter((s) => s.signature !== signature),
        }));
        return ok;
      } catch (err) {
        set({ error: formatError(err) });
        return false;
      }
    },

    async applyReflexOverlay(runId) {
      set({ reflexOverlayBusy: true, error: null });
      try {
        const updated = await client.applyReflexOverlay(runId);
        set((state) => {
          const existingRuns = state.reflexRunsById[updated.reflexId] ?? [];
          const nextRuns = existingRuns.some((r) => r.id === updated.id)
            ? existingRuns.map((r) => (r.id === updated.id ? updated : r))
            : [updated, ...existingRuns];
          return {
            reflexOverlayBusy: false,
            reflexRunsById: {
              ...state.reflexRunsById,
              [updated.reflexId]: nextRuns,
            },
            liveReflexRun:
              state.liveReflexRun?.completedRun?.id === updated.id ||
              state.liveReflexRun?.runId === updated.id
                ? { ...state.liveReflexRun, completedRun: updated }
                : state.liveReflexRun,
          };
        });
        const sid = get().activeSessionId;
        if (sid) {
          void get().loadCheckpoints(sid);
        }
        return updated;
      } catch (err) {
        set({ reflexOverlayBusy: false, error: formatError(err) });
        return null;
      }
    },

    async discardReflexOverlay(runId) {
      set({ reflexOverlayBusy: true, error: null });
      try {
        const updated = await client.discardReflexOverlay(runId);
        set((state) => {
          const existingRuns = state.reflexRunsById[updated.reflexId] ?? [];
          const nextRuns = existingRuns.some((r) => r.id === updated.id)
            ? existingRuns.map((r) => (r.id === updated.id ? updated : r))
            : [updated, ...existingRuns];
          return {
            reflexOverlayBusy: false,
            reflexRunsById: {
              ...state.reflexRunsById,
              [updated.reflexId]: nextRuns,
            },
            liveReflexRun:
              state.liveReflexRun?.completedRun?.id === updated.id ||
              state.liveReflexRun?.runId === updated.id
                ? { ...state.liveReflexRun, completedRun: updated }
                : state.liveReflexRun,
          };
        });
        return updated;
      } catch (err) {
        set({ reflexOverlayBusy: false, error: formatError(err) });
        return null;
      }
    },

    handleReflexRunEvent(event) {
      set((state) => {
        const prev = state.liveReflexRun;
        if (event.type === "run-started") {
          const reflex = state.reflexes.find((r) => r.id === event.reflexId);
          const steps: LiveReflexStepProgress[] = (reflex?.steps ?? []).map((step) => ({
            stepId: step.id,
            label: step.label,
            toolName: step.toolName,
            status: "pending",
            durationMs: 0,
            tokensUsed: 0,
            healed: false,
            healReason: null,
            assertionSummary: "",
            outputPreview: "",
            error: null,
          }));
          return {
            liveReflexRun: {
              runId: event.runId,
              reflexId: event.reflexId,
              reflexName: event.reflexName,
              running: true,
              totalSteps: event.totalSteps,
              steps,
              completedRun: null,
            },
          };
        }
        if (!prev) {
          return {};
        }
        if (event.type !== "run-completed" && prev.runId && prev.runId !== event.runId) {
          return {};
        }
        if (event.type === "step-started") {
          const nextSteps = [...prev.steps];
          const idx = event.stepIndex;
          const entry: LiveReflexStepProgress = nextSteps[idx]
            ? { ...nextSteps[idx], status: "running" }
            : {
                stepId: event.stepId,
                label: event.label,
                toolName: event.toolName,
                status: "running",
                durationMs: 0,
                tokensUsed: 0,
                healed: false,
                healReason: null,
                assertionSummary: "",
                outputPreview: "",
                error: null,
              };
          nextSteps[idx] = entry;
          return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
        }
        if (event.type === "healing-started") {
          const nextSteps = [...prev.steps];
          const idx = event.stepIndex;
          if (nextSteps[idx]) {
            nextSteps[idx] = {
              ...nextSteps[idx],
              status: "healing",
              error: event.failureReason,
            };
          }
          return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
        }
        if (event.type === "healing-finished") {
          const nextSteps = [...prev.steps];
          const idx = event.stepIndex;
          if (nextSteps[idx]) {
            nextSteps[idx] = {
              ...nextSteps[idx],
              status: event.succeeded ? "healed" : "failed",
              healed: event.succeeded,
              healReason: event.healReason,
              tokensUsed: event.tokensUsed,
            };
          }
          return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
        }
        if (event.type === "step-finished") {
          const nextSteps = [...prev.steps];
          const res = event.result;
          nextSteps[event.stepIndex] = {
            stepId: res.stepId,
            label: res.label,
            toolName: res.toolName,
            status: res.status,
            durationMs: res.durationMs,
            tokensUsed: res.tokensUsed,
            healed: res.healed,
            healReason: res.healReason ?? null,
            assertionSummary: res.assertionSummary,
            outputPreview: res.outputPreview,
            error: res.error ?? null,
          };
          return { liveReflexRun: { ...prev, runId: event.runId, steps: nextSteps } };
        }
        if (event.type === "run-completed") {
          const run = event.run;
          const mapped: LiveReflexStepProgress[] = run.stepResults.map((res) => ({
            stepId: res.stepId,
            label: res.label,
            toolName: res.toolName,
            status: res.status,
            durationMs: res.durationMs,
            tokensUsed: res.tokensUsed,
            healed: res.healed,
            healReason: res.healReason ?? null,
            assertionSummary: res.assertionSummary,
            outputPreview: res.outputPreview,
            error: res.error ?? null,
          }));
          return {
            liveReflexRun: {
              runId: run.id,
              reflexId: run.reflexId,
              reflexName: prev.reflexName,
              running: false,
              totalSteps: mapped.length,
              steps: mapped,
              completedRun: {
                ...run,
                patchProposalId: run.patchProposalId ?? null,
                overlay: run.overlay ?? null,
                finishedAtMs: run.finishedAtMs ?? null,
                paramValues: Object.fromEntries(
                  Object.entries(run.paramValues).map(([k, v]) => [k, v ?? ""]),
                ),
                stepResults: run.stepResults.map((r) => ({
                  ...r,
                  healReason: r.healReason ?? null,
                  repairedArgumentsJson: r.repairedArgumentsJson ?? null,
                  error: r.error ?? null,
                })),
              },
            },
          };
        }
        return {};
      });
    },

    openArena(initialPrompt, options) {
      set((state) => ({
        arenaOpen: true,
        arenaDefaultsOnly: Boolean(options?.defaultsOnly),
        arenaInitialPrompt: initialPrompt !== undefined ? initialPrompt : state.arenaInitialPrompt,
      }));
      void get().loadArenaDefaults(get().activeProjectId);
    },

    closeArena() {
      set({ arenaOpen: false, arenaDefaultsOnly: false });
    },

    async loadArenaDefaults(projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const defaults = await client.getArenaDefaults(pid);
        set({ arenaDefaults: defaults });
        return defaults;
      } catch {
        return null;
      }
    },

    async saveArenaDefaults(config, projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const saved = await client.saveArenaDefaults(pid ?? null, config);
        set({ arenaDefaults: saved });
        return saved;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async launchQuickArena(prompt) {
      const trimmed = prompt.trim();
      if (!trimmed) {
        get().openArena("");
        return null;
      }
      const state = get();
      const available = getAvailableCatalogModels(
        state.catalogModels,
        state.providerStatuses,
        state.subscriptionsOverview,
        state.credentialAccounts,
        state.localDiscoveries,
      );
      const visible = getVisibleCatalogModels(available, state.modelVisibility);
      const selectable = visible.length > 0 ? visible : available;
      if (selectable.length === 0) {
        get().openArena(trimmed);
        return null;
      }
      const defaults =
        state.arenaDefaults ?? (await get().loadArenaDefaults(state.activeProjectId));
      const lineup = resolveDefaultArenaLineup(selectable, state.selectedModel, defaults);
      if (!lineup || lineup.contenders.length < 2) {
        get().openArena(trimmed);
        return null;
      }
      const activeProject = state.projects.find((p) => p.id === state.activeProjectId) ?? null;
      const isolation: IsolationLevel =
        (activeProject?.roots.length ?? 0) > 0 ? "overlay-cow" : "shared-read-only";
      return get().runArena({
        prompt: trimmed,
        isolation,
        contenders: lineup.contenders.map(modelToContenderSpec),
        verifyCommand: isolation === "overlay-cow" ? lineup.verifyCommand : null,
        autoGraft: isolation === "overlay-cow" ? lineup.autoGraft : false,
        judge: modelToContenderSpec(lineup.judge),
        saveAsDefaults: false,
      });
    },

    async runArena(input) {
      const projectId = get().activeProjectId;
      let sessionId = input.targetSessionId ?? null;
      if (!sessionId) {
        const title = buildArenaSessionTitle(input.prompt);
        const created = await get().createSession(title, projectId);
        if (!created) {
          return null;
        }
        sessionId = created.id;
        set({ arenaOpen: false });
      } else {
        set({ arenaOpen: false });
      }

      if (input.saveAsDefaults) {
        void get().saveArenaDefaults(
          {
            contenders: input.contenders,
            judge: input.judge ?? input.contenders[0] ?? null,
            autoGraft: input.autoGraft ?? true,
            defaultVerifyCommand: input.verifyCommand ?? null,
          },
          projectId,
        );
      }

      const initialProgress: ModeProgressEvent_Deserialize = {
        modeId: "arena",
        runId: "",
        phase: "racing",
        isolation: input.isolation,
        lanes: input.contenders.map((c, idx) => ({
          laneId: `lane-${idx + 1}`,
          label: c.label || c.modelId,
          providerId: c.providerId,
          modelId: c.modelId,
          status: "pending",
          currentActivity: "Starting…",
          filesTouched: 0,
          addedLines: 0,
          removedLines: 0,
          verifyPassed: null,
          lspErrors: null,
          elapsedMs: 0,
          inputTokens: 0,
          outputTokens: 0,
          costUsd: null,
          previewText: "",
          error: null,
        })),
        summary: null,
      };

      liveStreamStore.getState().setArenaLiveProgress(sessionId, initialProgress);
      set((state) => ({
        arenaRunning: true,
        arenaRunningSessionId: sessionId,
        arenaCancellingSessionId: null,
        error: null,
        arenaGraftStatusBySession: {
          ...state.arenaGraftStatusBySession,
          [sessionId]: null,
        },
        arenaAppliedNoticeBySession: {
          ...state.arenaAppliedNoticeBySession,
          [sessionId]: null,
        },
        arenaPanelDismissedBySession: {
          ...state.arenaPanelDismissedBySession,
          [sessionId]: false,
        },
      }));

      try {
        const run = await client.runArena({
          projectId,
          sessionId,
          prompt: input.prompt,
          isolation: input.isolation,
          contenders: input.contenders,
          verifyCommand: input.verifyCommand ?? null,
          autoGraft: input.autoGraft ?? false,
          judge: input.judge ?? null,
        });
        set((state) => ({
          arenaRunning: false,
          arenaRunningSessionId:
            state.arenaRunningSessionId === sessionId ? null : state.arenaRunningSessionId,
          arenaCancellingSessionId:
            state.arenaCancellingSessionId === sessionId ? null : state.arenaCancellingSessionId,
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [sessionId]: null,
          },
          arenaRunsBySession: {
            ...state.arenaRunsBySession,
            [sessionId]: run,
          },
        }));
        await get().loadTranscript(sessionId);
        const arenaWasCancelled = run.lanes.every((lane) => lane.status === "cancelled");
        if (arenaWasCancelled && (get().queuedMessagesBySession[sessionId]?.length ?? 0) > 0) {
          set((state) => ({
            queuePausedBySession: setFlagInRecord(state.queuePausedBySession, sessionId, true),
          }));
        } else if (
          !arenaWasCancelled &&
          (get().queuedMessagesBySession[sessionId]?.length ?? 0) > 0
        ) {
          void get().drainNextQueuedMessage(sessionId);
        }
        return run;
      } catch (err) {
        set((state) => ({
          arenaRunning: false,
          arenaRunningSessionId:
            state.arenaRunningSessionId === sessionId ? null : state.arenaRunningSessionId,
          arenaCancellingSessionId:
            state.arenaCancellingSessionId === sessionId ? null : state.arenaCancellingSessionId,
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [sessionId]: null,
          },
          error: formatError(err),
        }));
        return null;
      }
    },

    async cancelArenaRun(sessionId) {
      const targetSid = sessionId ?? get().arenaRunningSessionId ?? get().activeSessionId;
      const liveState = liveStreamStore.getState();
      const runId =
        (targetSid ? liveState.arenaLiveProgressBySession[targetSid]?.runId : undefined) ||
        (targetSid ? get().arenaRunsBySession[targetSid]?.runId : undefined) ||
        liveState.arenaLiveProgress?.runId;
      if (!runId) return false;
      // Keep arenaRunningSessionId active until runArena resolves so the empty chat state never flashes.
      if (targetSid) {
        set({ arenaCancellingSessionId: targetSid });
      }
      try {
        return await client.cancelArenaRun(runId);
      } catch {
        set((state) => ({
          arenaCancellingSessionId:
            state.arenaCancellingSessionId === targetSid ? null : state.arenaCancellingSessionId,
        }));
        return false;
      }
    },

    async discardArenaRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const targetRun = targetSid ? get().arenaRunsBySession[targetSid] : undefined;
      const liveState = liveStreamStore.getState();
      const runId =
        targetRun?.runId ||
        (targetSid ? liveState.arenaLiveProgressBySession[targetSid]?.runId : undefined) ||
        liveState.arenaLiveProgress?.runId;
      if (runId) {
        await client.discardArenaRun(runId).catch(() => false);
      }
      liveStreamStore.getState().clearArenaLiveProgress(targetSid);
      set((state) => {
        const nextRuns = { ...state.arenaRunsBySession };
        const nextGraft = { ...state.arenaGraftStatusBySession };
        const nextApplied = { ...state.arenaAppliedNoticeBySession };
        if (targetSid) {
          delete nextRuns[targetSid];
          delete nextGraft[targetSid];
          delete nextApplied[targetSid];
        }
        return {
          arenaRunning:
            targetSid && state.arenaRunningSessionId !== targetSid ? state.arenaRunning : false,
          arenaRunningSessionId:
            targetSid && state.arenaRunningSessionId === targetSid
              ? null
              : state.arenaRunningSessionId,
          arenaGrafting: false,
          arenaApplying: false,
          arenaRunsBySession: nextRuns,
          arenaGraftStatusBySession: nextGraft,
          arenaAppliedNoticeBySession: nextApplied,
        };
      });
      if (targetSid) {
        await get().loadTranscript(targetSid);
      }
    },

    dismissInlineArenaPanel(sessionId) {
      set((state) => ({
        arenaPanelDismissedBySession: {
          ...state.arenaPanelDismissedBySession,
          [sessionId]: true,
        },
      }));
    },

    async applyArenaLane(laneId, sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().arenaRunsBySession[targetSid] : undefined;
      if (!run) return null;
      set({ arenaApplying: true, error: null });
      try {
        const outcome = await client.applyArenaLane(run.runId, laneId);
        const lane = outcome.run.lanes.find((l) => l.laneId === laneId);
        const notice = {
          label: lane?.label ?? laneId,
          files: outcome.appliedFiles,
        };
        set((state) => ({
          arenaApplying: false,
          arenaRunsBySession: {
            ...state.arenaRunsBySession,
            [run.sessionId]: outcome.run,
          },
          arenaAppliedNoticeBySession: {
            ...state.arenaAppliedNoticeBySession,
            [run.sessionId]: notice,
          },
        }));
        await Promise.all([
          get().loadTranscript(run.sessionId),
          get().loadCheckpoints(run.sessionId),
        ]);
        return outcome;
      } catch (err) {
        set({ arenaApplying: false, error: formatError(err) });
        return null;
      }
    },

    async graftArenaLanes(judge, instructions, sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().arenaRunsBySession[targetSid] : undefined;
      if (!run) return null;
      const statusMsg = `Preparing diffs for ${judge.label || judge.modelId}…`;
      set((state) => ({
        arenaGrafting: true,
        arenaGraftStatusBySession: {
          ...state.arenaGraftStatusBySession,
          [run.sessionId]: statusMsg,
        },
        error: null,
      }));
      try {
        const updated = await client.graftArenaLanes({
          runId: run.runId,
          judge,
          instructions: instructions?.trim() ? instructions.trim() : null,
        });
        set((state) => ({
          arenaGrafting: false,
          arenaRunsBySession: {
            ...state.arenaRunsBySession,
            [run.sessionId]: updated,
          },
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [run.sessionId]: null,
          },
        }));
        return updated;
      } catch (err) {
        set((state) => ({
          arenaGrafting: false,
          arenaGraftStatusBySession: {
            ...state.arenaGraftStatusBySession,
            [run.sessionId]: null,
          },
          error: formatError(err),
        }));
        return null;
      }
    },

    async applyArenaGraft(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().arenaRunsBySession[targetSid] : undefined;
      if (!run) return null;
      set({ arenaApplying: true, error: null });
      try {
        const outcome = await client.applyArenaGraft(run.runId);
        const notice = {
          label: `Semantic Graft (${outcome.run.graftPreview?.judgeLabel ?? "Judge"})`,
          files: outcome.appliedFiles,
        };
        set((state) => ({
          arenaApplying: false,
          arenaRunsBySession: {
            ...state.arenaRunsBySession,
            [run.sessionId]: outcome.run,
          },
          arenaAppliedNoticeBySession: {
            ...state.arenaAppliedNoticeBySession,
            [run.sessionId]: notice,
          },
        }));
        await Promise.all([
          get().loadTranscript(run.sessionId),
          get().loadCheckpoints(run.sessionId),
        ]);
        return outcome;
      } catch (err) {
        set({ arenaApplying: false, error: formatError(err) });
        return null;
      }
    },

    openPersistent(initialGoal = "", options) {
      set({
        persistentOpen: true,
        persistentDefaultsOnly: Boolean(options?.defaultsOnly),
        persistentInitialGoal: initialGoal,
        error: null,
      });
      void get().loadPersistentDefaults();
    },

    closePersistent() {
      set({ persistentOpen: false, persistentDefaultsOnly: false });
    },

    async loadPersistentDefaults(projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const defaults = await client.getPersistentDefaults(pid ?? null);
        set({ persistentDefaults: defaults });
        return defaults;
      } catch {
        return get().persistentDefaults;
      }
    },

    async savePersistentDefaults(config, projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const saved = await client.savePersistentDefaults(pid ?? null, config);
        set({ persistentDefaults: saved });
        return saved;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async loadPersistentRunForSession(sessionId) {
      try {
        const run = await client.getPersistentRunBySession(sessionId);
        if (!run) {
          checkedNoPersistentSessions.add(sessionId);
        } else {
          checkedNoPersistentSessions.delete(sessionId);
        }
        set((state) => {
          if (!run) {
            if (!(sessionId in state.persistentRunsBySession)) return {};
            const next = { ...state.persistentRunsBySession };
            delete next[sessionId];
            return { persistentRunsBySession: next };
          }
          return {
            persistentRunsBySession: {
              ...state.persistentRunsBySession,
              [sessionId]: run,
            },
          };
        });
        return run;
      } catch {
        return get().persistentRunsBySession[sessionId] ?? null;
      }
    },

    async launchQuickPersistent(goal) {
      const trimmed = goal.trim();
      if (!trimmed) {
        get().openPersistent("");
        return null;
      }
      const state = get();
      const projectId = state.activeProjectId || GENERAL_PROJECT_ID;
      const defaults = (await get().loadPersistentDefaults(projectId)) ?? state.persistentDefaults;
      const activeProject = state.projects.find((p) => p.id === projectId);
      const hasWorkspace = Boolean(activeProject && activeProject.roots.length > 0);

      let modelSpec: ArenaContenderSpec_Deserialize | null = defaults?.model
        ? {
            label: defaults.model.label,
            providerId: defaults.model.providerId,
            modelId: defaults.model.modelId,
            credentialKind: defaults.model.credentialKind,
            credentialId: defaults.model.credentialId ?? null,
            reasoningEffort: defaults.model.reasoningEffort ?? null,
          }
        : null;

      if (!modelSpec) {
        const available = getAvailableCatalogModels(
          state.catalogModels,
          state.providerStatuses,
          state.subscriptionsOverview,
          state.credentialAccounts,
          state.localDiscoveries,
        );
        const visible = getVisibleCatalogModels(available, state.modelVisibility);
        const pool = visible.length > 0 ? visible : available;
        const chosen =
          (state.selectedModel &&
            pool.find(
              (m) =>
                m.providerId === state.selectedModel?.providerId &&
                m.modelId === state.selectedModel?.modelId &&
                m.credentialKind === state.selectedModel?.credentialKind &&
                (m.credentialId ?? null) === (state.selectedModel?.credentialId ?? null),
            )) ??
          pool[0];
        if (!chosen) {
          get().openPersistent(trimmed);
          set({ error: "Configure a model in Settings before launching Persistent mode." });
          return null;
        }
        modelSpec = {
          label: chosen.accountLabel
            ? `${chosen.displayName} · ${chosen.accountLabel}`
            : chosen.displayName,
          providerId: chosen.providerId,
          modelId: chosen.modelId,
          credentialKind: chosen.credentialKind,
          credentialId: chosen.credentialId ?? null,
          reasoningEffort: null,
        };
      }

      const shortTitle = `Persistent · ${trimmed.length > 42 ? `${trimmed.slice(0, 42).trim()}…` : trimmed}`;
      const dedicated = await get().createSession(shortTitle, projectId);
      if (!dedicated) return null;

      return get().startPersistentRun({
        goal: trimmed,
        doneCriteria: [],
        isolation: hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only",
        model: modelSpec,
        verifyCommand: defaults?.defaultVerifyCommand ?? null,
        deadlineSecs: defaults?.deadlineSecs ?? 3600,
        maxCycles: defaults?.maxCycles ?? 12,
        tokenBudget: defaults?.tokenBudget ?? null,
        costBudgetUsd: defaults?.costBudgetUsd ?? null,
        enableSelfAudit: defaults?.enableSelfAudit ?? true,
        saveAsDefaults: false,
        targetSessionId: dedicated.id,
      });
    },

    async startPersistentRun(input) {
      const projectId = get().activeProjectId || GENERAL_PROJECT_ID;
      let sessionId = input.targetSessionId ?? get().activeSessionId;
      if (!sessionId) {
        const shortTitle = `Persistent · ${input.goal.length > 42 ? `${input.goal.slice(0, 42).trim()}…` : input.goal}`;
        const created = await get().createSession(shortTitle, projectId);
        sessionId = created?.id ?? null;
      }
      if (!sessionId) {
        set({ error: "Unable to create a Persistent session." });
        return null;
      }
      if (input.saveAsDefaults) {
        void get().savePersistentDefaults(
          {
            model: input.model,
            deadlineSecs: input.deadlineSecs ?? 3600,
            maxCycles: input.maxCycles ?? 12,
            tokenBudget: input.tokenBudget ?? null,
            costBudgetUsd: input.costBudgetUsd ?? null,
            isolation: input.isolation,
            defaultVerifyCommand: input.verifyCommand ?? null,
            enableSelfAudit: input.enableSelfAudit ?? true,
          },
          projectId,
        );
      }
      set({ persistentOpen: false, error: null });
      checkedNoPersistentSessions.delete(sessionId);
      try {
        const run = await client.startPersistentRun({
          projectId,
          sessionId,
          goal: input.goal,
          doneCriteria: input.doneCriteria ?? [],
          isolation: input.isolation,
          model: input.model,
          verifyCommand: input.verifyCommand ?? null,
          deadlineSecs: input.deadlineSecs ?? null,
          maxCycles: input.maxCycles ?? null,
          tokenBudget: input.tokenBudget ?? null,
          costBudgetUsd: input.costBudgetUsd ?? null,
          enableSelfAudit: input.enableSelfAudit ?? null,
        });
        set((state) => ({
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [sessionId]: run,
          },
          persistentAppliedNoticeBySession: {
            ...state.persistentAppliedNoticeBySession,
            [sessionId]: null,
          },
        }));
        await get().loadTranscript(sessionId);
        return run;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async pausePersistentRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.pausePersistentRun(run.runId);
        set((state) => ({
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async resumePersistentRun(sessionId, steerNote) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.resumePersistentRun(run.runId, steerNote ?? null);
        set((state) => ({
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async steerPersistentRun(message, sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.steerPersistentRun(run.runId, message);
        set((state) => ({
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async cancelPersistentRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.cancelPersistentRun(run.runId);
        set((state) => ({
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        await get().loadTranscript(updated.sessionId);
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async applyPersistentRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (!run) return null;
      set({ persistentApplying: true, error: null });
      try {
        const outcome = await client.applyPersistentRun(run.runId);
        set((state) => ({
          persistentApplying: false,
          persistentRunsBySession: {
            ...state.persistentRunsBySession,
            [outcome.run.sessionId]: outcome.run,
          },
          persistentAppliedNoticeBySession: {
            ...state.persistentAppliedNoticeBySession,
            [outcome.run.sessionId]: { files: outcome.appliedFiles },
          },
        }));
        await Promise.all([
          get().loadTranscript(outcome.run.sessionId),
          get().loadCheckpoints(outcome.run.sessionId),
        ]);
        return outcome;
      } catch (err) {
        set({ persistentApplying: false, error: formatError(err) });
        return null;
      }
    },

    async discardPersistentRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().persistentRunsBySession[targetSid] : null;
      if (run) {
        await client.discardPersistentRun(run.runId).catch(() => false);
      }
      if (targetSid) {
        liveStreamStore.getState().clearPersistentLive(targetSid);
        set((state) => {
          const nextRuns = { ...state.persistentRunsBySession };
          const nextApplied = { ...state.persistentAppliedNoticeBySession };
          delete nextRuns[targetSid];
          delete nextApplied[targetSid];
          return {
            persistentRunsBySession: nextRuns,
            persistentAppliedNoticeBySession: nextApplied,
          };
        });
        await get().loadTranscript(targetSid);
      }
    },

    openSwarm(initialPrompt = "", options) {
      set({
        swarmOpen: true,
        swarmDefaultsOnly: Boolean(options?.defaultsOnly),
        swarmInitialPrompt: initialPrompt,
        error: null,
      });
      void get().loadSwarmDefaults();
    },

    closeSwarm() {
      set({ swarmOpen: false, swarmDefaultsOnly: false });
    },

    async loadSwarmDefaults(projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const defaults = await client.getSwarmDefaults(pid ?? null);
        set({ swarmDefaults: defaults });
        return defaults;
      } catch {
        return get().swarmDefaults;
      }
    },

    async saveSwarmDefaults(config, projectId) {
      const pid = projectId !== undefined ? projectId : get().activeProjectId;
      try {
        const saved = await client.saveSwarmDefaults(pid ?? null, config);
        set({ swarmDefaults: saved });
        return saved;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async loadSwarmRunForSession(sessionId) {
      try {
        const run = await client.getSwarmRunBySession(sessionId);
        if (!run) {
          checkedNoSwarmSessions.add(sessionId);
        } else {
          checkedNoSwarmSessions.delete(sessionId);
        }
        set((state) => {
          if (!run) {
            if (!(sessionId in state.swarmRunsBySession)) return {};
            const next = { ...state.swarmRunsBySession };
            delete next[sessionId];
            return { swarmRunsBySession: next };
          }
          return {
            swarmRunsBySession: {
              ...state.swarmRunsBySession,
              [sessionId]: run,
            },
          };
        });
        return run;
      } catch {
        return get().swarmRunsBySession[sessionId] ?? null;
      }
    },

    async launchQuickSwarm(prompt) {
      const trimmed = prompt.trim();
      if (!trimmed) {
        get().openSwarm("");
        return null;
      }
      const state = get();
      const projectId = state.activeProjectId || GENERAL_PROJECT_ID;
      const defaults = (await get().loadSwarmDefaults(projectId)) ?? state.swarmDefaults;
      const activeProject = state.projects.find((p) => p.id === projectId);
      const hasWorkspace = Boolean(activeProject && activeProject.roots.length > 0);

      let coordinator: ArenaContenderSpec_Deserialize | null = defaults?.coordinator
        ? {
            label: defaults.coordinator.label,
            providerId: defaults.coordinator.providerId,
            modelId: defaults.coordinator.modelId,
            credentialKind: defaults.coordinator.credentialKind,
            credentialId: defaults.coordinator.credentialId ?? null,
            reasoningEffort: defaults.coordinator.reasoningEffort ?? null,
          }
        : null;

      if (!coordinator) {
        const available = getAvailableCatalogModels(
          state.catalogModels,
          state.providerStatuses,
          state.subscriptionsOverview,
          state.credentialAccounts,
          state.localDiscoveries,
        );
        const visible = getVisibleCatalogModels(available, state.modelVisibility);
        const pool = visible.length > 0 ? visible : available;
        const chosen =
          (state.selectedModel &&
            pool.find(
              (m) =>
                m.providerId === state.selectedModel?.providerId &&
                m.modelId === state.selectedModel?.modelId &&
                m.credentialKind === state.selectedModel?.credentialKind &&
                (m.credentialId ?? null) === (state.selectedModel?.credentialId ?? null),
            )) ??
          pool[0];
        if (!chosen) {
          get().openSwarm(trimmed);
          set({ error: "Configure a model in Settings before launching Swarm mode." });
          return null;
        }
        coordinator = {
          label: chosen.accountLabel
            ? `${chosen.displayName} · ${chosen.accountLabel}`
            : chosen.displayName,
          providerId: chosen.providerId,
          modelId: chosen.modelId,
          credentialKind: chosen.credentialKind,
          credentialId: chosen.credentialId ?? null,
          reasoningEffort: null,
        };
      }

      const shortTitle = `Swarm · ${trimmed.length > 44 ? `${trimmed.slice(0, 44).trim()}…` : trimmed}`;
      const dedicated = await get().createSession(shortTitle, projectId);
      if (!dedicated) return null;

      return get().runSwarm({
        prompt: trimmed,
        isolation: hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only",
        coordinator,
        workerModel: defaults?.workerModel
          ? {
              label: defaults.workerModel.label,
              providerId: defaults.workerModel.providerId,
              modelId: defaults.workerModel.modelId,
              credentialKind: defaults.workerModel.credentialKind,
              credentialId: defaults.workerModel.credentialId ?? null,
              reasoningEffort: defaults.workerModel.reasoningEffort ?? null,
            }
          : null,
        maxWorkers: defaults?.maxWorkers ?? 3,
        verifyCommand: defaults?.defaultVerifyCommand ?? null,
        saveAsDefaults: false,
        targetSessionId: dedicated.id,
      });
    },

    async runSwarm(input) {
      const projectId = get().activeProjectId || GENERAL_PROJECT_ID;
      let sessionId = input.targetSessionId ?? get().activeSessionId;
      if (!sessionId) {
        const shortTitle = `Swarm · ${input.prompt.length > 44 ? `${input.prompt.slice(0, 44).trim()}…` : input.prompt}`;
        const created = await get().createSession(shortTitle, projectId);
        sessionId = created?.id ?? null;
      }
      if (!sessionId) {
        set({ error: "Unable to create a Swarm session." });
        return null;
      }
      if (input.saveAsDefaults) {
        void get().saveSwarmDefaults(
          {
            coordinator: input.coordinator,
            workerModel: input.workerModel ?? null,
            useRoleRoutes: false,
            maxWorkers: input.maxWorkers ?? 3,
            isolation: input.isolation,
            defaultVerifyCommand: input.verifyCommand ?? null,
          },
          projectId,
        );
      }
      set({ swarmOpen: false, error: null });
      checkedNoSwarmSessions.delete(sessionId);
      try {
        const run = await client.runSwarm({
          projectId,
          sessionId,
          prompt: input.prompt,
          isolation: input.isolation,
          coordinator: input.coordinator,
          workerModel: input.workerModel ?? null,
          maxWorkers: input.maxWorkers ?? null,
          verifyCommand: input.verifyCommand ?? null,
        });
        const refreshedSessions = await client.listSessions(projectId).catch(() => null);
        set((state) => ({
          swarmRunsBySession: {
            ...state.swarmRunsBySession,
            [sessionId]: run,
          },
          swarmAppliedNoticeBySession: {
            ...state.swarmAppliedNoticeBySession,
            [sessionId]: null,
          },
          ...(refreshedSessions
            ? {
                sessionsByProject: {
                  ...state.sessionsByProject,
                  [projectId]: refreshedSessions,
                },
              }
            : {}),
        }));
        await get().loadTranscript(sessionId);
        if (run.status === "ready" && (get().queuedMessagesBySession[sessionId]?.length ?? 0) > 0) {
          void get().drainNextQueuedMessage(sessionId);
        }
        return run;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async cancelSwarmRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.cancelSwarmRun(run.runId);
        set((state) => ({
          swarmRunsBySession: {
            ...state.swarmRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async cancelSwarmWorker(workerId, sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.cancelSwarmWorker(run.runId, workerId);
        set((state) => ({
          swarmRunsBySession: {
            ...state.swarmRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async sendSwarmMessage(targetHandle, body, sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
      if (!run) return null;
      try {
        const updated = await client.sendSwarmMessage(run.runId, targetHandle, body);
        set((state) => ({
          swarmRunsBySession: {
            ...state.swarmRunsBySession,
            [updated.sessionId]: updated,
          },
        }));
        return updated;
      } catch (err) {
        set({ error: formatError(err) });
        return null;
      }
    },

    async applySwarmRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
      if (!run) return null;
      set({ swarmApplying: true, error: null });
      try {
        const outcome = await client.applySwarmRun(run.runId);
        set((state) => ({
          swarmApplying: false,
          swarmRunsBySession: {
            ...state.swarmRunsBySession,
            [outcome.run.sessionId]: outcome.run,
          },
          swarmAppliedNoticeBySession: {
            ...state.swarmAppliedNoticeBySession,
            [outcome.run.sessionId]: { files: outcome.appliedFiles },
          },
        }));
        await Promise.all([
          get().loadTranscript(outcome.run.sessionId),
          get().loadCheckpoints(outcome.run.sessionId),
        ]);
        return outcome;
      } catch (err) {
        set({ swarmApplying: false, error: formatError(err) });
        return null;
      }
    },

    async discardSwarmRun(sessionId) {
      const targetSid = sessionId ?? get().activeSessionId;
      const run = targetSid ? get().swarmRunsBySession[targetSid] : null;
      if (run) {
        await client.discardSwarmRun(run.runId).catch(() => false);
      }
      if (targetSid) {
        clearSwarmProgressCoalescer(targetSid);
        liveStreamStore.getState().clearSwarmLive(targetSid);
        set((state) => {
          const nextRuns = { ...state.swarmRunsBySession };
          const nextApplied = { ...state.swarmAppliedNoticeBySession };
          delete nextRuns[targetSid];
          delete nextApplied[targetSid];
          return {
            swarmRunsBySession: nextRuns,
            swarmAppliedNoticeBySession: nextApplied,
          };
        });
        await get().loadTranscript(targetSid);
      }
    },

    handleModeProgressEvent(event) {
      if (event.modeId === "swarm") {
        const state = get();
        const matchedRun = Object.values(state.swarmRunsBySession).find(
          (r) => r.runId === event.runId,
        );
        const targetSid = matchedRun?.sessionId ?? state.activeSessionId;
        if (!targetSid) return;
        checkedNoSwarmSessions.delete(targetSid);
        liveStreamStore.getState().setSwarmLive(targetSid, event);
        const pid = matchedRun?.projectId ?? state.activeProjectId ?? null;
        scheduleSwarmProgressSync(
          targetSid,
          event,
          pid,
          state.swarmRunsBySession[targetSid] ?? null,
        );
        if (event.phase === "ready" || event.phase === "failed" || event.phase === "cancelled") {
          void get().loadTranscript(targetSid);
          const hasQueued = (get().queuedMessagesBySession[targetSid]?.length ?? 0) > 0;
          if (hasQueued) {
            if (event.phase === "ready") {
              void get().drainNextQueuedMessage(targetSid);
            } else {
              set((prev) => ({
                queuePausedBySession: setFlagInRecord(prev.queuePausedBySession, targetSid, true),
              }));
            }
          }
        }
        return;
      }
      if (event.modeId === "persistent") {
        const state = get();
        const matchedRun = Object.values(state.persistentRunsBySession).find(
          (r) => r.runId === event.runId,
        );
        const targetSid = matchedRun?.sessionId ?? state.activeSessionId;
        if (!targetSid) return;
        checkedNoPersistentSessions.delete(targetSid);
        liveStreamStore.getState().setPersistentLive(targetSid, event);
        const refreshPhases = new Set([
          "verifying",
          "auditing",
          "resting",
          "paused",
          "waiting-human",
          "completed",
          "budget-reached",
          "failed",
          "cancelled",
        ]);
        if (refreshPhases.has(event.phase)) {
          void get().loadPersistentRunForSession(targetSid);
        }
        if (
          event.phase === "completed" ||
          event.phase === "budget-reached" ||
          event.phase === "waiting-human" ||
          event.phase === "failed" ||
          event.phase === "cancelled"
        ) {
          void get().loadTranscript(targetSid);
          const hasQueued = (get().queuedMessagesBySession[targetSid]?.length ?? 0) > 0;
          if (hasQueued) {
            if (event.phase === "completed" || event.phase === "budget-reached") {
              void get().drainNextQueuedMessage(targetSid);
            } else if (event.phase === "failed" || event.phase === "cancelled") {
              set((prev) => ({
                queuePausedBySession: setFlagInRecord(prev.queuePausedBySession, targetSid, true),
              }));
            }
          }
        }
        return;
      }
      if (event.modeId !== "arena") return;
      const state = get();
      const targetSid =
        state.arenaRunningSessionId ??
        Object.values(state.arenaRunsBySession).find((r) => r.runId === event.runId)?.sessionId ??
        state.activeSessionId;

      if (event.phase === "grafting") {
        const statusMsg = event.summary ?? "Combining best parts…";
        liveStreamStore.getState().setArenaLiveProgress(targetSid, {
          ...event,
          phase: "grafting",
        });
        if (targetSid && state.arenaGraftStatusBySession[targetSid] !== statusMsg) {
          set((prev) => ({
            arenaGraftStatusBySession: {
              ...prev.arenaGraftStatusBySession,
              [targetSid]: statusMsg,
            },
          }));
        }
        return;
      }

      liveStreamStore.getState().setArenaLiveProgress(targetSid, event);
      const nextArenaRunning = event.phase !== "completed";
      if (state.arenaRunning !== nextArenaRunning) {
        set({ arenaRunning: nextArenaRunning });
      }
    },
  };
};
