import { X, Check, WarningCircle } from "@phosphor-icons/react";
import { DiffPreview } from "../lib/api";

interface Props {
  open: boolean;
  title: string;
  diff: DiffPreview | null;
  applying?: boolean;
  onClose: () => void;
  onConfirm: () => void;
}

export function DiffPreviewModal({ open, title, diff, applying, onClose, onConfirm }: Props) {
  if (!open || !diff) return null;
  const lines = diff.unifiedDiff ? diff.unifiedDiff.split("\n") : [];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div className="card flex max-h-[82vh] w-full max-w-3xl flex-col overflow-hidden">
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          <div>
            <h3 className="text-sm font-semibold">{title}</h3>
            <p className="text-xs" style={{ color: "var(--text-muted)" }}>
              {diff.targetPath}
            </p>
          </div>
          <button className="btn" onClick={onClose} aria-label="Close">
            <X size={15} />
          </button>
        </div>
        <div className="flex-1 overflow-auto p-4 font-mono text-xs leading-relaxed">
          {!diff.hasChanges ? (
            <div className="flex items-center gap-2 py-8 text-sm" style={{ color: "var(--text-muted)" }}>
              <WarningCircle size={18} /> 文件内容已是最新，无需改动。
            </div>
          ) : (
            <div className="rounded-lg border p-2" style={{ borderColor: "var(--border)", background: "var(--bg)" }}>
              {lines.map((line, i) => {
                const cls =
                  line.startsWith("+") && !line.startsWith("+++")
                    ? "diff-add"
                    : line.startsWith("-") && !line.startsWith("---")
                      ? "diff-del"
                      : "";
                return (
                  <pre key={i} className={`m-0 whitespace-pre-wrap px-2 py-0.5 ${cls}`}>
                    {line || " "}
                  </pre>
                );
              })}
            </div>
          )}
        </div>
        <div
          className="flex items-center justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          <button className="btn" onClick={onClose}>
            取消
          </button>
          <button
            className="btn btn-primary"
            disabled={!diff.hasChanges || applying}
            onClick={onConfirm}
          >
            <Check size={15} /> {applying ? "写入中..." : "备份并应用变更"}
          </button>
        </div>
      </div>
    </div>
  );
}
