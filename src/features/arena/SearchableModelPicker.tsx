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
  ariaLabel: string;
  testId?: string;
}

export function SearchableModelPicker({
  models,
  value,
  onChange,
  prefixLabel,
  allowAutoOption,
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
        className="flex w-full cursor-pointer items-center justify-between gap-2 rounded-xl bg-white/[0.04] px-3 py-2 text-left transition-colors duration-150 hover:bg-white/[0.07]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {prefixLabel && (
            <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">{prefixLabel}</span>
          )}
          <span className="truncate text-[12.5px] font-medium text-[#EAEAEF]">
            {isAutoSelected
              ? allowAutoOption?.label
              : selected
                ? selected.displayName || selected.modelId
                : "Select model"}
          </span>
          {!isAutoSelected && selected && (
            <span className="hidden truncate rounded-md bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#8E8E99] sm:inline">
              {formatProviderBadge(selected)}
            </span>
          )}
        </div>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-[#71717A] transition-transform duration-150 ${
            open ? "rotate-180 text-[#D4D4D8]" : ""
          }`}
          strokeWidth={1.6}
        />
      </button>

      {open && (
        <div
          data-testid={testId ? `${testId}-popover` : undefined}
          className="absolute left-0 z-50 mt-1.5 w-full min-w-[260px] overflow-hidden rounded-xl bg-[#18181E] p-1.5 shadow-[0_18px_48px_rgba(0,0,0,0.6)] ring-1 ring-white/[0.08]"
        >
          <div className="mb-1.5 flex items-center gap-2 rounded-lg bg-white/[0.045] px-2.5 py-1.5">
            <Search className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.6} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search models…"
              className="min-w-0 flex-1 bg-transparent text-[12px] text-[#FAFAFA] placeholder:text-[#63636E] focus:outline-none"
            />
            {query && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => setQuery("")}
                className="cursor-pointer rounded p-0.5 text-[#71717A] transition-colors hover:text-[#FAFAFA]"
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
                  className={`mb-1 flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors duration-100 ${
                    isAutoSelected
                      ? "bg-white/[0.09] text-[#FAFAFA]"
                      : "text-[#D4D4D8] hover:bg-white/[0.05] hover:text-[#FAFAFA]"
                  }`}
                >
                  <div className="min-w-0">
                    <div className="truncate text-[12.5px] font-medium">
                      {allowAutoOption.label}
                    </div>
                    {allowAutoOption.subtitle && (
                      <div className="truncate text-[10.5px] text-[#71717A]">
                        {allowAutoOption.subtitle}
                      </div>
                    )}
                  </div>
                  {isAutoSelected && (
                    <Check className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" strokeWidth={1.9} />
                  )}
                </button>
              )}
            {filtered.length === 0 ? (
              <div className="px-2.5 py-4 text-center text-[11.5px] text-[#71717A]">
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
                    onClick={() => {
                      onChange(key);
                      setOpen(false);
                    }}
                    className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors duration-100 ${
                      isSelected
                        ? "bg-white/[0.09] text-[#FAFAFA]"
                        : "text-[#D4D4D8] hover:bg-white/[0.05] hover:text-[#FAFAFA]"
                    }`}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[12.5px] font-medium">
                        {m.displayName || m.modelId}
                      </div>
                      <div className="truncate font-mono text-[10px] text-[#71717A]">
                        {formatProviderBadge(m)}
                      </div>
                    </div>
                    {isSelected && (
                      <Check className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" strokeWidth={1.9} />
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
