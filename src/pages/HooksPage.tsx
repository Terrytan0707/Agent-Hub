import { useEffect, useState } from "react";
import {
  ArrowsClockwise,
  CaretDown,
  CaretRight,
  DownloadSimple,
  PaperPlaneTilt,
  Plus,
  Trash,
} from "@phosphor-icons/react";
import {
  api,
  DiscoveredExternalHook,
  HookEntry,
  HookMatrixRow,
} from "../lib/api";
import { useHubStore } from "../lib/store";
import { Select } from "../components/Select";
import { AgentIcon } from "../components/AgentIcon";

type Tab = "matrix" | "external";

const HOOK_EVENTS = [
  "SessionStart",
  "UserPromptSubmit",
  "PreToolUse",
  "PostToolUse",
  "SubagentStart",
  "Stop",
  "Notification",
];

const EMPTY_HOOK: HookEntry = {
  id: "",
  name: "",
  event: "PostToolUse",
  matcher: "",
  command: "",
  commandWindows: null,
  statusMessage: null,
  description: "",
  enabled: true,
  timeoutSecs: 30,
};

export function HooksPage() {
  const { report, pushToast } = useHubStore();
  const [tab, setTab] = useState<Tab>("matrix");
  const [rows, setRows] = useState<HookMatrixRow[]>([]);
  const [external, setExternal] = useState<DiscoveredExternalHook[]>([]);
  const [expanded, setExpanded] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState<HookEntry>(EMPTY_HOOK);

  const activeAgents = (report?.active ?? []).filter((a) => !!a.manifest.capabilities.hooks);

  const loadMatrix = async () => {
    try {
      setRows(await api.listHooksMatrix());
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const loadExternal = async () => {
    try {
      setExternal(await api.scanExternalHooks());
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  useEffect(() => {
    void Promise.all([loadMatrix(), loadExternal()]);
  }, []);

  const refreshAll = async () => {
    setBusy(true);
    try {
      await Promise.all([loadMatrix(), loadExternal()]);
    } finally {
      setBusy(false);
    }
  };

  const handleToggle = async (row: HookMatrixRow, agentId: string, synced: boolean) => {
    setBusy(true);
    try {
      await api.applyHook(agentId, row.entry.id, synced ? null : row.entry);
      await loadMatrix();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const newExtCount = external.filter((e) => !e.inHub).length;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">Hooks</h1>
          <div className="seg">
            <button data-active={tab === "matrix"} onClick={() => setTab("matrix")}>
              矩阵 ({rows.length})
            </button>
            <button data-active={tab === "external"} onClick={() => setTab("external")}>
              本机发现 {newExtCount > 0 ? `(${newExtCount})` : ""}
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            className="btn btn-sm"
            onClick={() => {
              setDraft(EMPTY_HOOK);
              setAdding((v) => !v);
            }}
          >
            <Plus size={14} /> 新建
          </button>
          <button
            className="btn btn-primary btn-sm"
            disabled={busy || rows.length === 0}
            onClick={async () => {
              setBusy(true);
              try {
                const r = await api.distributeAllHooks();
                pushToast(
                  r.errors.length > 0 ? "info" : "success",
                  `已分发 ${r.applied} 项${r.errors.length ? `，失败 ${r.errors.length}` : ""}`,
                );
                await loadMatrix();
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
          <div className="grid gap-2 sm:grid-cols-3">
            <input
              className="input"
              placeholder="标识（id）"
              value={draft.id}
              onChange={(e) => setDraft({ ...draft, id: e.target.value })}
            />
            <input
              className="input"
              placeholder="名称"
              value={draft.name}
              onChange={(e) => setDraft({ ...draft, name: e.target.value })}
            />
            <Select
              value={draft.event}
              onChange={(event) => setDraft({ ...draft, event })}
              options={HOOK_EVENTS.map((ev) => ({ value: ev, label: ev }))}
            />
          </div>
          <div className="grid gap-2 sm:grid-cols-3">
            <input
              className="input sm:col-span-2 font-mono text-xs"
              placeholder="执行命令"
              value={draft.command}
              onChange={(e) => setDraft({ ...draft, command: e.target.value })}
            />
            <input
              className="input"
              placeholder="Matcher（可选）"
              value={draft.matcher}
              onChange={(e) => setDraft({ ...draft, matcher: e.target.value })}
            />
          </div>
          <div className="flex justify-end gap-2">
            <button className="btn btn-sm" onClick={() => setAdding(false)}>
              取消
            </button>
            <button
              className="btn btn-primary btn-sm"
              disabled={!draft.id.trim() || !draft.command.trim()}
              onClick={async () => {
                try {
                  await api.upsertHook({
                    ...draft,
                    id: draft.id.trim(),
                    name: draft.name.trim() || draft.id.trim(),
                  });
                  setAdding(false);
                  await refreshAll();
                  pushToast("success", "已保存");
                } catch (e) {
                  pushToast("error", String(e));
                }
              }}
            >
              保存
            </button>
          </div>
        </div>
      )}

      {tab === "matrix" && (
        <div className="space-y-2">
          {rows.length === 0 ? (
            <div className="card space-y-2 p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              <div>中央库暂无 Hooks</div>
              {newExtCount > 0 && (
                <button className="btn btn-primary btn-sm" onClick={() => setTab("external")}>
                  查看本机发现的 {newExtCount} 个 Hooks
                </button>
              )}
            </div>
          ) : (
            rows.map((row) => {
              const isOpen = !!expanded[row.entry.id];
              return (
                <div key={row.entry.id} className="card overflow-hidden">
                  <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                    <button
                      type="button"
                      className="flex min-w-0 flex-1 items-center gap-2 border-0 bg-transparent p-0 text-left"
                      style={{ color: "var(--text)", cursor: "pointer" }}
                      onClick={() =>
                        setExpanded((prev) => ({ ...prev, [row.entry.id]: !prev[row.entry.id] }))
                      }
                    >
                      <span style={{ color: "var(--text-muted)" }}>
                        {isOpen ? <CaretDown size={13} /> : <CaretRight size={13} />}
                      </span>
                      <span className="truncate text-sm font-semibold">{row.entry.name}</span>
                      <span className="badge" style={{ background: "var(--accent-soft)", color: "var(--accent)" }}>
                        {row.entry.event}
                      </span>
                      {row.entry.matcher && (
                        <span className="font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                          {row.entry.matcher}
                        </span>
                      )}
                    </button>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {activeAgents.map((a) => {
                        const synced = row.agentStatus[a.manifest.id] === "synced";
                        return (
                          <button
                            key={a.manifest.id}
                            type="button"
                            disabled={busy}
                            title={`${a.manifest.displayName} · ${synced ? "已启用（点击移除）" : "未启用（点击分发）"}`}
                            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors"
                            style={{
                              background: synced ? "var(--accent-soft)" : "var(--bg)",
                              borderColor: synced ? "var(--accent)" : "var(--border)",
                              cursor: busy ? "not-allowed" : "pointer",
                              opacity: busy ? 0.5 : 1,
                            }}
                            onClick={() => void handleToggle(row, a.manifest.id, synced)}
                          >
                            <AgentIcon
                              agentId={a.manifest.id}
                              displayName={a.manifest.displayName}
                              size={19}
                              dim={!synced}
                            />
                          </button>
                        );
                      })}
                      <button
                        className="btn btn-danger btn-sm ml-1 p-1.5"
                        title="删除"
                        onClick={async () => {
                          await api.deleteHook(row.entry.id);
                          await refreshAll();
                          pushToast("success", "已删除");
                        }}
                      >
                        <Trash size={13} />
                      </button>
                    </div>
                  </div>

                  {isOpen && (
                    <div
                      className="space-y-1 border-t px-4 py-2.5 font-mono text-[11.5px]"
                      style={{ borderColor: "var(--border)", background: "var(--bg)", color: "var(--text-muted)" }}
                    >
                      <div className="break-all">cmd: {row.entry.command}</div>
                      {row.entry.commandWindows && (
                        <div className="break-all">win: {row.entry.commandWindows}</div>
                      )}
                      {row.entry.timeoutSecs != null && <div>timeout: {row.entry.timeoutSecs}s</div>}
                    </div>
                  )}
                </div>
              );
            })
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
                  const n = await api.adoptAllHooks();
                  pushToast("success", `已入库 ${n} 个 Hooks`);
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
              未发现本机或插件中的 Hooks
            </div>
          ) : (
            external.map((item, idx) => (
              <div
                key={`${item.sourcePath}-${item.id}-${idx}`}
                className="card flex flex-wrap items-center justify-between gap-3 px-4 py-2.5"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <AgentIcon agentId={item.agentId} size={18} />
                    <span className="text-sm font-medium">{item.name}</span>
                    <span className="badge" style={{ background: "var(--accent-soft)", color: "var(--accent)" }}>
                      {item.event}
                    </span>
                    <span className="badge" style={{ background: "var(--surface-elevated)", color: "var(--text-muted)" }}>
                      {item.sourceLabel}
                    </span>
                    {item.inHub && (
                      <span className="badge" style={{ background: "var(--success-soft)", color: "var(--success)" }}>
                        已入库
                      </span>
                    )}
                  </div>
                  <div className="mt-0.5 truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {item.commandWindows || item.command}
                  </div>
                </div>
                <button
                  className={item.inHub ? "btn btn-sm" : "btn btn-primary btn-sm"}
                  onClick={async () => {
                    await api.adoptHook(item);
                    await refreshAll();
                    pushToast("success", `已入库 ${item.id}`);
                  }}
                >
                  {item.inHub ? "覆盖" : "入库"}
                </button>
              </div>
            ))
          )}
        </div>
      )}
    </div>
  );
}
