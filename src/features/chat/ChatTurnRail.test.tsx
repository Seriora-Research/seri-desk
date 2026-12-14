import { fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";
import type { CheckpointRecord } from "../../bindings/tauri";
import {
  buildChatTurnRailEntries,
  ChatTurnRail,
  computeRailWindow,
  MAX_VISIBLE_RAIL_TICKS,
} from "./ChatTurnRail";
import type { TranscriptRenderItem } from "./transcriptItems";

function makeTurnPair(
  turnIdx: number,
  prompt: string,
  reply: string,
  options?: { withDiff?: boolean; createdAtMs?: number },
): TranscriptRenderItem[] {
  const userSeq = turnIdx * 2;
  const assistantSeq = userSeq + 1;
  const ts = options?.createdAtMs ?? 1_760_000_000_000 + turnIdx * 60_000;

  return [
    {
      kind: "user",
      key: `u-${userSeq}`,
      firstSeq: userSeq,
      message: {
        seq: userSeq,
        role: "user",
        createdAtMs: ts,
        parts: [{ type: "text", text: prompt }],
      },
    },
    {
      kind: "assistant-turn",
      key: `a-${assistantSeq}`,
      firstSeq: assistantSeq,
      primaryMessage: {
        seq: assistantSeq,
        role: "assistant",
        createdAtMs: ts + 5_000,
        parts: [{ type: "text", text: reply }],
      },
      mergedText: reply,
      mergedImages: [],
      mergedToolActivities: options?.withDiff
        ? [
            {
              callId: `c-${assistantSeq}`,
              name: "edit_file",
              argumentsJson: "{}",
              status: "ok",
              outputPreview: "Edited file",
              outputContent: "Edited file",
              diff: {
                path: "src/App.tsx",
                added: 4,
                removed: 1,
                hunks: [],
              },
              denialKind: null,
              denialReason: null,
            },
          ]
        : [],
      workDurationMs: 1200,
    },
  ];
}

describe("ChatTurnRail", () => {
  it("builds turn entries with clean previews and marks checkpoint turns as major pills", () => {
    const items: TranscriptRenderItem[] = [
      ...makeTurnPair(0, "First question", "## Heading\n**Bold** `code` answer", {
        withDiff: true,
      }),
      ...makeTurnPair(
        1,
        '<session_mail from="@lead" kind="task" hop="0">\nAudit mode_runner\n</session_mail>',
        '<session_mail_reply from="@auditor" session_id="s-aud">\nFound 2 risks\n</session_mail_reply>',
      ),
    ];
    const checkpoints: CheckpointRecord[] = [
      {
        id: "cp-1",
        sessionId: "s-1",
        projectId: "general",
        seq: 0,
        kind: "mutation",
        toolName: "edit_file",
        summary: "Edited src/App.tsx",
        createdAtMs: 1_760_000_002_000,
      },
    ];

    const entries = buildChatTurnRailEntries(items, checkpoints);
    expect(entries).toHaveLength(2);
    expect(entries[0]).toMatchObject({
      index: 1,
      seq: 0,
      prompt: "First question",
      replyPreview: "Heading Bold code answer",
      hasCheckpoint: true,
      isMajor: true,
    });
    expect(entries[1]).toMatchObject({
      index: 2,
      seq: 2,
      prompt: "Audit mode_runner",
      replyPreview: "Found 2 risks",
      hasCheckpoint: false,
      isMajor: false,
    });
  });

  it("hides the rail when fewer than 2 turns exist", () => {
    const entries = buildChatTurnRailEntries(makeTurnPair(0, "Only one turn", "Reply"));
    const scrollRef = createRef<HTMLDivElement>();
    render(
      <ChatTurnRail entries={entries} scrollContainerRef={scrollRef} onJumpToTurn={vi.fn()} />,
    );
    expect(screen.queryByTestId("chat-turn-rail")).toBeNull();
  });

  it("shows hover preview popover with prompt, reply snippet, turn counter, checkpoint badge, and jumps on click", () => {
    const items: TranscriptRenderItem[] = [
      ...makeTurnPair(
        0,
        "sisi aplicalo asi lo chequeo",
        "Fix aplicado, verificado en la app nativa.",
        {
          withDiff: true,
        },
      ),
      ...makeTurnPair(1, "ahora mergea todo", "Listo, PRs mergeados en dev."),
    ];
    const entries = buildChatTurnRailEntries(items);
    const scrollRef = createRef<HTMLDivElement>();
    const onJump = vi.fn();

    render(<ChatTurnRail entries={entries} scrollContainerRef={scrollRef} onJumpToTurn={onJump} />);

    const rail = screen.getByTestId("chat-turn-rail");
    expect(rail).toBeTruthy();

    const firstTick = screen.getByTestId("chat-turn-tick-1");
    expect(firstTick.getAttribute("data-checkpoint")).toBe("true");

    fireEvent.mouseEnter(firstTick);
    expect(screen.getByTestId("chat-turn-rail-popover-prompt")).toHaveTextContent(
      "sisi aplicalo asi lo chequeo",
    );
    expect(screen.getByTestId("chat-turn-rail-popover-reply")).toHaveTextContent(
      "Fix aplicado, verificado en la app nativa.",
    );
    expect(screen.getByTestId("chat-turn-rail-popover-count")).toHaveTextContent("1 of 2");
    expect(screen.getByTestId("chat-turn-rail-popover")).toHaveTextContent("Checkpoint");

    fireEvent.click(firstTick);
    expect(onJump).toHaveBeenCalledWith(0);

    fireEvent.mouseLeave(rail);
    expect(screen.queryByTestId("chat-turn-rail-popover")).toBeNull();
  });

  it("windows long conversations and shifts smoothly via overflow chevrons", () => {
    const total = MAX_VISIBLE_RAIL_TICKS + 12;
    const items: TranscriptRenderItem[] = [];
    for (let i = 0; i < total; i += 1) {
      items.push(...makeTurnPair(i, `Prompt #${i + 1}`, `Reply #${i + 1}`));
    }
    const entries = buildChatTurnRailEntries(items);
    const range = computeRailWindow(total, total - 1, MAX_VISIBLE_RAIL_TICKS);
    expect(range).toEqual({
      start: 12,
      end: total,
      hasAbove: true,
      hasBelow: false,
    });

    const scrollRef = createRef<HTMLDivElement>();
    render(
      <ChatTurnRail entries={entries} scrollContainerRef={scrollRef} onJumpToTurn={vi.fn()} />,
    );

    expect(screen.getAllByTestId(/^chat-turn-tick-/)).toHaveLength(MAX_VISIBLE_RAIL_TICKS);
    const upBtn = screen.getByTestId("chat-turn-rail-up");
    expect(screen.queryByTestId("chat-turn-rail-down")).toBeNull();

    fireEvent.click(upBtn);
    expect(screen.getByTestId("chat-turn-rail-down")).toBeTruthy();
  });
});
