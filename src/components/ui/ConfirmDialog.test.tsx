import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConfirmDialog } from "./ConfirmDialog";

describe("ConfirmDialog", () => {
  it("renders nothing when closed and focuses confirm button when opened", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    const { rerender } = render(
      <ConfirmDialog
        open={false}
        title="Delete Conversation"
        description="This action cannot be undone."
        confirmLabel="Delete"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument();

    rerender(
      <ConfirmDialog
        open
        title="Delete Conversation"
        description="This action cannot be undone."
        confirmLabel="Delete"
        confirmAriaLabel="Confirm delete conversation"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByTestId("confirm-dialog");
    expect(dialog).toBeInTheDocument();
    expect(screen.getByText("Delete Conversation")).toBeInTheDocument();
    expect(screen.getByText("This action cannot be undone.")).toBeInTheDocument();

    const confirmBtn = screen.getByTestId("confirm-dialog-confirm");
    expect(confirmBtn).toHaveAttribute("aria-label", "Confirm delete conversation");
    expect(confirmBtn).toHaveFocus();
  });

  it("dismisses via Cancel button, close X button, backdrop, and Escape", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    render(
      <ConfirmDialog
        open
        title="Discard Worktree"
        description="Unapplied changes will be lost."
        confirmLabel="Discard"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    fireEvent.click(screen.getByTestId("confirm-dialog-cancel"));
    expect(onCancel).toHaveBeenCalledTimes(1);

    const closeButtons = screen.getAllByRole("button", { name: "Close dialog" });
    for (const btn of closeButtons) {
      fireEvent.click(btn);
    }
    expect(onCancel).toHaveBeenCalledTimes(1 + closeButtons.length);

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(2 + closeButtons.length);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("blocks double-submission and Escape dismissal while async onConfirm is pending", async () => {
    let resolveConfirm!: () => void;
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveConfirm = resolve;
        }),
    );
    const onCancel = vi.fn();

    render(
      <ConfirmDialog
        open
        title="Delete Conversation"
        description="Cannot be undone."
        confirmLabel="Delete"
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const confirmBtn = screen.getByTestId("confirm-dialog-confirm");
    const cancelBtn = screen.getByTestId("confirm-dialog-cancel");

    fireEvent.click(confirmBtn);
    fireEvent.click(confirmBtn);

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(confirmBtn).toBeDisabled();
    expect(cancelBtn).toBeDisabled();

    fireEvent.keyDown(window, { key: "Escape" });
    const closeButtons = screen.getAllByRole("button", { name: "Close dialog" });
    for (const btn of closeButtons) {
      fireEvent.click(btn);
    }
    expect(onCancel).not.toHaveBeenCalled();

    await act(async () => {
      resolveConfirm();
    });

    await waitFor(() => {
      expect(confirmBtn).not.toBeDisabled();
    });
    expect(cancelBtn).not.toBeDisabled();
  });

  it("blocks confirmation and dismissal when busy prop is true and supports primary tone", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    render(
      <ConfirmDialog
        open
        busy
        tone="primary"
        testId="custom-confirm"
        title="Proceed"
        description="Confirm operation."
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    expect(screen.getByTestId("custom-confirm")).toBeInTheDocument();
    expect(screen.getByTestId("confirm-dialog-confirm")).toBeDisabled();
    expect(screen.getByTestId("confirm-dialog-cancel")).toBeDisabled();

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onCancel).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("handles unmounting while onConfirm is still pending", async () => {
    let resolveConfirm!: () => void;
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveConfirm = resolve;
        }),
    );

    const { unmount } = render(
      <ConfirmDialog
        open
        title="Delete"
        description="Sure?"
        onConfirm={onConfirm}
        onCancel={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByTestId("confirm-dialog-confirm"));
    unmount();

    await act(async () => {
      resolveConfirm();
    });

    expect(onConfirm).toHaveBeenCalledTimes(1);
  });
});
