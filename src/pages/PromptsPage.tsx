import { useEffect, useState } from "react";
import {
  Check,
  Copy,
  DownloadSimple,
  FloppyDisk,
  PaperPlaneTilt,
  Plus,
  Trash,
  X,
} from "@phosphor-icons/react";
import {
  api,
  AgentPromptStatus,
  GlobalPromptProfile,
  MemoryModule,
  MemoryStore,
  PromptTemplate,
} from "../lib/api";
import { useHubStore } from "../lib/store";
import { Select } from "../components/Select";
import { Switch } from "../components/Switch";
import { AgentIcon } from "../components/AgentIcon";

type Tab = "global" | "rules";

export function PromptsPage() {
  const { pushToast } = useHubStore();
  const [tab, setTab] = useState<Tab>("global");
  const [memory, setMemory] = useState<MemoryStore>({
    mainContent: "",
    modules: [],
    profiles: [],
    activeProfileId: null,
  });
  const [statuses, setStatuses] = useState<AgentPromptStatus[]>([]);
  const [templates, setTemplates] = useState<PromptTemplate[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [mode, setMode] = useState<"merge" | "takeover">("merge");
  const [adoptAgent, setAdoptAgent] = useState("");
  const [busy, setBusy] = useState(false);

  // Append modal
  const [appendOpen, setAppendOpen] = useState(false);
  const [appendText, setAppendText] = useState("");

  // Snippet draft
  const [snipTitle, setSnipTitle] = useState("");
  const [snipContent, setSnipContent] = useState("");

  const loadAll = async () => {
    try {
      const [m, st, tpl] = await Promise.all([
        api.loadMemory(),
        api.listGlobalPromptStatuses(),
        api.listPrompts(),
      ]);
      setMemory(m);
      setStatuses(st);
      setTemplates(tpl);
      setSelectedId((prev) => prev ?? m.activeProfileId ?? m.profiles[0]?.id ?? null);
      if (!adoptAgent && st.length > 0) {
        const firstExisting = st.find((s) => s.exists) ?? st[0];
        setAdoptAgent(firstExisting.agentId);
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  useEffect(() => {
    void loadAll();
  }, []);

  const currentProfile =
    memory.profiles.find((p) => p.id === selectedId) ??
    memory.profiles.find((p) => p.id === memory.activeProfileId) ??
    memory.profiles[0] ??
    null;

  const updateProfile = (id: string, patch: Partial<GlobalPromptProfile>) => {
    setMemory((prev) => ({
      ...prev,
      profiles: prev.profiles.map((p) =>
        p.id === id ? { ...p, ...patch, updatedAt: new Date().toISOString() } : p,
      ),
    }));
  };

  const addProfile = () => {
    const id = `profile-${Date.now()}`;
    const p: GlobalPromptProfile = {
      id,
      name: `方案 ${memory.profiles.length + 1}`,
      content: "",
      updatedAt: new Date().toISOString(),
    };
    setMemory((prev) => ({
      ...prev,
      profiles: [...prev.profiles, p],
      activeProfileId: prev.activeProfileId ?? id,
    }));
    setSelectedId(id);
  };

  const deleteProfile = async (id: string) => {
    const remaining = memory.profiles.filter((p) => p.id !== id);
    const next: MemoryStore = {
      ...memory,
      profiles: remaining,
      activeProfileId:
        memory.activeProfileId === id ? remaining[0]?.id ?? null : memory.activeProfileId,
    };
    setMemory(next);
    setSelectedId(remaining[0]?.id ?? null);
    await api.saveMemory(next);
    await loadAll();
  };

  const saveAndSync = async (profileId: string) => {
    setBusy(true);
    try {
      await api.saveMemory(memory);
      const r = await api.switchAndSyncAllPrompts(profileId, mode);
      pushToast(
        r.errors.length > 0 ? "info" : "success",
        `已同步 ${r.applied} 个智能体${r.errors.length ? `，失败 ${r.errors.length}` : ""}`,
      );
      await loadAll();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const addModule = () => {
    const mod: MemoryModule = {
      id: `rule-${Date.now()}`,
      title: "新规则",
      enabled: true,
      content: "",
    };
    setMemory((prev) => ({ ...prev, modules: [...prev.modules, mod] }));
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">全局提示词</h1>
          <div className="seg">
            <button data-active={tab === "global"} onClick={() => setTab("global")}>
              全局方案
            </button>
            <button data-active={tab === "rules"} onClick={() => setTab("rules")}>
              Rules 与片段
            </button>
          </div>
        </div>

        {tab === "global" && (
          <div className="flex items-center gap-2">
            <button className="btn btn-sm" onClick={() => setAppendOpen(true)}>
              <Plus size={14} /> 同步追加一段
            </button>
            <Select
              size="sm"
              className="w-28"
              value={mode}
              onChange={setMode}
              options={[
                { value: "merge", label: "保留合并" },
                { value: "takeover", label: "全文覆盖" },
              ]}
            />
          </div>
        )}
      </div>

      {tab === "global" && (
        <div className="space-y-3">
          {/* Per-agent live status icons */}
          <div className="card flex flex-wrap items-center justify-between gap-3 px-4 py-3">
            <div className="flex flex-wrap items-center gap-2">
              {statuses.map((s) => {
                const dotColor =
                  s.status === "synced"
                    ? "var(--success)"
                    : s.status === "outdated"
                      ? "var(--warning)"
                      : "var(--border-strong)";
                const label =
                  s.status === "synced"
                    ? "已同步"
                    : s.status === "outdated"
                      ? "不一致"
                      : "未应用";
                return (
                  <div
                    key={s.agentId}
                    title={`${s.displayName} · ${label} (${s.targetPath})`}
                    className="relative inline-flex h-9 w-9 items-center justify-center rounded-lg border"
                    style={{
                      background: "var(--bg)",
                      borderColor: s.status === "synced" ? "var(--border-strong)" : "var(--border)",
                    }}
                  >
                    <AgentIcon
                      agentId={s.agentId}
                      displayName={s.displayName}
                      size={22}
                      dim={s.status === "missing"}
                    />
                    <span
                      className="absolute -right-1 -bottom-1 h-2.5 w-2.5 rounded-full border-2"
                      style={{
                        background: dotColor,
                        borderColor: "var(--surface)",
                      }}
                    />
                  </div>
                );
              })}
            </div>

            {statuses.length > 0 && (
              <div className="flex items-center gap-1.5">
                <Select
                  size="sm"
                  className="w-32"
                  value={adoptAgent}
                  onChange={setAdoptAgent}
                  options={statuses.map((s) => ({
                    value: s.agentId,
                    label: s.displayName,
                  }))}
                />
                <button
                  className="btn btn-sm"
                  disabled={!adoptAgent || busy}
                  onClick={async () => {
                    try {
                      const p = await api.adoptAgentGlobalPrompt(adoptAgent);
                      pushToast("success", `已采集 ${p.name}`);
                      await loadAll();
                      setSelectedId(p.id);
                    } catch (e) {
                      pushToast("error", String(e));
                    }
                  }}
                >
                  <DownloadSimple size={13} /> 采集
                </button>
              </div>
            )}
          </div>

          {/* 2-col profile list & editor */}
          <div className="grid gap-3 md:grid-cols-12">
            <div className="card space-y-1.5 p-2.5 md:col-span-4">
              <div className="flex items-center justify-between px-1 pb-1">
                <span className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                  方案 ({memory.profiles.length})
                </span>
                <button className="btn btn-ghost btn-sm" onClick={addProfile}>
                  <Plus size={13} /> 新建
                </button>
              </div>

              {memory.profiles.length === 0 ? (
                <div className="px-2 py-6 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                  新建方案或从本机采集
                </div>
              ) : (
                memory.profiles.map((p) => {
                  const isActive = p.id === memory.activeProfileId;
                  const isSelected = p.id === currentProfile?.id;
                  return (
                    <button
                      key={p.id}
                      type="button"
                      onClick={() => setSelectedId(p.id)}
                      className="flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-left text-xs"
                      style={{
                        background: isSelected ? "var(--accent-soft)" : "transparent",
                        borderColor: isSelected ? "var(--accent)" : "transparent",
                        color: "var(--text)",
                        cursor: "pointer",
                      }}
                    >
                      <span className="truncate font-medium">{p.name}</span>
                      {isActive && (
                        <span
                          className="badge shrink-0"
                          style={{ background: "var(--success-soft)", color: "var(--success)" }}
                        >
                          <Check size={10} /> 当前
                        </span>
                      )}
                    </button>
                  );
                })
              )}
            </div>

            <div className="card flex flex-col gap-3 p-4 md:col-span-8">
              {currentProfile ? (
                <>
                  <div className="flex items-center gap-2">
                    <input
                      className="input font-medium"
                      value={currentProfile.name}
                      onChange={(e) => updateProfile(currentProfile.id, { name: e.target.value })}
                      placeholder="方案名称"
                    />
                    <button
                      className="btn btn-danger btn-sm p-2"
                      title="删除方案"
                      onClick={() => void deleteProfile(currentProfile.id)}
                    >
                      <Trash size={14} />
                    </button>
                  </div>

                  <textarea
                    className="textarea min-h-[260px] flex-1 font-mono text-xs leading-relaxed"
                    placeholder="编写全局提示词..."
                    value={currentProfile.content}
                    onChange={(e) => updateProfile(currentProfile.id, { content: e.target.value })}
                  />

                  <div className="flex flex-wrap items-center justify-end gap-2">
                    <button
                      className="btn btn-sm"
                      disabled={busy}
                      onClick={async () => {
                        await api.saveMemory(memory);
                        pushToast("success", "已保存");
                      }}
                    >
                      <FloppyDisk size={14} /> 仅保存
                    </button>
                    <button
                      className="btn btn-primary btn-sm"
                      disabled={busy}
                      onClick={() => void saveAndSync(currentProfile.id)}
                    >
                      <PaperPlaneTilt size={14} /> 切换并同步全部
                    </button>
                  </div>
                </>
              ) : (
                <div className="py-12 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                  请选择或新建一个方案
                </div>
              )}
            </div>
          </div>
        </div>
      )}

      {tab === "rules" && (
        <div className="space-y-4">
          <div className="card space-y-3 p-4">
            <div className="flex items-center justify-between">
              <span className="text-sm font-semibold">Rules 模块</span>
              <div className="flex items-center gap-2">
                <button className="btn btn-sm" onClick={addModule}>
                  <Plus size={13} /> 添加
                </button>
                <button
                  className="btn btn-primary btn-sm"
                  onClick={async () => {
                    await api.saveMemory(memory);
                    pushToast("success", "已保存");
                  }}
                >
                  <FloppyDisk size={13} /> 保存
                </button>
              </div>
            </div>

            {memory.modules.length === 0 ? (
              <div className="py-4 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                暂无规则模块
              </div>
            ) : (
              <div className="space-y-2">
                {memory.modules.map((m) => (
                  <div
                    key={m.id}
                    className="space-y-2 rounded-lg border p-3"
                    style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                  >
                    <div className="flex items-center gap-2">
                      <Switch
                        checked={m.enabled}
                        onChange={(en) =>
                          setMemory((prev) => ({
                            ...prev,
                            modules: prev.modules.map((x) =>
                              x.id === m.id ? { ...x, enabled: en } : x,
                            ),
                          }))
                        }
                      />
                      <input
                        className="input flex-1"
                        value={m.title}
                        onChange={(e) =>
                          setMemory((prev) => ({
                            ...prev,
                            modules: prev.modules.map((x) =>
                              x.id === m.id ? { ...x, title: e.target.value } : x,
                            ),
                          }))
                        }
                      />
                      <button
                        className="btn btn-danger btn-sm p-1.5"
                        onClick={() =>
                          setMemory((prev) => ({
                            ...prev,
                            modules: prev.modules.filter((x) => x.id !== m.id),
                          }))
                        }
                      >
                        <Trash size={13} />
                      </button>
                    </div>
                    <textarea
                      className="textarea h-20 font-mono text-xs"
                      value={m.content}
                      onChange={(e) =>
                        setMemory((prev) => ({
                          ...prev,
                          modules: prev.modules.map((x) =>
                            x.id === m.id ? { ...x, content: e.target.value } : x,
                          ),
                        }))
                      }
                    />
                  </div>
                ))}
              </div>
            )}
          </div>

          <details className="fold">
            <summary>常用片段模板（{templates.length}）</summary>
            <div className="space-y-3 p-3">
              <div className="grid gap-2 sm:grid-cols-4">
                <input
                  className="input"
                  placeholder="标题"
                  value={snipTitle}
                  onChange={(e) => setSnipTitle(e.target.value)}
                />
                <input
                  className="input sm:col-span-2"
                  placeholder="内容"
                  value={snipContent}
                  onChange={(e) => setSnipContent(e.target.value)}
                />
                <button
                  className="btn btn-primary btn-sm"
                  disabled={!snipTitle.trim() || !snipContent.trim()}
                  onClick={async () => {
                    await api.upsertPrompt({
                      id: `tpl-${Date.now()}`,
                      title: snipTitle.trim(),
                      category: "通用",
                      tags: [],
                      content: snipContent,
                      updatedAt: new Date().toISOString(),
                    });
                    setSnipTitle("");
                    setSnipContent("");
                    await loadAll();
                    pushToast("success", "已添加");
                  }}
                >
                  <Plus size={13} /> 添加
                </button>
              </div>
              {templates.map((t) => (
                <div
                  key={t.id}
                  className="flex items-start justify-between gap-2 rounded-lg border p-2.5 text-xs"
                  style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                >
                  <div className="min-w-0 flex-1">
                    <div className="font-medium">{t.title}</div>
                    <div className="mt-0.5 truncate" style={{ color: "var(--text-muted)" }}>
                      {t.content}
                    </div>
                  </div>
                  <div className="flex items-center gap-1">
                    <button
                      className="btn btn-ghost btn-sm p-1.5"
                      title="复制"
                      onClick={() => {
                        void navigator.clipboard?.writeText(t.content);
                        pushToast("success", "已复制");
                      }}
                    >
                      <Copy size={13} />
                    </button>
                    <button
                      className="btn btn-danger btn-sm p-1.5"
                      onClick={async () => {
                        await api.deletePrompt(t.id);
                        await loadAll();
                      }}
                    >
                      <Trash size={13} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </details>
        </div>
      )}

      {/* Append snippet modal */}
      {appendOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
          <div className="card w-full max-w-lg space-y-3 p-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold">同步追加到全部智能体</h3>
              <button className="btn btn-ghost btn-sm" onClick={() => setAppendOpen(false)}>
                <X size={15} />
              </button>
            </div>
            <textarea
              className="textarea h-36 font-mono text-xs"
              placeholder="输入要追加的一段规则..."
              value={appendText}
              onChange={(e) => setAppendText(e.target.value)}
            />
            <div className="flex justify-end gap-2">
              <button className="btn btn-sm" onClick={() => setAppendOpen(false)}>
                取消
              </button>
              <button
                className="btn btn-primary btn-sm"
                disabled={busy || !appendText.trim()}
                onClick={async () => {
                  setBusy(true);
                  try {
                    const r = await api.appendSnippetAllPrompts(appendText.trim());
                    setAppendText("");
                    setAppendOpen(false);
                    pushToast(
                      r.errors.length > 0 ? "info" : "success",
                      `已追加至 ${r.applied} 个智能体`,
                    );
                    await loadAll();
                  } catch (e) {
                    pushToast("error", String(e));
                  } finally {
                    setBusy(false);
                  }
                }}
              >
                立即追加
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
