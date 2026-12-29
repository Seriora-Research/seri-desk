import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { InlineConfirm } from "./InlineConfirm";
import { Modal } from "./Modal";

describe("InlineConfirm", () => {
  it("renders trigger when idle, arms with warning on click, and disarms on Cancel", () => {
    const onConfirm = vi.fn();

    render(
      <InlineConfirm
        warning="Removes saved API key."
        confirmLabel="Delete"
        confirmAriaLabel="Confirm delete OpenAI"
        confirmTestId="confirm-delete-openai"
        cancelTestId="cancel-delete-openai"
        onConfirm={onConfirm}
      >
        {({ arm, disabled }) => (
          <button type="button" data-testid="delete-openai" disabled={disabled} onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    expect(screen.getByTestId("delete-openai")).toBeInTheDocument();
    expect(screen.queryByTestId("confirm-delete-openai")).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId("delete-openai"));

    expect(onConfirm).not.toHaveBeenCalled();
    expect(screen.queryByTestId("delete-openai")).not.toBeInTheDocument();
    expect(screen.getByText("Removes saved API key.")).toBeInTheDocument();

    const confirmBtn = screen.getByTestId("confirm-delete-openai");
    expect(confirmBtn).toHaveAttribute("aria-label", "Confirm delete OpenAI");
    expect(confirmBtn).toHaveFocus();

    fireEvent.click(screen.getByTestId("cancel-delete-openai"));
    expect(onConfirm).not.toHaveBeenCalled();
    expect(screen.getByTestId("delete-openai")).toBeInTheDocument();
  });

  it("cancels only the inline confirmation on Escape without closing an outer Modal", () => {
    const onModalClose = vi.fn();
    const onConfirm = vi.fn();

    render(
      <Modal open onClose={onModalClose} testId="outer-modal">
        <InlineConfirm
          warning="Cannot be undone."
          confirmLabel="Delete"
          confirmTestId="inline-confirm-btn"
          onConfirm={onConfirm}
        >
          {({ arm }) => (
            <button type="button" data-testid="arm-btn" onClick={arm}>
              Delete
            </button>
          )}
        </InlineConfirm>
      </Modal>,
    );

    fireEvent.click(screen.getByTestId("arm-btn"));
    expect(screen.getByTestId("inline-confirm-btn")).toBeInTheDocument();

    fireEvent.keyDown(screen.getByTestId("inline-confirm-btn"), { key: "Escape" });

    expect(screen.getByTestId("arm-btn")).toBeInTheDocument();
    expect(screen.queryByTestId("inline-confirm-btn")).not.toBeInTheDocument();
    expect(onModalClose).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();

    fireEvent.keyDown(window, { key: "Escape" });
    expect(onModalClose).toHaveBeenCalledTimes(1);
  });

  it("disarms when resetKey changes", () => {
    const onConfirm = vi.fn();
    const { rerender } = render(
      <InlineConfirm
        warning="Cannot be undone."
        confirmTestId="confirm-btn"
        resetKey="reflex-1"
        onConfirm={onConfirm}
      >
        {({ arm }) => (
          <button type="button" data-testid="arm-btn" onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    fireEvent.click(screen.getByTestId("arm-btn"));
    expect(screen.getByTestId("confirm-btn")).toBeInTheDocument();

    rerender(
      <InlineConfirm
        warning="Cannot be undone."
        confirmTestId="confirm-btn"
        resetKey="reflex-2"
        onConfirm={onConfirm}
      >
        {({ arm }) => (
          <button type="button" data-testid="arm-btn" onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    expect(screen.queryByTestId("confirm-btn")).not.toBeInTheDocument();
    expect(screen.getByTestId("arm-btn")).toBeInTheDocument();
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("disables controls while async onConfirm is pending and prevents double-submit", async () => {
    let resolveConfirm!: () => void;
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveConfirm = resolve;
        }),
    );

    render(
      <InlineConfirm
        warning="Deletes downloaded model."
        confirmLabel="Delete"
        confirmTestId="confirm-btn"
        cancelTestId="cancel-btn"
        onConfirm={onConfirm}
      >
        {({ arm }) => (
          <button type="button" data-testid="arm-btn" onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    fireEvent.click(screen.getByTestId("arm-btn"));

    const confirmBtn = screen.getByTestId("confirm-btn");
    const cancelBtn = screen.getByTestId("cancel-btn");
    fireEvent.click(confirmBtn);
    fireEvent.click(confirmBtn);

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(confirmBtn).toBeDisabled();
    expect(cancelBtn).toBeDisabled();

    await act(async () => {
      resolveConfirm();
    });

    await waitFor(() => {
      expect(screen.getByTestId("arm-btn")).toBeInTheDocument();
    });
  });

  it("respects disabled prop and handles unmount while submitting", async () => {
    let resolveConfirm!: () => void;
    const onConfirm = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          resolveConfirm = resolve;
        }),
    );

    const { rerender, unmount } = render(
      <InlineConfirm disabled confirmTestId="confirm-btn" onConfirm={onConfirm}>
        {({ arm, disabled }) => (
          <button type="button" data-testid="arm-btn" disabled={disabled} onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    expect(screen.getByTestId("arm-btn")).toBeDisabled();
    fireEvent.click(screen.getByTestId("arm-btn"));
    expect(screen.queryByTestId("confirm-btn")).not.toBeInTheDocument();

    rerender(
      <InlineConfirm confirmTestId="confirm-btn" onConfirm={onConfirm}>
        {({ arm, disabled }) => (
          <button type="button" data-testid="arm-btn" disabled={disabled} onClick={arm}>
            Delete
          </button>
        )}
      </InlineConfirm>,
    );

    fireEvent.click(screen.getByTestId("arm-btn"));
    fireEvent.click(screen.getByTestId("confirm-btn"));
    unmount();

    await act(async () => {
      resolveConfirm();
    });
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });
});
