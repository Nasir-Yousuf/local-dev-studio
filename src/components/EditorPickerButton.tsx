import { useEffect, useRef, useState } from "react";
import { ChevronDown, Code2 } from "lucide-react";
import { hasTauriBridge } from "../api/client";
import { listInstalledEditors, openProjectInEditor } from "../api/projects";
import type { ApiError } from "../types/ipc";
import type { DetectedEditor } from "../types/projects";

const NO_EDITOR_MESSAGE =
  "No supported code editor detected (VS Code, Cursor, PhpStorm, or Antigravity). Install one and try again.";

function formatEditorError(err: unknown): string {
  if (typeof err === "object" && err !== null && "message" in err) {
    const apiErr = err as ApiError;
    return apiErr.remediation ? `${apiErr.message} ${apiErr.remediation}` : apiErr.message;
  }
  return String(err);
}

interface EditorPickerButtonProps {
  projectId: string;
  compact?: boolean;
  onError?: (msg: string) => void;
  onOpened?: (editorName: string) => void;
}

export function EditorPickerButton({
  projectId,
  compact = false,
  onError,
  onOpened,
}: EditorPickerButtonProps) {
  const [editors, setEditors] = useState<DetectedEditor[]>([]);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!hasTauriBridge()) return;
    let active = true;
    void listInstalledEditors()
      .then((list) => {
        if (active) setEditors(list);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  async function launch(editor: DetectedEditor) {
    setOpen(false);
    setBusy(true);
    try {
      await openProjectInEditor(projectId, editor.id);
      onOpened?.(editor.name);
    } catch (e) {
      onError?.(formatEditorError(e));
    } finally {
      setBusy(false);
    }
  }

  async function handleMissingOrUnloadedClick() {
    if (!hasTauriBridge()) {
      onError?.("Opening an IDE requires the LocalDev Studio desktop app.");
      return;
    }
    setBusy(true);
    try {
      const detected = await listInstalledEditors();
      setEditors(detected);
      if (detected.length === 0) {
        onError?.(NO_EDITOR_MESSAGE);
        return;
      }
      if (detected.length === 1) {
        await openProjectInEditor(projectId, detected[0].id);
        onOpened?.(detected[0].name);
        return;
      }
      setOpen(true);
    } catch (e) {
      onError?.(formatEditorError(e));
    } finally {
      setBusy(false);
    }
  }

  const buttonClass = `ld-btn ${compact ? "px-2 py-1 text-[11px]" : "px-2.5 py-1 text-[11.5px]"}`;

  if (editors.length === 0) {
    return (
      <button
        type="button"
        disabled={busy}
        onClick={() => void handleMissingOrUnloadedClick()}
        title="No supported editor (VS Code, Cursor, PhpStorm, Antigravity) detected — click to re-check"
        className={buttonClass}
      >
        <Code2 className="h-3 w-3" />
        IDE
      </button>
    );
  }

  if (editors.length === 1) {
    return (
      <button
        type="button"
        disabled={busy}
        onClick={() => void launch(editors[0])}
        title={`Open in ${editors[0].name}`}
        className={buttonClass}
      >
        <Code2 className="h-3 w-3" />
        {compact ? "IDE" : editors[0].name}
      </button>
    );
  }

  return (
    <div ref={menuRef} className="relative inline-block">
      <button
        type="button"
        disabled={busy}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        title="Choose an installed editor"
        className={buttonClass}
      >
        <Code2 className="h-3 w-3" />
        {compact ? "IDE" : "Open in IDE"}
        <ChevronDown className="h-3 w-3 opacity-70" />
      </button>
      {open && (
        <div
          role="menu"
          className="ld-card absolute right-0 top-[calc(100%+4px)] z-30 min-w-[180px] py-1 shadow-lg"
        >
          {editors.map((ed) => (
            <button
              key={ed.id}
              type="button"
              role="menuitem"
              title={ed.executable_path}
              onClick={() => void launch(ed)}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
            >
              <Code2 className="h-3 w-3 shrink-0 text-slate-400" />
              <span className="truncate">{ed.name}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
