import { useEffect, useState } from "react";
import { X, FloppyDisk } from "@phosphor-icons/react";
import { AgentManifest } from "../lib/api";

interface Props {
  open: boolean;
  initial: AgentManifest | null;
  onClose: () => void;
  onSave: (manifest: AgentManifest) => Promise<void>;
}

const TEMPLATE_MANIFEST: AgentManifest = {
  id: "my-agent",
  displayName: "My Custom Agent",
  vendor: "Custom",
  description: "Declarative agent manifest",
  homepage: "",
  detect: { dirs: ["~/.my-agent"], files: [], binaries: [], envVars: [] },
  capabilities: {
    skills: { scanDirs: ["~/.my-agent/skills"], pushDir: "~/.my-agent/skills" },
    mcp: { driver: "json-map", path: "~/.my-agent/mcp.json", rootKey: "mcpServers", schemaPreset: "standard" },
    memory: { mainFile: "~/.my-agent/AGENTS.md", rulesDir: "~/.my-agent/rules" },
  },
  isCustom: true,
};

export function ManifestEditorModal({ open, initial, onClose, onSave }: Props) {
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open) {
      setText(JSON.stringify(initial ?? TEMPLATE_MANIFEST, null, 2));
      setError("");
    }
  }, [open, initial]);

  if (!open) return null;

  const handleSave = async () => {
    try {
      const parsed = JSON.parse(text) as AgentManifest;
      setSaving(true);
      await onSave(parsed);
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div className="card flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden">
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          <div>
            <h3 className="text-sm font-semibold">
              {initial ? `编辑：${initial.displayName}` : "新增智能体"}
            </h3>
          </div>
          <button className="btn" onClick={onClose}>
            <X size={15} />
          </button>
        </div>
        <div className="flex-1 overflow-auto p-4">
          <textarea
            className="textarea h-96 font-mono text-xs leading-relaxed"
            value={text}
            onChange={(e) => setText(e.target.value)}
            spellCheck={false}
          />
          {error && (
            <p className="mt-2 text-xs" style={{ color: "var(--danger)" }}>
              {error}
            </p>
          )}
        </div>
        <div
          className="flex items-center justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          <button className="btn" onClick={onClose}>
            取消
          </button>
          <button className="btn btn-primary" disabled={saving} onClick={handleSave}>
            <FloppyDisk size={15} /> {saving ? "保存中..." : "保存清单"}
          </button>
        </div>
      </div>
    </div>
  );
}
