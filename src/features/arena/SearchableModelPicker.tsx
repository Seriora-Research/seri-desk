import { Check, ChevronDown, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { AvailableModelOption } from "../chat/chatModels";
import { catalogModelKey, formatProviderBadge } from "./arenaModels";

export interface SearchableModelPickerProps {
  models: AvailableModelOption[];
  value: string;
  onChange: (nextKey: string) => void;
  prefixLabel?: string;
  allowAutoOption?: {
    label: string;
    subtitle?: string;
  };
  placement?: "bottom" | "top";
  triggerClassName?: string;
  ariaLabel: string;
  testId?: string;
}

export function SearchableModelPicker({
  models,
  value,
  onChange,
  prefixLabel,
  allowAutoOption,
  placement = "bottom",
  triggerClassName,
  ariaLabel,
  testId,
}: SearchableModelPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const isAutoSelected = Boolean(allowAutoOption) && value === "";
  const selected = useMemo(
    () =>
      isAutoSelected
        ? null
        : (models.find((m) => catalogModelKey(m) === value) ?? models[0] ?? null),
    [isAutoSelected, models, value],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return models;
    return models.filter((m) => {
      const hay =
        `${m.displayName} ${m.modelId} ${m.providerId} ${m.accountLabel ?? ""}`.toLowerCase();
      return hay.includes(q);
    });
  }, [models, query]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const raf = window.requestAnimationFrame(() => inputRef.current?.focus());
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  return (
    <div ref={containerRef} className="relative min-w-0 flex-1">
      <button
        type="button"
        aria-label={ariaLabel}
        aria-expanded={open}
        data-testid={testId}
        onClick={() => setOpen((prev) => !prev)}
        className={`ds-focus-ring flex w-full cursor-pointer items-center justify-between gap-2 rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-left transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] ${triggerClassName ?? ""}`}
      >
        <div className="flex min-w-0 items-center gap-2">
          {prefixLabel && (
            <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
              {prefixLabel}
            </span>
          )}
          <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
            {isAutoSelected
              ? allowAutoOption?.label
              : selected
                ? selected.displayName || selected.modelId
                : "Select model"}
          </span>
          {!isAutoSelected && selected && (
            <span className="hidden truncate rounded-[6px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)] sm:inline">
              {formatProviderBadge(selected)}
            </span>
          )}
        </div>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)] transition-transform duration-150 ${
            open ? "rotate-180 text-[var(--ds-text-primary)]" : ""
          }`}
          strokeWidth={1.6}
        />
      </button>

      {open && (
        <div
          data-testid={testId ? `${testId}-popover` : undefined}
          className={`ds-menu ds-animate-popover absolute left-0 z-50 w-full min-w-[260px] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)] p-1.5 text-[var(--ds-text-primary)] ${
            placement === "top" ? "bottom-full mb-1.5" : "mt-1.5"
          }`}
        >
          <div className="mb-1.5 flex items-center gap-2 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5">
            <Search
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search models…"
              className="min-w-0 flex-1 bg-transparent text-[12px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
            />
            {query && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => setQuery("")}
                className="ds-focus-ring cursor-pointer rounded-[6px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.7} />
              </button>
            )}
          </div>

          <div className="max-h-56 overflow-y-auto pr-0.5">
            {allowAutoOption &&
              (!query.trim() ||
                allowAutoOption.label.toLowerCase().includes(query.trim().toLowerCase())) && (
                <button
                  type="button"
                  data-testid={testId ? `${testId}-auto-option` : undefined}
                  onClick={() => {
                    onChange("");
                    setOpen(false);
                  }}
                  className={`ds-focus-ring mb-1 flex w-full cursor-pointer items-center justify-between gap-2 rounded-[6px] px-2.5 py-1.5 text-left transition-colors duration-100 ${
                    isAutoSelected
                      ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  <div className="min-w-0">
                    <div className="truncate text-[12.5px] font-medium">
                      {allowAutoOption.label}
                    </div>
                    {allowAutoOption.subtitle && (
                      <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">
                        {allowAutoOption.subtitle}
                      </div>
                    )}
                  </div>
                  {isAutoSelected && (
                    <Check
                      className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                      strokeWidth={1.9}
                    />
                  )}
                </button>
              )}
            {filtered.length === 0 ? (
              <div className="px-2.5 py-4 text-center text-[11.5px] text-[var(--ds-text-muted)]">
                No models match "{query}"
              </div>
            ) : (
              filtered.map((m) => {
                const key = catalogModelKey(m);
                const isSelected = key === value;
                return (
                  <button
                    key={key}
                    type="button"
                    data-testid={
                      testId
                        ? `${testId}-option-${m.credentialId ?? m.providerId}-${m.modelId}`
                        : undefined
                    }
                    onClick={() => {
                      onChange(key);
                      setOpen(false);
                    }}
                    className={`ds-focus-ring flex w-full cursor-pointer items-center justify-between gap-2 rounded-[6px] px-2.5 py-1.5 text-left transition-colors duration-100 ${
                      isSelected
                        ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[12.5px] font-medium">
                        {m.displayName || m.modelId}
                      </div>
                      <div className="truncate font-mono text-[10px] text-[var(--ds-text-muted)]">
                        {formatProviderBadge(m)}
                      </div>
                    </div>
                    {isSelected && (
                      <Check
                        className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                        strokeWidth={1.9}
                      />
                    )}
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
