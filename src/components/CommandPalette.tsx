import { useEffect, useRef, useState } from "react";
import { CornerDownLeft, Search, X } from "lucide-react";

export interface CommandPaletteItem {
  id: string;
  label: string;
  group: string;
  hint?: string;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  items: CommandPaletteItem[];
  onClose: () => void;
}

export function CommandPalette({ open, items, onClose }: CommandPaletteProps) {
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setActiveIndex(0);
      window.setTimeout(() => inputRef.current?.focus(), 0);
    }
  }, [open]);

  if (!open) return null;

  const q = query.trim().toLowerCase();
  const filtered = q
    ? items.filter(
        (it) =>
          it.label.toLowerCase().includes(q) ||
          it.group.toLowerCase().includes(q) ||
          (it.hint ?? "").toLowerCase().includes(q),
      )
    : items.slice(0, 14);
  const safeIndex = filtered.length === 0 ? -1 : Math.min(activeIndex, filtered.length - 1);

  function executeAt(index: number) {
    const target = filtered[index];
    if (!target) return;
    onClose();
    target.run();
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-start justify-center bg-slate-950/55 px-4 pt-20 backdrop-blur-xs"
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      onClick={onClose}
    >
      <div
        className="ld-card w-full max-w-xl overflow-hidden shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b border-[var(--ld-border)] px-3 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-slate-400" />
          <input
            ref={inputRef}
            type="text"
            aria-label="Command palette search"
            role="combobox"
            aria-expanded="true"
            aria-controls="command-palette-listbox"
            aria-activedescendant={safeIndex >= 0 ? `cp-opt-${filtered[safeIndex].id}` : undefined}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                onClose();
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                setActiveIndex((prev) =>
                  filtered.length === 0 ? 0 : (prev + 1) % filtered.length,
                );
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActiveIndex((prev) =>
                  filtered.length === 0 ? 0 : (prev - 1 + filtered.length) % filtered.length,
                );
              } else if (e.key === "Enter") {
                e.preventDefault();
                executeAt(safeIndex);
              }
            }}
            placeholder="Jump to pages, projects, services, phpMyAdmin, Doctor…"
            className="min-w-0 flex-1 border-none bg-transparent text-[13px] text-[var(--ld-text)] placeholder:text-slate-400 focus:outline-none focus:ring-0"
          />
          <button
            type="button"
            aria-label="Close command palette"
            onClick={onClose}
            className="rounded p-1 text-slate-400 hover:bg-[var(--ld-bg-hover)] hover:text-slate-700 cursor-pointer"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <ul
          id="command-palette-listbox"
          role="listbox"
          className="max-h-72 overflow-y-auto py-1"
        >
          {filtered.length === 0 ? (
            <li className="px-4 py-6 text-center text-[12px] text-slate-400">
              No matching commands found.
            </li>
          ) : (
            filtered.map((item, idx) => {
              const selected = idx === safeIndex;
              return (
                <li
                  key={item.id}
                  id={`cp-opt-${item.id}`}
                  role="option"
                  aria-selected={selected}
                >
                  <button
                    type="button"
                    onMouseEnter={() => setActiveIndex(idx)}
                    onClick={() => executeAt(idx)}
                    className={`flex w-full items-center justify-between gap-2 px-3.5 py-2 text-left text-[12.5px] cursor-pointer ${
                      selected
                        ? "bg-[var(--ld-bg-active-nav)] text-[var(--ld-text-active-nav)]"
                        : "text-[var(--ld-text)] hover:bg-[var(--ld-bg-hover)]"
                    }`}
                  >
                    <span className="truncate font-medium">{item.label}</span>
                    <span className="flex shrink-0 items-center gap-2 text-[10.5px] text-[var(--ld-text-muted)]">
                      <span>{item.hint ?? item.group}</span>
                      {selected && <CornerDownLeft className="h-3 w-3" />}
                    </span>
                  </button>
                </li>
              );
            })
          )}
        </ul>
      </div>
    </div>
  );
}
