import { useEffect, useRef, useState } from "react";
import { Check } from "@phosphor-icons/react";
import { ACCENT_PRESETS, DEFAULT_ACCENT, normalizeHex } from "../lib/accent";
import { useHubStore } from "../lib/store";

export function AccentPicker() {
  const { accentColor, setAccentColor } = useHubStore();
  const [open, setOpen] = useState(false);
  const [hexDraft, setHexDraft] = useState(accentColor);
  const rootRef = useRef<HTMLDivElement>(null);
  const saveTimer = useRef<number | null>(null);

  useEffect(() => {
    setHexDraft(accentColor);
  }, [accentColor]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  useEffect(() => {
    return () => {
      if (saveTimer.current != null) window.clearTimeout(saveTimer.current);
    };
  }, []);

  const schedulePersist = (hex: string) => {
    setHexDraft(hex);
    void setAccentColor(hex, false);
    if (saveTimer.current != null) window.clearTimeout(saveTimer.current);
    saveTimer.current = window.setTimeout(() => {
      void setAccentColor(hex, true);
    }, 240);
  };

  const commitHex = () => {
    const norm = normalizeHex(hexDraft);
    if (norm) {
      void setAccentColor(norm, true);
      setHexDraft(norm);
    } else {
      setHexDraft(accentColor);
    }
  };

  return (
    <div ref={rootRef} className="relative inline-flex">
      <button
        type="button"
        className="btn btn-ghost btn-sm p-1.5"
        title="强调色"
        onClick={() => setOpen((v) => !v)}
        aria-label="选择强调色"
      >
        <span
          className="block h-3.5 w-3.5 rounded-full border"
          style={{
            background: "var(--accent-strong)",
            borderColor: "var(--border-strong)",
          }}
        />
      </button>

      {open && (
        <div
          className="card floating-shadow absolute top-full left-0 z-50 mt-1.5 w-52 space-y-2.5 rounded-lg p-3"
          style={{ background: "var(--surface-elevated)", borderColor: "var(--border)" }}
        >
          <div className="grid grid-cols-4 gap-2">
            {ACCENT_PRESETS.map((p) => {
              const active = accentColor.toLowerCase() === p.hex.toLowerCase();
              return (
                <button
                  key={p.hex}
                  type="button"
                  title={p.name}
                  onClick={() => void setAccentColor(p.hex, true)}
                  className="flex h-7 w-7 items-center justify-center rounded-full border-0 transition-transform hover:scale-110"
                  style={{
                    background: p.hex,
                    cursor: "pointer",
                    boxShadow: active ? `0 0 0 2px var(--surface-elevated), 0 0 0 3.5px ${p.hex}` : "none",
                  }}
                >
                  {active && <Check size={13} weight="bold" color="#ffffff" />}
                </button>
              );
            })}
          </div>

          <div className="flex items-center gap-1.5 border-t pt-2.5" style={{ borderColor: "var(--border)" }}>
            <input
              type="color"
              value={accentColor}
              onInput={(e) => schedulePersist((e.target as HTMLInputElement).value)}
              onChange={(e) => schedulePersist(e.target.value)}
              className="h-7 w-8 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0"
              title="自定义取色"
            />
            <input
              className="input h-7 flex-1 px-2 font-mono text-[11.5px]"
              value={hexDraft}
              onChange={(e) => setHexDraft(e.target.value)}
              onBlur={commitHex}
              onKeyDown={(e) => {
                if (e.key === "Enter") commitHex();
              }}
              placeholder="#10b981"
            />
          </div>

          <div className="flex justify-end">
            <button
              type="button"
              className="btn btn-ghost btn-sm px-2 py-0.5 text-[11px]"
              onClick={() => void setAccentColor(DEFAULT_ACCENT, true)}
            >
              恢复默认
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
