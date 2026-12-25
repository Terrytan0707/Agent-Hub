import { useEffect, useMemo, useState } from "react";
import {
  ArrowsClockwise,
  Check,
  DownloadSimple,
  FolderSimple,
  GitBranch,
  MagnifyingGlass,
  PaperPlaneTilt,
  PencilSimple,
  Plus,
  SortAscending,
  SortDescending,
  Trash,
  X,
} from "@phosphor-icons/react";
import { api, DiscoveredExternalSkill, SkillInfo, SkillRepoSource } from "../lib/api";
import { useHubStore } from "../lib/store";
import { Select } from "../components/Select";
import { Switch } from "../components/Switch";
import { AgentIcon } from "../components/AgentIcon";

type Tab = "hub" | "external" | "sources";

const CAT_ALL = "__all__";
const CAT_NONE = "__uncategorized__";

export function SkillsPage() {
  const { report, localConfig, refreshLocalConfig, pushToast } = useHubStore();
  const [tab, setTab] = useState<Tab>("hub");
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [categories, setCategories] = useState<string[]>([]);
  const [selectedCat, setSelectedCat] = useState<string>(CAT_ALL);
  const [search, setSearch] = useState("");
  const [sortOrder, setSortOrder] = useState<"asc" | "desc">("asc");
  const [addingCat, setAddingCat] = useState(false);
  const [newCatName, setNewCatName] = useState("");
  const [renamingCat, setRenamingCat] = useState(false);
  const [renameDraft, setRenameDraft] = useState("");
  const [activeSkillId, setActiveSkillId] = useState<string | null>(null);
  const [external, setExternal] = useState<DiscoveredExternalSkill[]>([]);
  const [sources, setSources] = useState<SkillRepoSource[]>([]);
  const [busy, setBusy] = useState(false);
  const [repoName, setRepoName] = useState("");
  const [repoUrl, setRepoUrl] = useState("");
  const [repoBranch, setRepoBranch] = useState("main");

  const activeAgents = (report?.active ?? []).filter((a) => !!a.manifest.capabilities.skills);

  const loadHub = async () => {
    try {
      const [list, cats] = await Promise.all([api.listSkills(), api.listSkillCategories()]);
      setSkills(list);
      setCategories(cats);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const loadExternal = async () => {
    setBusy(true);
    try {
      setExternal(await api.scanExternalSkills());
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const loadSources = async () => {
    try {
      setSources(await api.listSkillSources());
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  useEffect(() => {
    void Promise.all([loadHub(), loadExternal(), loadSources()]);
  }, []);

  const catCounts = useMemo(() => {
    const counts: Record<string, number> = {};
    let uncategorized = 0;
    for (const s of skills) {
      if (!s.category) uncategorized += 1;
      else counts[s.category] = (counts[s.category] ?? 0) + 1;
    }
    return { counts, uncategorized };
  }, [skills]);

  const filteredSkills = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = skills.filter((s) => {
      if (selectedCat === CAT_NONE && s.category) return false;
      if (selectedCat !== CAT_ALL && selectedCat !== CAT_NONE && s.category !== selectedCat) {
        return false;
      }
      if (!q) return true;
      return (
        s.name.toLowerCase().includes(q) ||
        s.id.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        s.category.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const cmp = a.name.localeCompare(b.name, "zh-CN", { sensitivity: "base" });
      return sortOrder === "asc" ? cmp : -cmp;
    });
  }, [skills, selectedCat, search, sortOrder]);

  const activeSkill = useMemo(
    () => (activeSkillId ? skills.find((s) => s.id === activeSkillId) ?? null : null),
    [skills, activeSkillId],
  );

  const adoptAll = async () => {
    const pending = external.filter((e) => !e.inHub || !e.hubMatches);
    if (pending.length === 0) return;
    setBusy(true);
    try {
      for (const e of pending) {
        await api.adoptSkill(e.path, e.id);
      }
      pushToast("success", `已入库 ${pending.length} 个`);
      await Promise.all([loadHub(), loadExternal()]);
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const distributeAll = async () => {
    setBusy(true);
    try {
      const r = await api.autoDistributeSkills();
      pushToast(
        r.errors.length > 0 ? "info" : "success",
        `已分发 ${r.pushed} 项${r.errors.length ? `，失败 ${r.errors.length}` : ""}`,
      );
      await loadHub();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleCreateCat = async () => {
    const name = newCatName.trim();
    if (!name) return;
    try {
      const cats = await api.addSkillCategory(name);
      setCategories(cats);
      setNewCatName("");
      setAddingCat(false);
      setSelectedCat(name);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleRenameCat = async () => {
    const next = renameDraft.trim();
    if (!next || selectedCat === CAT_ALL || selectedCat === CAT_NONE) return;
    try {
      const cats = await api.renameSkillCategory(selectedCat, next);
      setCategories(cats);
      setSelectedCat(next);
      setRenamingCat(false);
      await loadHub();
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleDeleteCat = async () => {
    if (selectedCat === CAT_ALL || selectedCat === CAT_NONE) return;
    try {
      const cats = await api.deleteSkillCategory(selectedCat);
      setCategories(cats);
      setSelectedCat(CAT_ALL);
      setRenamingCat(false);
      await loadHub();
      pushToast("success", "已删除分类");
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const isCustomCatSelected = selectedCat !== CAT_ALL && selectedCat !== CAT_NONE;
  const missingCount = external.filter((e) => !e.inHub || !e.hubMatches).length;

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">Skills</h1>
          <div className="seg">
            <button data-active={tab === "hub"} onClick={() => setTab("hub")}>
              技能库 ({skills.length})
            </button>
            <button data-active={tab === "external"} onClick={() => setTab("external")}>
              本机发现 {missingCount > 0 ? `(${missingCount})` : ""}
            </button>
            <button data-active={tab === "sources"} onClick={() => setTab("sources")}>
              Git 订阅
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {localConfig && (
            <Select
              size="sm"
              className="w-28"
              value={localConfig.installMode}
              onChange={async (mode) => {
                await api.saveDeviceLocal({ ...localConfig, installMode: mode });
                await refreshLocalConfig();
              }}
              options={[
                { value: "copy", label: "复制" },
                { value: "junction", label: "目录联接" },
                { value: "symlink", label: "软链接" },
              ]}
            />
          )}
          <button className="btn btn-primary btn-sm" disabled={busy} onClick={distributeAll}>
            <PaperPlaneTilt size={14} /> 一键分发
          </button>
        </div>
      </div>

      {tab === "hub" && (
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
                placeholder="搜索技能名称或描述..."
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
              共 {filteredSkills.length} 个
            </span>
          </div>

          {/* Category Filter Pills */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                className={selectedCat === CAT_ALL ? "btn btn-sm btn-selected" : "btn btn-sm"}
                onClick={() => {
                  setSelectedCat(CAT_ALL);
                  setRenamingCat(false);
                }}
              >
                全部 ({skills.length})
              </button>

              {(catCounts.uncategorized > 0 || selectedCat === CAT_NONE) && (
                <button
                  type="button"
                  className={selectedCat === CAT_NONE ? "btn btn-sm btn-selected" : "btn btn-sm"}
                  onClick={() => {
                    setSelectedCat(CAT_NONE);
                    setRenamingCat(false);
                  }}
                >
                  未分类 ({catCounts.uncategorized})
                </button>
              )}

              {categories.map((cat) => {
                const active = selectedCat === cat;
                return (
                  <button
                    key={cat}
                    type="button"
                    className={active ? "btn btn-sm btn-selected" : "btn btn-sm"}
                    onClick={() => {
                      setSelectedCat(cat);
                      setRenamingCat(false);
                    }}
                  >
                    {cat} ({catCounts.counts[cat] ?? 0})
                  </button>
                );
              })}

              {addingCat ? (
                <div className="flex items-center gap-1">
                  <input
                    className="input h-7 w-28 px-2 text-xs"
                    placeholder="分类名"
                    value={newCatName}
                    autoFocus
                    onChange={(e) => setNewCatName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") void handleCreateCat();
                      if (e.key === "Escape") setAddingCat(false);
                    }}
                  />
                  <button type="button" className="btn btn-primary btn-sm p-1.5" onClick={() => void handleCreateCat()}>
                    <Check size={12} />
                  </button>
                  <button type="button" className="btn btn-ghost btn-sm p-1.5" onClick={() => setAddingCat(false)}>
                    <X size={12} />
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => {
                    setNewCatName("");
                    setAddingCat(true);
                  }}
                >
                  <Plus size={12} /> 分类
                </button>
              )}
            </div>

            {isCustomCatSelected && (
              <div className="flex items-center gap-1.5">
                {renamingCat ? (
                  <>
                    <input
                      className="input h-7 w-28 px-2 text-xs"
                      value={renameDraft}
                      autoFocus
                      onChange={(e) => setRenameDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") void handleRenameCat();
                        if (e.key === "Escape") setRenamingCat(false);
                      }}
                    />
                    <button type="button" className="btn btn-primary btn-sm p-1.5" onClick={() => void handleRenameCat()}>
                      <Check size={12} />
                    </button>
                    <button type="button" className="btn btn-ghost btn-sm p-1.5" onClick={() => setRenamingCat(false)}>
                      <X size={12} />
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      className="btn btn-ghost btn-sm"
                      title="重命名分类"
                      onClick={() => {
                        setRenameDraft(selectedCat);
                        setRenamingCat(true);
                      }}
                    >
                      <PencilSimple size={13} />
                    </button>
                    <button
                      type="button"
                      className="btn btn-danger btn-sm p-1.5"
                      title="删除分类"
                      onClick={() => void handleDeleteCat()}
                    >
                      <Trash size={13} />
                    </button>
                  </>
                )}
              </div>
            )}
          </div>

          {/* Compact 3-4 Column Skills Grid */}
          {filteredSkills.length === 0 ? (
            <div className="card p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              {skills.length === 0 ? "技能库为空，可从「本机发现」或「Git 订阅」收录" : "无匹配技能"}
            </div>
          ) : (
            <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
              {filteredSkills.map((sk) => {
                const syncedAgents = activeAgents.filter((a) => {
                  const st = sk.agentStatus[a.manifest.id];
                  return st === "synced" || st === "linked";
                });
                const hasAny = syncedAgents.length > 0;
                return (
                  <div
                    key={sk.id}
                    onClick={() => setActiveSkillId(sk.id)}
                    className="group card flex min-h-[104px] cursor-pointer flex-col justify-between p-3 transition-colors"
                    style={{ borderColor: "var(--border)" }}
                    onMouseEnter={(e) => {
                      e.currentTarget.style.borderColor = "var(--accent)";
                    }}
                    onMouseLeave={(e) => {
                      e.currentTarget.style.borderColor = "var(--border)";
                    }}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="line-clamp-2 text-[13.5px] leading-snug font-semibold" title={sk.description || sk.id}>
                        {sk.name}
                      </div>
                      <div
                        className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover:opacity-100"
                        onClick={(e) => e.stopPropagation()}
                      >
                        <button
                          type="button"
                          className="btn btn-ghost btn-sm p-1"
                          title="从库移除"
                          onClick={async () => {
                            await api.removeHubSkill(sk.id);
                            await loadHub();
                            pushToast("success", "已移除");
                          }}
                        >
                          <Trash size={12} style={{ color: "var(--danger)" }} />
                        </button>
                      </div>
                    </div>

                    <div
                      className="mt-2.5 flex items-center justify-between gap-2 border-t pt-2.5"
                      style={{ borderColor: "var(--border)" }}
                    >
                      <div className="flex min-w-0 items-center gap-1.5">
                        <span
                          className="inline-flex max-w-[78px] shrink-0 items-center gap-1 truncate rounded-md border px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            borderColor: "var(--border)",
                            color: "var(--text-muted)",
                            background: "var(--bg)",
                          }}
                          title={sk.category || "未分类"}
                        >
                          <FolderSimple size={10} className="shrink-0" />
                          <span className="truncate">{sk.category || "未分类"}</span>
                        </span>

                        {hasAny ? (
                          <div className="flex items-center gap-1 overflow-hidden">
                            {syncedAgents.map((a) => (
                              <AgentIcon
                                key={a.manifest.id}
                                agentId={a.manifest.id}
                                displayName={a.manifest.displayName}
                                size={18}
                              />
                            ))}
                          </div>
                        ) : (
                          <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                            未安装
                          </span>
                        )}
                      </div>

                      <span
                        className="h-1.5 w-1.5 shrink-0 rounded-full"
                        style={{
                          background: hasAny ? "var(--accent)" : "var(--border-strong)",
                        }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}

      {tab === "external" && (
        <div className="space-y-2.5">
          <div className="flex items-center justify-end gap-2">
            <button className="btn btn-sm" onClick={loadExternal} disabled={busy}>
              <ArrowsClockwise size={13} className={busy ? "animate-spin" : ""} /> 刷新
            </button>
            <button className="btn btn-primary btn-sm" disabled={busy || missingCount === 0} onClick={adoptAll}>
              <DownloadSimple size={13} /> 全部入库 ({missingCount})
            </button>
          </div>
          {external.length === 0 ? (
            <div className="card p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              未发现本机外部技能
            </div>
          ) : (
            external.map((e, idx) => {
              const synced = e.inHub && e.hubMatches;
              return (
                <div
                  key={`${e.agentId}-${e.id}-${idx}`}
                  className="card flex flex-wrap items-center justify-between gap-3 px-4 py-2.5"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <AgentIcon agentId={e.agentId} size={18} />
                      <span className="text-sm font-medium">{e.name}</span>
                      {synced && (
                        <span className="badge" style={{ background: "var(--success-soft)", color: "var(--success)" }}>
                          已入库
                        </span>
                      )}
                    </div>
                    <div className="mt-0.5 truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                      {e.path}
                    </div>
                  </div>
                  <button
                    className={synced ? "btn btn-sm" : "btn btn-primary btn-sm"}
                    onClick={async () => {
                      await api.adoptSkill(e.path, e.id);
                      await Promise.all([loadHub(), loadExternal()]);
                      pushToast("success", `已入库 ${e.id}`);
                    }}
                  >
                    {synced ? "覆盖更新" : "入库"}
                  </button>
                </div>
              );
            })
          )}
        </div>
      )}

      {tab === "sources" && (
        <div className="space-y-3">
          <div className="card grid gap-2 p-3 sm:grid-cols-4">
            <input className="input" placeholder="名称" value={repoName} onChange={(e) => setRepoName(e.target.value)} />
            <input
              className="input sm:col-span-2"
              placeholder="Git 仓库地址"
              value={repoUrl}
              onChange={(e) => setRepoUrl(e.target.value)}
            />
            <div className="flex gap-2">
              <input className="input w-24" placeholder="分支" value={repoBranch} onChange={(e) => setRepoBranch(e.target.value)} />
              <button
                className="btn btn-primary btn-sm shrink-0"
                disabled={!repoName.trim() || !repoUrl.trim()}
                onClick={async () => {
                  try {
                    await api.addSkillSource(repoName.trim(), repoUrl.trim(), repoBranch.trim() || "main");
                    setRepoName("");
                    setRepoUrl("");
                    await loadSources();
                    pushToast("success", "已添加订阅");
                  } catch (e) {
                    pushToast("error", String(e));
                  }
                }}
              >
                <Plus size={14} /> 添加
              </button>
            </div>
          </div>

          {sources.map((src) => (
            <div key={src.id} className="card space-y-2.5 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0">
                  <div className="flex items-center gap-2 text-sm font-semibold">
                    <GitBranch size={14} /> {src.name}
                    <span className="text-[11px] font-normal" style={{ color: "var(--text-muted)" }}>
                      {src.branch}
                    </span>
                  </div>
                  <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {src.repoUrl}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    className="btn btn-sm"
                    onClick={async () => {
                      setBusy(true);
                      try {
                        await api.syncSkillSource(src.id);
                        await loadSources();
                        pushToast("success", "已拉取");
                      } catch (e) {
                        pushToast("error", String(e));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    <ArrowsClockwise size={13} /> 拉取
                  </button>
                  <button
                    className="btn btn-danger btn-sm p-1.5"
                    onClick={async () => {
                      await api.removeSkillSource(src.id);
                      await loadSources();
                    }}
                  >
                    <Trash size={13} />
                  </button>
                </div>
              </div>
              {src.discoveredSkills.length > 0 && (
                <div className="flex flex-wrap gap-1.5">
                  {src.discoveredSkills.map((rel) => (
                    <button
                      key={rel}
                      className="btn btn-sm"
                      onClick={async () => {
                        try {
                          const id = await api.installSkillFromSource(src.id, rel);
                          await loadHub();
                          pushToast("success", `已安装 ${id}`);
                        } catch (e) {
                          pushToast("error", String(e));
                        }
                      }}
                    >
                      <DownloadSimple size={12} /> {rel}
                    </button>
                  ))}
                </div>
              )}
            </div>
          ))}
        </div>
      )}

      {/* Skill Detail & Distribution Modal (Left Content / Right Settings) */}
      {activeSkill && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setActiveSkillId(null)}
        >
          <div
            className="card flex max-h-[84vh] w-full max-w-3xl flex-col overflow-hidden"
            onClick={(e) => e.stopPropagation()}
          >
            <div
              className="flex items-start justify-between gap-3 border-b px-5 py-3.5"
              style={{ borderColor: "var(--border)" }}
            >
              <div className="min-w-0">
                <h3 className="text-[15px] font-semibold">{activeSkill.name}</h3>
                <div className="font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {activeSkill.id}
                </div>
              </div>
              <button className="btn btn-ghost btn-sm p-1" onClick={() => setActiveSkillId(null)}>
                <X size={15} />
              </button>
            </div>

            <div className="grid flex-1 gap-5 overflow-y-auto p-5 md:grid-cols-12">
              {/* Left: Content / Description */}
              <div className="flex flex-col gap-3 md:col-span-7">
                <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                  技能说明
                </div>
                <div
                  className="max-h-[48vh] flex-1 overflow-y-auto rounded-lg border p-3.5 text-xs leading-relaxed whitespace-pre-wrap"
                  style={{
                    background: "var(--bg)",
                    borderColor: "var(--border)",
                    color: activeSkill.description ? "var(--text)" : "var(--text-muted)",
                  }}
                >
                  {activeSkill.description || "暂无说明"}
                </div>
                <div className="truncate font-mono text-[10.5px]" style={{ color: "var(--text-muted)" }} title={activeSkill.hubPath}>
                  {activeSkill.hubPath}
                </div>
              </div>

              {/* Right: Settings (Category + Agents) */}
              <div
                className="space-y-4 md:col-span-5 md:border-l md:pl-5"
                style={{ borderColor: "var(--border)" }}
              >
                <div className="space-y-1.5">
                  <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                    分类
                  </div>
                  <Select
                    size="sm"
                    className="w-full"
                    value={activeSkill.category}
                    onChange={async (cat) => {
                      try {
                        await api.setSkillCategory(activeSkill.id, cat);
                        await loadHub();
                      } catch (e) {
                        pushToast("error", String(e));
                      }
                    }}
                    options={[
                      { value: "", label: "未分类" },
                      ...categories.map((c) => ({ value: c, label: c })),
                    ]}
                  />
                </div>

                <div className="space-y-2">
                  <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                    分发到智能体
                  </div>
                  <div className="space-y-1.5">
                    {activeAgents.map((a) => {
                      const st = activeSkill.agentStatus[a.manifest.id] ?? "missing";
                      const synced = st === "synced" || st === "linked";
                      return (
                        <div
                          key={a.manifest.id}
                          className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                          style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                        >
                          <div className="flex min-w-0 items-center gap-2">
                            <AgentIcon agentId={a.manifest.id} displayName={a.manifest.displayName} size={20} />
                            <span className="truncate font-medium">{a.manifest.displayName}</span>
                          </div>
                          <div className="flex shrink-0 items-center gap-2">
                            <span
                              className="text-[11px]"
                              style={{
                                color: synced
                                  ? "var(--success)"
                                  : st === "outdated"
                                    ? "var(--warning)"
                                    : "var(--text-muted)",
                              }}
                            >
                              {synced ? "已安装" : st === "outdated" ? "待更新" : "未安装"}
                            </span>
                            <Switch
                              checked={synced}
                              onChange={async (checked) => {
                                try {
                                  if (checked) {
                                    await api.pushSkill(activeSkill.id, a.manifest.id);
                                  } else {
                                    await api.uninstallSkill(activeSkill.id, a.manifest.id);
                                  }
                                  await loadHub();
                                } catch (e) {
                                  pushToast("error", String(e));
                                }
                              }}
                            />
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              </div>
            </div>

            <div
              className="flex items-center justify-between border-t px-5 py-3"
              style={{ borderColor: "var(--border)" }}
            >
              <button
                className="btn btn-danger btn-sm"
                onClick={async () => {
                  await api.removeHubSkill(activeSkill.id);
                  setActiveSkillId(null);
                  await loadHub();
                  pushToast("success", "已从技能库移除");
                }}
              >
                <Trash size={13} /> 从技能库移除
              </button>
              <button className="btn btn-sm" onClick={() => setActiveSkillId(null)}>
                关闭
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
