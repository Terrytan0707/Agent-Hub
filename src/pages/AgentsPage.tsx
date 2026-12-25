import { useEffect, useMemo, useState } from "react";
import {
  ArrowsClockwise,
  CaretDown,
  CaretRight,
  FolderOpen,
  PencilSimple,
  Plus,
  PuzzlePiece,
  Trash,
} from "@phosphor-icons/react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, AgentManifest, DetectedAgent, PluginEntry } from "../lib/api";
import { useHubStore } from "../lib/store";
import { ManifestEditorModal } from "../components/ManifestEditorModal";
import { Switch } from "../components/Switch";

export function AgentsPage() {
  const { report, refreshAgents, pushToast } = useHubStore();
  const [plugins, setPlugins] = useState<PluginEntry[]>([]);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [scanning, setScanning] = useState(false);
  const [editorOpen, setEditorOpen] = useState(false);
  const [editingManifest, setEditingManifest] = useState<AgentManifest | null>(null);
  const [remoteUrl, setRemoteUrl] = useState("");
  const [refreshingReg, setRefreshingReg] = useState(false);

  const loadPlugins = async () => {
    try {
      setPlugins(await api.listPlugins());
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    void loadPlugins();
    void api.getSharedConfig().then((c) => setRemoteUrl(c.remoteRegistryUrl)).catch(() => {});
  }, []);

  const pluginsByAgent = useMemo(() => {
    const map: Record<string, PluginEntry[]> = {};
    for (const p of plugins) {
      (map[p.agentId] ??= []).push(p);
    }
    return map;
  }, [plugins]);

  const handleRescan = async () => {
    setScanning(true);
    try {
      await Promise.all([refreshAgents(), loadPlugins()]);
      pushToast("success", "已刷新");
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setScanning(false);
    }
  };

  const toggleAutoSkill = async (a: DetectedAgent, checked: boolean) => {
    try {
      await api.updateLocalAgent(a.manifest.id, {
        ...a.localOverride,
        enabled: a.active,
        autoDistributeSkills: checked,
      });
      await refreshAgents();
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const archiveGhost = async (a: DetectedAgent) => {
    try {
      await api.updateLocalAgent(a.manifest.id, {
        ...a.localOverride,
        enabled: false,
        archived: true,
        autoDistributeSkills: false,
      });
      await refreshAgents();
      pushToast("success", `已移除 ${a.manifest.displayName}`);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleInstallPlugin = async (agentId: string) => {
    try {
      const selected = await open({ directory: true, title: "选择插件目录" });
      if (!selected || Array.isArray(selected)) return;
      await api.installPluginDir(agentId, selected);
      await loadPlugins();
      pushToast("success", "插件已安装");
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const capLabels = (m: AgentManifest) => {
    const list: string[] = [];
    if (m.capabilities.skills) list.push("Skills");
    if (m.capabilities.mcp) list.push("MCP");
    if (m.capabilities.hooks) list.push("Hooks");
    if (m.capabilities.memory) list.push("提示词");
    if (m.capabilities.plugins) list.push("Plugins");
    return list;
  };

  const active = report?.active ?? [];
  const ghosts = report?.uninstalledGhosts ?? [];
  const unknowns = report?.unknownCandidates ?? [];
  const templates = report?.availableTemplates ?? [];

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <h1 className="text-lg font-semibold">智能体</h1>
        <div className="flex items-center gap-2">
          <button className="btn btn-sm" onClick={handleRescan} disabled={scanning}>
            <ArrowsClockwise size={14} className={scanning ? "animate-spin" : ""} /> 重新扫描
          </button>
          <button
            className="btn btn-primary btn-sm"
            onClick={() => {
              setEditingManifest(null);
              setEditorOpen(true);
            }}
          >
            <Plus size={14} /> 添加
          </button>
        </div>
      </div>

      {/* Active Agents */}
      {active.length === 0 ? (
        <div className="card p-6 text-center text-sm" style={{ color: "var(--text-muted)" }}>
          未检测到已安装的智能体
        </div>
      ) : (
        <div className="space-y-2">
          {active.map((a) => {
            const id = a.manifest.id;
            const agentPlugins = pluginsByAgent[id] ?? [];
            const isOpen = !!expanded[id];
            const hasPluginsCap = !!a.manifest.capabilities.plugins;
            return (
              <div key={id} className="card overflow-hidden">
                <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <button
                    type="button"
                    className="flex min-w-0 flex-1 items-center gap-2.5 border-0 bg-transparent p-0 text-left"
                    style={{ color: "var(--text)", cursor: "pointer" }}
                    onClick={() => setExpanded((prev) => ({ ...prev, [id]: !prev[id] }))}
                  >
                    <span style={{ color: "var(--text-muted)" }}>
                      {isOpen ? <CaretDown size={14} /> : <CaretRight size={14} />}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold">{a.manifest.displayName}</span>
                        <span className="badge" style={{ background: "var(--success-soft)", color: "var(--success)" }}>
                          已安装
                        </span>
                        {hasPluginsCap && agentPlugins.length > 0 && (
                          <span className="badge" style={{ background: "var(--surface-elevated)", color: "var(--text-muted)" }}>
                            <PuzzlePiece size={11} /> {agentPlugins.length} 插件
                          </span>
                        )}
                      </div>
                      <div className="mt-1 flex flex-wrap gap-1.5">
                        {capLabels(a.manifest).map((c) => (
                          <span
                            key={c}
                            className="text-[11px]"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {c}
                          </span>
                        ))}
                      </div>
                    </div>
                  </button>

                  <div className="flex items-center gap-3">
                    {a.manifest.capabilities.skills && (
                      <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-muted)" }}>
                        <span>自动分发 Skills</span>
                        <Switch
                          checked={a.autoDistributeSkills}
                          onChange={(v) => void toggleAutoSkill(a, v)}
                        />
                      </label>
                    )}
                    <button
                      className="btn btn-ghost btn-sm"
                      title="编辑配置规则"
                      onClick={() => {
                        setEditingManifest(a.manifest);
                        setEditorOpen(true);
                      }}
                    >
                      <PencilSimple size={14} />
                    </button>
                  </div>
                </div>

                {isOpen && (
                  <div
                    className="space-y-3 border-t px-4 py-3 text-xs"
                    style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                  >
                    {a.evidence.length > 0 && (
                      <div className="space-y-1">
                        <div className="font-medium" style={{ color: "var(--text-muted)" }}>
                          识别路径
                        </div>
                        <div className="space-y-0.5 font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                          {a.evidence.map((ev, i) => (
                            <div key={i} className="truncate">{ev}</div>
                          ))}
                        </div>
                      </div>
                    )}

                    {hasPluginsCap && (
                      <div className="space-y-2">
                        <div className="flex items-center justify-between">
                          <span className="font-medium" style={{ color: "var(--text-muted)" }}>
                            独立插件（{agentPlugins.length}）
                          </span>
                          <button className="btn btn-sm" onClick={() => void handleInstallPlugin(id)}>
                            <FolderOpen size={13} /> 安装目录
                          </button>
                        </div>
                        {agentPlugins.length === 0 ? (
                          <div style={{ color: "var(--text-muted)" }}>暂无已安装插件</div>
                        ) : (
                          <div className="space-y-1.5">
                            {agentPlugins.map((p) => (
                              <div
                                key={`${p.agentId}-${p.id}`}
                                className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2"
                                style={{ background: "var(--surface)", borderColor: "var(--border)" }}
                              >
                                <div className="min-w-0 flex-1">
                                  <div className="truncate font-medium" style={{ color: "var(--text)" }}>
                                    {p.name}
                                  </div>
                                  <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                                    {p.path}
                                  </div>
                                </div>
                                <div className="flex items-center gap-2">
                                  <Switch
                                    checked={p.enabled}
                                    onChange={async (en) => {
                                      try {
                                        await api.togglePlugin(p.agentId, p.id, en);
                                        await loadPlugins();
                                      } catch (e) {
                                        pushToast("error", String(e));
                                      }
                                    }}
                                  />
                                  <button
                                    className="btn btn-danger btn-sm p-1.5"
                                    title="卸载"
                                    onClick={async () => {
                                      try {
                                        await api.uninstallPlugin(p.agentId, p.id);
                                        await loadPlugins();
                                        pushToast("success", "已卸载");
                                      } catch (e) {
                                        pushToast("error", String(e));
                                      }
                                    }}
                                  >
                                    <Trash size={13} />
                                  </button>
                                </div>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Uninstalled Ghosts */}
      {ghosts.length > 0 && (
        <div className="card space-y-2 p-3.5" style={{ borderColor: "var(--warning)" }}>
          <div className="text-xs font-medium" style={{ color: "var(--warning)" }}>
            已卸载残留（{ghosts.length}）
          </div>
          <div className="flex flex-wrap gap-2">
            {ghosts.map((g) => (
              <div
                key={g.manifest.id}
                className="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs"
                style={{ borderColor: "var(--border)", background: "var(--bg)" }}
              >
                <span>{g.manifest.displayName}</span>
                <button className="btn btn-danger btn-sm" onClick={() => void archiveGhost(g)}>
                  清理
                </button>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Unknown Candidates */}
      {unknowns.length > 0 && (
        <details className="fold">
          <summary>发现未登记工具（{unknowns.length}）</summary>
          <div className="space-y-2 p-3">
            {unknowns.map((u) => (
              <div
                key={u.id}
                className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                style={{ borderColor: "var(--border)", background: "var(--bg)" }}
              >
                <div className="min-w-0 flex-1">
                  <div className="font-medium">{u.suggestedManifest.displayName}</div>
                  <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {u.dir}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    className="btn btn-sm"
                    onClick={() => {
                      setEditingManifest(u.suggestedManifest);
                      setEditorOpen(true);
                    }}
                  >
                    收录
                  </button>
                  <button
                    className="btn btn-ghost btn-sm"
                    onClick={async () => {
                      await api.ignoreCandidate(u.id);
                      await refreshAgents();
                    }}
                  >
                    忽略
                  </button>
                </div>
              </div>
            ))}
          </div>
        </details>
      )}

      {/* Collapsed Templates */}
      {templates.length > 0 && (
        <details className="fold">
          <summary>未安装模板（{templates.length}）</summary>
          <div className="flex flex-wrap gap-2 p-3">
            {templates.map((t) => (
              <span
                key={t.manifest.id}
                className="rounded-lg border px-2.5 py-1 text-xs"
                style={{ borderColor: "var(--border)", color: "var(--text-muted)" }}
              >
                {t.manifest.displayName}
              </span>
            ))}
          </div>
        </details>
      )}

      {/* Collapsed Remote Registry */}
      <details className="fold">
        <summary>远程智能体清单</summary>
        <div className="flex items-center gap-2 p-3">
          <input
            className="input"
            placeholder="https://.../registry.json"
            value={remoteUrl}
            onChange={(e) => setRemoteUrl(e.target.value)}
          />
          <button
            className="btn btn-sm"
            disabled={refreshingReg || !remoteUrl.trim()}
            onClick={async () => {
              setRefreshingReg(true);
              try {
                const n = await api.refreshRemoteRegistry(remoteUrl.trim());
                const shared = await api.getSharedConfig();
                await api.saveSharedConfig({ ...shared, remoteRegistryUrl: remoteUrl.trim() });
                await refreshAgents();
                pushToast("success", `已更新 ${n} 个清单`);
              } catch (e) {
                pushToast("error", String(e));
              } finally {
                setRefreshingReg(false);
              }
            }}
          >
            拉取
          </button>
        </div>
      </details>

      <ManifestEditorModal
        open={editorOpen}
        initial={editingManifest}
        onClose={() => setEditorOpen(false)}
        onSave={async (m) => {
          await api.saveManifest(m);
          await refreshAgents();
          pushToast("success", `已保存 ${m.displayName}`);
        }}
      />
    </div>
  );
}
