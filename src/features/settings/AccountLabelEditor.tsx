import { Check, Pencil, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "../../components/ui";

export interface AccountLabelEditorProps {
  accountId: string;
  label: string;
  disabled?: boolean;
  onRename: (newLabel: string) => Promise<void>;
}

export function AccountLabelEditor({
  accountId,
  label,
  disabled = false,
  onRename,
}: AccountLabelEditorProps) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(label);
  const [saving, setSaving] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setDraft(label);
  }, [label]);

  useEffect(() => {
    if (editing) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [editing]);

  const commit = async () => {
    const trimmed = draft.trim();
    if (trimmed.length === 0) {
      return;
    }
    if (trimmed === label) {
      setEditing(false);
      return;
    }
    setSaving(true);
    try {
      await onRename(trimmed);
      setEditing(false);
    } finally {
      setSaving(false);
    }
  };

  if (editing) {
    return (
      <div className="flex items-center gap-1">
        <input
          ref={inputRef}
          type="text"
          value={draft}
          disabled={saving}
          aria-label="Account label"
          data-testid={`rename-account-input-${accountId}`}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              void commit();
            } else if (event.key === "Escape") {
              setDraft(label);
              setEditing(false);
            }
          }}
          className="h-6 w-40 rounded border border-[#3f3f4a] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)] focus:outline-none"
        />
        <Button
          variant="ghost"
          size="icon"
          disabled={saving || draft.trim().length === 0}
          aria-label="Save account label"
          data-testid={`rename-account-save-${accountId}`}
          onClick={() => void commit()}
          className="h-6 w-6"
        >
          <Check className="h-3 w-3 text-[#86efac]" strokeWidth={1.75} />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          disabled={saving}
          aria-label="Cancel rename"
          data-testid={`rename-account-cancel-${accountId}`}
          onClick={() => {
            setDraft(label);
            setEditing(false);
          }}
          className="h-6 w-6"
        >
          <X className="h-3 w-3" strokeWidth={1.5} />
        </Button>
      </div>
    );
  }

  return (
    <div className="flex min-w-0 items-center gap-1">
      <span
        data-testid={`account-label-${accountId}`}
        className="truncate text-xs font-medium text-[var(--text-primary)]"
      >
        {label}
      </span>
      <button
        type="button"
        disabled={disabled}
        aria-label={`Rename ${label}`}
        title="Rename account"
        data-testid={`rename-account-${accountId}`}
        onClick={() => {
          setDraft(label);
          setEditing(true);
        }}
        className="rounded p-0.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)] disabled:pointer-events-none disabled:opacity-45"
      >
        <Pencil className="h-3 w-3" strokeWidth={1.5} />
      </button>
    </div>
  );
}
