import { useEffect, useMemo, useState } from "react";
import {
  ArrowsClockwise,
  ClockCounterClockwise,
  DownloadSimple,
  Eye,
  MagnifyingGlass,
  PaperPlaneTilt,
  PencilSimple,
  Plus,
  Power,
  ShareNetwork,
  SortAscending,
  SortDescending,
  Trash,
  X,
} from "@phosphor-icons/react";
import {
  api,
  BackupEntry,
  DiffPreview,
  DiscoveredExternalMcp,
  McpMatrixRow,
  McpServerEntry,
} from "../lib/api";
import { useHubStore } from "../lib/store";
import { DiffPreviewModal } from "../components/DiffPreviewModal";
import { AgentIcon } from "../components/AgentIcon";
import { Select } from "../components/Select";
import { Switch } from "../components/Switch";

type Tab = "matrix" | "external";

interface KvRow {
  key: string;
  value: string;
}

interface EditorDraft {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  transport: "stdio" | "http" | "sse";
  command: string;
  argsText: string;
  url: string;
  rows: KvRow[];
  isNew: boolean;
}

function buildDraftFromRow(row: McpMatrixRow): EditorDraft {
  const spec = row.entry.spec ?? {};
  const transport = (row.transport === "http" || row.transport === "sse" ? row.transport : "stdio") as
    | "stdio"
    | "http"
    | "sse";
  const command = typeof spec.command === "string" ? spec.command : "";
  const args = Array.isArray(spec.args) ? spec.args.map(String) : [];
  const url = typeof spec.url === "string" ? spec.url : "";
  const section = transport === "stdio" ? "env" : "headers";
  const rawMap = (spec[section] && typeof spec[section] === "object"
    ? (spec[section] as Record<string, unknown>)
    : {}) as Record<string, unknown>;

  const rows: KvRow[] = Object.entries(rawMap).map(([key, v]) => ({
    key,
    value: typeof v === "string" ? v : String(v ?? ""),
  }));

  return {
    id: row.entry.id,
    name: row.entry.name,
    description: row.entry.description,
    enabled: row.entry.enabled,
    transport,
    command,
    argsText: args.join("\n"),
    url,
    rows,
    isNew: false,
  };
}

