import { useEffect, useState } from "react";
import { Code2 } from "lucide-react";
import { hasTauriBridge } from "../api/client";
import { listInstalledEditors, openProjectInEditor } from "../api/projects";
import type { DetectedEditor } from "../types/projects";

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

  async function launch(editor: DetectedEditor) {
    setOpen(false);
    try {
      await openProjectInEditor(projectId, editor.id);
      onOpened?.(editor.name);
    } catch (e) {
      onError?.(String(e));
    }
  }

  if (editors.length === 0) {
    return (
      <button
        type="button"
        disabled
        title="No supported editor (VS Code, Cursor, PhpStorm, Antigravity) detected"
        className={`ld-btn ${compact ? "px-2 py-1 text-[11px]" : "px-2.5 py-1 text-[11.5px]"}`}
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
        onClick={() => void launch(editors[0])}
        title={`Open in ${editors[0].name}`}
        className={`ld-btn ${compact ? "px-2 py-1 text-[11px]" : "px-2.5 py-1 text-[11.5px]"}`}
      >
        <Code2 className="h-3 w-3" />
        {compact ? "IDE" : editors[0].name}
      </button>
    );
  }

  return (
    <div className="relative inline-block">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`ld-btn ${compact ? "px-2 py-1 text-[11px]" : "px-2.5 py-1 text-[11.5px]"}`}
      >
        <Code2 className="h-3 w-3" />
        {compact ? "IDE" : "Open in IDE"}
      </button>
      {open && (
        <div
          role="menu"
          className="ld-card absolute right-0 top-[calc(100%+4px)] z-30 min-w-[168px] py-1 shadow-lg"
        >
          {editors.map((ed) => (
            <button
              key={ed.id}
              type="button"
              role="menuitem"
              onClick={() => void launch(ed)}
              className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[11.5px] hover:bg-[var(--ld-bg-hover)] cursor-pointer"
            >
              <Code2 className="h-3 w-3 text-slate-400" />
              {ed.name}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