export function McpPage() {
  const { report, refreshAgents, pushToast } = useHubStore();
  const [tab, setTab] = useState<Tab>("matrix");
  const [rows, setRows] = useState<McpMatrixRow[]>([]);
  const [external, setExternal] = useState<DiscoveredExternalMcp[]>([]);
  const [backups, setBackups] = useState<BackupEntry[]>([]);
  const [search, setSearch] = useState("");
  const [sortOrder, setSortOrder] = useState<"asc" | "desc">("asc");
  const [busy, setBusy] = useState(false);

  // Snippet panel
  const [adding, setAdding] = useState(false);
  const [snippet, setSnippet] = useState("");

  // Edit & Secrets modal
  const [draft, setDraft] = useState<EditorDraft | null>(null);
  const [savingDraft, setSavingDraft] = useState(false);

  // Single-card distribution modal
  const [distRowId, setDistRowId] = useState<string | null>(null);

  // Delete confirm modal
  const [deleteTarget, setDeleteTarget] = useState<McpMatrixRow | null>(null);
  const [deleteWithAgents, setDeleteWithAgents] = useState(true);

  // Diff modal
  const [diffOpen, setDiffOpen] = useState(false);
  const [diff, setDiff] = useState<DiffPreview | null>(null);
  const [pendingApply, setPendingApply] = useState<{
    agentId: string;
    serverId: string;
    remove: boolean;
  } | null>(null);

  const activeAgents = (report?.active ?? []).filter((a) => !!a.manifest.capabilities.mcp);
  const enabledPolicyCount = activeAgents.filter((a) => a.localOverride.autoDistributeMcp !== false).length;

  const loadMatrix = async () => {
    try {
      setRows(await api.listMcpMatrix());
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const loadExternal = async () => {
    try {
      setExternal(await api.scanAllExternalMcps());
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const loadBackups = async () => {
    try {
      setBackups(await api.listBackups("mcp"));
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    void Promise.all([loadMatrix(), loadExternal(), loadBackups()]);
  }, []);

  const refreshAll = async () => {
    setBusy(true);
    try {
      await Promise.all([loadMatrix(), loadExternal(), loadBackups()]);
    } finally {
      setBusy(false);
    }
  };

  const visibleRows = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = rows.filter((r) => {
      if (!q) return true;
      return (
        r.entry.name.toLowerCase().includes(q) ||
        r.entry.id.toLowerCase().includes(q) ||
        r.entry.description.toLowerCase().includes(q) ||
        r.summary.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const cmp = a.entry.name.localeCompare(b.entry.name, "zh-CN", { sensitivity: "base" });
      return sortOrder === "asc" ? cmp : -cmp;
    });
  }, [rows, search, sortOrder]);

  const distRow = useMemo(
    () => (distRowId ? rows.find((r) => r.entry.id === distRowId) ?? null : null),
    [rows, distRowId],
  );

  const handleToggleAgent = async (row: McpMatrixRow, agentId: string, currentlySynced: boolean) => {
    setBusy(true);
    try {
      await api.applyMcp(agentId, row.entry.id, currentlySynced ? null : row.entry);
      await Promise.all([loadMatrix(), loadBackups()]);
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handlePreview = async (row: McpMatrixRow, agentId: string, remove: boolean) => {
    try {
      const d = await api.previewMcp(agentId, row.entry.id, remove ? null : row.entry);
      setDiff(d);
      setPendingApply({ agentId, serverId: row.entry.id, remove });
      setDiffOpen(true);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleSaveDraft = async () => {
    if (!draft) return;
    const id = draft.id.trim() || draft.name.trim().toLowerCase().replace(/[^a-z0-9\-_]+/g, "-");
    if (!id) return;
    setSavingDraft(true);
    try {
      const sectionKey = draft.transport === "stdio" ? "env" : "headers";
      const kvMap: Record<string, string> = {};
      for (const r of draft.rows) {
        const k = r.key.trim();
        if (!k) continue;
        kvMap[k] = r.value;
      }

      const spec: Record<string, unknown> = { type: draft.transport };
      if (draft.transport === "stdio") {
        spec.command = draft.command.trim();
        const args = draft.argsText
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter(Boolean);
        if (args.length > 0) spec.args = args;
      } else {
        spec.url = draft.url.trim();
      }
      if (Object.keys(kvMap).length > 0) {
        spec[sectionKey] = kvMap;
      }

      const entry: McpServerEntry = {
        id,
        name: draft.name.trim() || id,
        description: draft.description.trim(),
        tags: [],
        spec,
        enabled: draft.enabled,
        targetAgents: [],
      };
      await api.upsertMcp(entry);
      setDraft(null);
      await refreshAll();
      pushToast("success", "已保存");
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setSavingDraft(false);
    }
  };

  const newExtCount = external.filter((e) => !e.inHub).length;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">MCP</h1>
          <div className="seg">
            <button data-active={tab === "matrix"} onClick={() => setTab("matrix")}>
              服务库 ({rows.length})
            </button>
            <button data-active={tab === "external"} onClick={() => setTab("external")}>
              本机发现 {newExtCount > 0 ? `(${newExtCount})` : ""}
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button className="btn btn-sm" onClick={() => setAdding((v) => !v)}>
            <Plus size={14} /> 粘贴添加
          </button>
          <button
            className="btn btn-primary btn-sm"
            disabled={busy || rows.length === 0}
            onClick={async () => {
              setBusy(true);
              try {
                const r = await api.distributeAllMcps();
                pushToast(
                  r.errors.length > 0 ? "info" : "success",
                  r.errors.length > 0
                    ? `已同步 ${r.applied} 项，提示：${r.errors[0]}`
                    : `已同步 ${r.applied} 项`,
                );
                await Promise.all([loadMatrix(), loadBackups()]);
              } catch (e) {
                pushToast("error", String(e));
              } finally {
                setBusy(false);
              }
            }}
          >
            <PaperPlaneTilt size={14} /> 一键全端分发
          </button>
        </div>
      </div>

      {adding && (
        <div className="card space-y-2.5 p-3.5">
          <textarea
            className="textarea h-32 font-mono text-xs"
            placeholder='粘贴 JSON 配置片段，如 {"mcpServers": {"github": {"command": "npx", "args": [...]}}}'
            value={snippet}
            onChange={(e) => setSnippet(e.target.value)}
            spellCheck={false}
          />
          <div className="flex justify-end gap-2">
            <button className="btn btn-sm" onClick={() => setAdding(false)}>
              取消
            </button>
            <button
              className="btn btn-primary btn-sm"
              disabled={!snippet.trim()}
              onClick={async () => {
                try {
                  const entries = await api.parseMcpSnippet(snippet);
                  for (const e of entries) {
                    await api.adoptMcp(e);
                  }
                  setSnippet("");
                  setAdding(false);
                  await refreshAll();
                  pushToast("success", `已入库 ${entries.length} 个 MCP`);
                } catch (e) {
                  pushToast("error", String(e));
                }
              }}
            >
              解析入库
            </button>
          </div>
        </div>
      )}

      {tab === "matrix" && (
        <div className="space-y-3">
          {/* Search + Sort + Count */}
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-[200px] flex-1 max-w-md">
              <MagnifyingGlass
                size={14}
                className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2"
                style={{ color: "var(--text-muted)" }}
              />
              <input
                className="input h-8 pl-8 text-xs"
                placeholder="搜索名称、描述、命令或 URL..."
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
            <div className="seg">
              <button data-active={sortOrder === "asc"} onClick={() => setSortOrder("asc")}>
                <span className="inline-flex items-center gap-1">
                  <SortAscending size={13} /> A-Z
                </span>
              </button>
              <button data-active={sortOrder === "desc"} onClick={() => setSortOrder("desc")}>
                <span className="inline-flex items-center gap-1">
                  <SortDescending size={13} /> Z-A
                </span>
              </button>
            </div>
            <span className="text-xs" style={{ color: "var(--text-muted)" }}>
              共 {visibleRows.length} 个 MCP
            </span>
          </div>

          {/* Collapsible Agent Auto-Sync Policy */}
          {activeAgents.length > 0 && (
            <details className="fold">
              <summary>
                <span className="flex items-center gap-2">
                  <span>智能体同步策略</span>
                  <span
                    className="badge"
                    style={{ background: "var(--surface-elevated)", color: "var(--text-muted)" }}
                  >
                    已开启 {enabledPolicyCount}/{activeAgents.length}
                  </span>
                </span>
              </summary>
              <div className="grid gap-2 p-3 sm:grid-cols-2 lg:grid-cols-3">
                {activeAgents.map((a) => {
                  const enabled = a.localOverride.autoDistributeMcp !== false;
                  return (
                    <div
                      key={a.manifest.id}
                      className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs"
                      style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                    >
                      <div className="flex items-center gap-2">
                        <AgentIcon agentId={a.manifest.id} displayName={a.manifest.displayName} size={18} />
                        <span className="font-medium">{a.manifest.displayName}</span>
                      </div>
                      <Switch
                        checked={enabled}
                        onChange={async (checked) => {
                          await api.updateLocalAgent(a.manifest.id, {
                            ...a.localOverride,
                            enabled: a.active,
                            autoDistributeMcp: checked,
                          });
                          await refreshAgents();
                        }}
                      />
                    </div>
                  );
                })}
              </div>
            </details>
          )}

          {/* Responsive 2-3 Column MCP Card Grid */}
          {visibleRows.length === 0 ? (
            <div className="card space-y-2 p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              <div>{rows.length === 0 ? "服务库暂无 MCP" : "无匹配 MCP"}</div>
              {rows.length === 0 && newExtCount > 0 && (
                <button className="btn btn-primary btn-sm" onClick={() => setTab("external")}>
                  查看本机发现的 {newExtCount} 个 MCP
                </button>
              )}
            </div>
          ) : (
            <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
              {visibleRows.map((row) => {
                const syncedAgents = activeAgents.filter(
                  (a) => row.agentStatus[a.manifest.id] === "synced",
                );
                const enabled = row.entry.enabled;
                return (
                  <div
                    key={row.entry.id}
                    className="card flex flex-col justify-between gap-3 p-4 transition-colors"
                    style={{
                      borderColor: enabled ? "var(--border)" : "var(--border)",
                      opacity: enabled ? 1 : 0.78,
                    }}
                  >
                    <div className="space-y-2.5">
                      {/* Row 1: Badges + Synced Agent Icons */}
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className="badge font-mono uppercase"
                            style={{ background: "var(--accent-soft)", color: "var(--accent)" }}
                          >
                            {row.transport}
                          </span>
                          <span
                            className="badge"
                            style={
                              enabled
                                ? { background: "var(--success-soft)", color: "var(--success)" }
                                : { background: "var(--surface-elevated)", color: "var(--text-muted)" }
                            }
                          >
                            {enabled ? "参与分发" : "已暂停分发"}
                          </span>
                        </div>

                        {syncedAgents.length > 0 && (
                          <div className="flex shrink-0 items-center gap-1">
                            {syncedAgents.map((a) => (
                              <AgentIcon
                                key={a.manifest.id}
                                agentId={a.manifest.id}
                                displayName={a.manifest.displayName}
                                size={18}
                              />
                            ))}
                          </div>
                        )}
                      </div>

                      {/* Row 2: Name + Description */}
                      <button
                        type="button"
                        onClick={() => setDraft(buildDraftFromRow(row))}
                        className="block w-full border-0 bg-transparent p-0 text-left"
                        style={{ color: "var(--text)", cursor: "pointer" }}
                      >
                        <div className="truncate text-[14.5px] font-semibold">{row.entry.name}</div>
                        {row.entry.description && (
                          <div
                            className="mt-0.5 line-clamp-1 text-xs"
                            style={{ color: "var(--text-muted)" }}
                          >
                            {row.entry.description}
                          </div>
                        )}
                      </button>

                      {/* Row 3: Command / URL Pill */}
                      <div
                        className="truncate rounded-lg border px-2.5 py-1.5 font-mono text-[11.5px]"
                        style={{
                          background: "var(--bg)",
                          borderColor: "var(--border)",
                          color: "var(--text-muted)",
                        }}
                        title={row.summary}
                      >
                        {row.summary || "—"}
                      </div>

                      {/* Row 4: Env / Header Field Pills (capped at 4 so cards stay uniform) */}
                      {row.fields.length > 0 && (() => {
                        const shown = row.fields.slice(0, 4);
                        const hiddenCount = row.fields.length - shown.length;
                        return (
                          <div className="flex flex-wrap gap-1.5">
                            {shown.map((f) => (
                              <button
                                key={`${f.kind}-${f.key}`}
                                type="button"
                                onClick={() => setDraft(buildDraftFromRow(row))}
                                className="inline-flex max-w-[160px] items-center gap-1 rounded-md border px-2 py-0.5 font-mono text-[10.5px]"
                                style={{
                                  background: "var(--bg)",
                                  borderColor: "var(--border)",
                                  color: "var(--text-muted)",
                                  cursor: "pointer",
                                }}
                                title={f.kind === "header" ? `请求头：${f.key}` : `环境变量：${f.key}`}
                              >
                                <span className="truncate">{f.key}</span>
                              </button>
                            ))}
                            {hiddenCount > 0 && (
                              <button
                                type="button"
                                onClick={() => setDraft(buildDraftFromRow(row))}
                                className="inline-flex items-center rounded-md border px-2 py-0.5 font-mono text-[10.5px]"
                                style={{
                                  background: "var(--surface-elevated)",
                                  borderColor: "var(--border)",
                                  color: "var(--text-muted)",
                                  cursor: "pointer",
                                }}
                                title="点击查看全部环境变量 / 请求头"
                              >
                                +{hiddenCount}
                              </button>
                            )}
                          </div>
                        );
                      })()}
                    </div>

                    {/* Row 5: Footer Actions */}
                    <div
                      className="flex items-center justify-between gap-2 border-t pt-3"
                      style={{ borderColor: "var(--border)" }}
                    >
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setDistRowId(row.entry.id)}
                      >
                        <ShareNetwork size={13} /> 管理分发
                      </button>

                      <div
                        className="inline-flex items-center gap-0.5 rounded-lg border p-0.5"
                        style={{ background: "var(--bg)", borderColor: "var(--border)" }}
                      >
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm p-1.5"
                          title="编辑"
                          onClick={() => setDraft(buildDraftFromRow(row))}
                        >
                          <PencilSimple size={13} />
                        </button>
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm p-1.5"
                          title={enabled ? "暂停分发" : "恢复分发"}
                          onClick={async () => {
                            try {
                              await api.setMcpEnabled(row.entry.id, !enabled);
                              await loadMatrix();
                            } catch (e) {
                              pushToast("error", String(e));
                            }
                          }}
                        >
                          <Power
                            size={13}
                            weight={enabled ? "bold" : "regular"}
                            style={{ color: enabled ? "var(--success)" : "var(--text-muted)" }}
                          />
                        </button>
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm p-1.5"
                          title="删除"
                          onClick={() => {
                            setDeleteWithAgents(true);
                            setDeleteTarget(row);
                          }}
                        >
                          <Trash size={13} style={{ color: "var(--danger)" }} />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {backups.length > 0 && (
            <details className="fold">
              <summary>
                <span className="flex items-center gap-1.5">
                  <ClockCounterClockwise size={14} /> 回滚历史（{backups.length}）
                </span>
              </summary>
              <div className="space-y-1.5 p-3">
                {backups.slice(0, 12).map((b) => (
                  <div
                    key={b.id}
                    className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                    style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-mono text-[11px]">{b.targetPath}</div>
                      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {b.createdAt.slice(0, 19).replace("T", " ")}
                      </div>
                    </div>
                    <button
                      className="btn btn-sm"
                      onClick={async () => {
                        await api.restoreBackup(b.id);
                        await loadMatrix();
                        pushToast("success", "已回滚");
                      }}
                    >
                      恢复
                    </button>
                  </div>
                ))}
              </div>
            </details>
          )}
        </div>
      )}

      {tab === "external" && (
        <div className="space-y-2.5">
          <div className="flex items-center justify-end gap-2">
            <button className="btn btn-sm" onClick={refreshAll} disabled={busy}>
              <ArrowsClockwise size={13} className={busy ? "animate-spin" : ""} /> 刷新
            </button>
            <button
              className="btn btn-primary btn-sm"
              disabled={busy || newExtCount === 0}
              onClick={async () => {
                setBusy(true);
                try {
                  const n = await api.adoptAllMcps();
                  pushToast("success", `已入库 ${n} 个 MCP`);
                  await refreshAll();
                } catch (e) {
                  pushToast("error", String(e));
                } finally {
                  setBusy(false);
                }
              }}
            >
              <DownloadSimple size={13} /> 全部入库 ({newExtCount})
            </button>
          </div>
          {external.length === 0 ? (
            <div className="card p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              未在已安装智能体中发现 MCP
            </div>
          ) : (
            external.map((item, idx) => (
              <div
                key={`${item.agentId}-${item.entry.id}-${idx}`}
                className="card flex flex-wrap items-center justify-between gap-3 px-4 py-2.5"
              >
                <div className="flex items-center gap-2">
                  <AgentIcon agentId={item.agentId} size={18} />
                  <span className="text-sm font-medium">{item.entry.name}</span>
                  {item.inHub && (
                    <span className="badge" style={{ background: "var(--success-soft)", color: "var(--success)" }}>
                      已入库
                    </span>
                  )}
                </div>
                <button
                  className={item.inHub ? "btn btn-sm" : "btn btn-primary btn-sm"}
                  onClick={async () => {
                    await api.adoptMcp(item.entry);
                    await refreshAll();
                    pushToast("success", `已入库 ${item.entry.id}`);
                  }}
                >
                  {item.inHub ? "覆盖" : "入库"}
                </button>
              </div>
            ))
          )}
        </div>
      )}

      {/* Single-Card Distribution Modal */}
      {distRow && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setDistRowId(null)}
        >
          <div className="card w-full max-w-md space-y-3 p-4" onClick={(e) => e.stopPropagation()}>
            <div className="flex items-center justify-between">
              <div>
                <h3 className="text-sm font-semibold">{distRow.entry.name}</h3>
                <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  选择要同步的智能体
                </div>
              </div>
              <button className="btn btn-ghost btn-sm p-1" onClick={() => setDistRowId(null)}>
                <X size={15} />
              </button>
            </div>

            <div className="space-y-1.5">
              {activeAgents.map((a) => {
                const st = distRow.agentStatus[a.manifest.id] ?? "missing";
                const unsupported = st === "unsupported";
                const synced = st === "synced";
                return (
                  <div
                    key={a.manifest.id}
                    className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                    style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                  >
                    <div className="flex items-center gap-2">
                      <AgentIcon agentId={a.manifest.id} displayName={a.manifest.displayName} size={20} dim={unsupported} />
                      <span className="font-medium">{a.manifest.displayName}</span>
                    </div>
                    <div className="flex items-center gap-2">
                      {unsupported ? (
                        <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                          不支持此协议
                        </span>
                      ) : (
                        <>
                          <button
                            className="btn btn-ghost btn-sm p-1"
                            title="预览差异"
                            onClick={() => void handlePreview(distRow, a.manifest.id, synced)}
                          >
                            <Eye size={13} style={{ color: "var(--text-muted)" }} />
                          </button>
                          <Switch
                            checked={synced}
                            disabled={busy}
                            onChange={() => void handleToggleAgent(distRow, a.manifest.id, synced)}
                          />
                        </>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}

      {/* MCP Edit & Secrets Modal */}
      {draft && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setDraft(null)}
        >
          <div
            className="card flex max-h-[86vh] w-full max-w-xl flex-col overflow-hidden"
            onClick={(e) => e.stopPropagation()}
          >
            <div
              className="flex items-center justify-between border-b px-4 py-3"
              style={{ borderColor: "var(--border)" }}
            >
              <h3 className="text-sm font-semibold">{draft.isNew ? "新建 MCP" : `编辑 · ${draft.name}`}</h3>
              <button className="btn btn-ghost btn-sm p-1" onClick={() => setDraft(null)}>
                <X size={15} />
              </button>
            </div>

            <div className="flex-1 space-y-3 overflow-y-auto p-4 text-xs">
              <div className="grid gap-2.5 sm:grid-cols-2">
                <input
                  className="input"
                  placeholder="名称"
                  value={draft.name}
                  onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                />
                <Select
                  value={draft.transport}
                  onChange={(transport) => setDraft({ ...draft, transport })}
                  options={[
                    { value: "stdio", label: "STDIO（本地命令）" },
                    { value: "http", label: "HTTP（远程）" },
                    { value: "sse", label: "SSE（远程）" },
                  ]}
                />
              </div>

              <input
                className="input"
                placeholder="备注说明（可选）"
                value={draft.description}
                onChange={(e) => setDraft({ ...draft, description: e.target.value })}
              />

              {draft.transport === "stdio" ? (
                <div className="space-y-2">
                  <input
                    className="input font-mono text-xs"
                    placeholder="命令，如 npx 或 C:\...\node.exe"
                    value={draft.command}
                    onChange={(e) => setDraft({ ...draft, command: e.target.value })}
                  />
                  <textarea
                    className="textarea h-20 font-mono text-xs"
                    placeholder="参数（每行一个）"
                    value={draft.argsText}
                    onChange={(e) => setDraft({ ...draft, argsText: e.target.value })}
                    spellCheck={false}
                  />
                </div>
              ) : (
                <input
                  className="input font-mono text-xs"
                  placeholder="服务 URL，如 http://127.0.0.1:5556/mcp"
                  value={draft.url}
                  onChange={(e) => setDraft({ ...draft, url: e.target.value })}
                />
              )}

              <div className="space-y-2 border-t pt-3" style={{ borderColor: "var(--border)" }}>
                <div className="flex items-center justify-between">
                  <span className="font-medium" style={{ color: "var(--text-muted)" }}>
                    {draft.transport === "stdio" ? "环境变量 (Env)" : "请求头 (Headers)"}
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() =>
                      setDraft({
                        ...draft,
                        rows: [...draft.rows, { key: "", value: "" }],
                      })
                    }
                  >
                    <Plus size={12} /> 添加
                  </button>
                </div>

                {draft.rows.length === 0 ? (
                  <div className="py-2 text-center" style={{ color: "var(--text-muted)" }}>
                    暂无条目
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    {draft.rows.map((r, idx) => (
                      <div key={idx} className="flex items-center gap-1.5">
                        <input
                          className="input w-36 font-mono text-xs"
                          placeholder="KEY"
                          value={r.key}
                          onChange={(e) => {
                            const next = [...draft.rows];
                            next[idx] = { ...next[idx], key: e.target.value };
                            setDraft({ ...draft, rows: next });
                          }}
                        />
                        <input
                          className="input flex-1 font-mono text-xs"
                          placeholder="值"
                          value={r.value}
                          onChange={(e) => {
                            const next = [...draft.rows];
                            next[idx] = { ...next[idx], value: e.target.value };
                            setDraft({ ...draft, rows: next });
                          }}
                        />
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm p-1.5"
                          onClick={() => {
                            const next = draft.rows.filter((_, i) => i !== idx);
                            setDraft({ ...draft, rows: next });
                          }}
                        >
                          <Trash size={13} style={{ color: "var(--danger)" }} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>

            <div
              className="flex items-center justify-end gap-2 border-t px-4 py-3"
              style={{ borderColor: "var(--border)" }}
            >
              <button className="btn btn-sm" onClick={() => setDraft(null)}>
                取消
              </button>
              <button
                className="btn btn-primary btn-sm"
                disabled={savingDraft}
                onClick={() => void handleSaveDraft()}
              >
                {savingDraft ? "保存中..." : "保存"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Delete Confirm Modal */}
      {deleteTarget && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setDeleteTarget(null)}
        >
          <div className="card w-full max-w-sm space-y-3 p-4" onClick={(e) => e.stopPropagation()}>
            <h3 className="text-sm font-semibold">删除 {deleteTarget.entry.name}</h3>
            <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-muted)" }}>
              <Switch checked={deleteWithAgents} onChange={setDeleteWithAgents} />
              <span>同时从已分发智能体移除</span>
            </label>
            <div className="flex justify-end gap-2">
              <button className="btn btn-sm" onClick={() => setDeleteTarget(null)}>
                取消
              </button>
              <button
                className="btn btn-danger btn-sm"
                onClick={async () => {
                  try {
                    await api.deleteMcpWithAgents(deleteTarget.entry.id, deleteWithAgents);
                    setDeleteTarget(null);
                    await refreshAll();
                    pushToast("success", "已删除");
                  } catch (e) {
                    pushToast("error", String(e));
                  }
                }}
              >
                确认删除
              </button>
            </div>
          </div>
        </div>
      )}

      <DiffPreviewModal
        open={diffOpen}
        title={pendingApply ? `${pendingApply.remove ? "移除" : "写入"} ${pendingApply.serverId} → ${pendingApply.agentId}` : "预览"}
        diff={diff}
        applying={busy}
        onClose={() => setDiffOpen(false)}
        onConfirm={async () => {
          if (!pendingApply) return;
          const row = rows.find((r) => r.entry.id === pendingApply.serverId);
          setBusy(true);
          try {
            await api.applyMcp(
              pendingApply.agentId,
              pendingApply.serverId,
              pendingApply.remove ? null : row?.entry ?? null,
            );
            setDiffOpen(false);
            await Promise.all([loadMatrix(), loadBackups()]);
            pushToast("success", "已应用");
          } catch (e) {
            pushToast("error", String(e));
          } finally {
            setBusy(false);
          }
        }}
      />
    </div>
  );
}
