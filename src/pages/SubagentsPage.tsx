import { useEffect, useMemo, useState } from "react";
import {
  ArrowsClockwise,
  Copy,
  FolderOpen,
  MagnifyingGlass,
  Plus,
  SortAscending,
  SortDescending,
  Trash,
  X,
} from "@phosphor-icons/react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, SubagentInfo } from "../lib/api";
import { useHubStore } from "../lib/store";
import { AgentIcon } from "../components/AgentIcon";
import { Switch } from "../components/Switch";

const CAT_ALL = "__all__";
const MAX_COLLAPSED_CATS = 10;

export function SubagentsPage() {
  const { report, pushToast } = useHubStore();
  const [items, setItems] = useState<SubagentInfo[]>([]);
  const [lang, setLang] = useState<"zh" | "en">("zh");
  const [selectedCat, setSelectedCat] = useState<string>(CAT_ALL);
  const [showAllCats, setShowAllCats] = useState(false);
  const [search, setSearch] = useState("");
  const [sortOrder, setSortOrder] = useState<"asc" | "desc">("asc");
  const [busy, setBusy] = useState(false);

  // Detail modal
  const [activeId, setActiveId] = useState<string | null>(null);
  const [activeContent, setActiveContent] = useState("");
  const [loadingContent, setLoadingContent] = useState(false);

  // Create modal
  const [createOpen, setCreateOpen] = useState(false);
  const [draftName, setDraftName] = useState("");
  const [draftCat, setDraftCat] = useState("Default");
  const [draftDesc, setDraftDesc] = useState("");
  const [draftBody, setDraftBody] = useState("");

  const activeAgents = (report?.active ?? []).filter((a) => !!a.manifest.capabilities.subagents);

  const load = async () => {
    try {
      const [list, shared] = await Promise.all([api.listSubagents(), api.getSharedConfig()]);
      setItems(list);
      if (shared.subagentSourceLang === "en" || shared.subagentSourceLang === "zh") {
        setLang(shared.subagentSourceLang);
      }
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const categories = useMemo(() => {
    const counts: Record<string, number> = {};
    for (const it of items) {
      counts[it.category] = (counts[it.category] ?? 0) + 1;
    }
    return Object.entries(counts).sort((a, b) => a[0].localeCompare(b[0], "zh-CN"));
  }, [items]);

  const visibleCats = showAllCats ? categories : categories.slice(0, MAX_COLLAPSED_CATS);
  const hiddenCatCount = Math.max(0, categories.length - MAX_COLLAPSED_CATS);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = items.filter((it) => {
      if (selectedCat !== CAT_ALL && it.category !== selectedCat) return false;
      if (!q) return true;
      return (
        it.name.toLowerCase().includes(q) ||
        it.id.toLowerCase().includes(q) ||
        it.description.toLowerCase().includes(q) ||
        it.category.toLowerCase().includes(q)
      );
    });
    return [...list].sort((a, b) => {
      const cmp = a.name.localeCompare(b.name, "zh-CN", { sensitivity: "base" });
      return sortOrder === "asc" ? cmp : -cmp;
    });
  }, [items, selectedCat, search, sortOrder]);

  const activeItem = useMemo(
    () => (activeId ? items.find((i) => i.id === activeId) ?? null : null),
    [items, activeId],
  );

  const openDetail = async (item: SubagentInfo) => {
    setActiveId(item.id);
    setActiveContent("");
    setLoadingContent(true);
    try {
      setActiveContent(await api.readSubagentContent(item.id));
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setLoadingContent(false);
    }
  };

  const handleSyncRepo = async (targetLang: "zh" | "en") => {
    setBusy(true);
    try {
      const r = await api.syncBuiltinSubagents(targetLang);
      setLang(targetLang);
      pushToast("success", `同步完成：新增 ${r.added} · 更新 ${r.updated}（共 ${r.total}）`);
      await load();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImportDir = async () => {
    try {
      const selected = await open({ directory: true, title: "选择子代理目录" });
      if (!selected || Array.isArray(selected)) return;
      setBusy(true);
      const [added, updated] = await api.importSubagentsDir(selected);
      pushToast("success", `已导入：新增 ${added} · 更新 ${updated}`);
      await load();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleCreate = async () => {
    const name = draftName.trim();
    if (!name || !draftDesc.trim()) return;
    setBusy(true);
    try {
      const id = name
        .toLowerCase()
        .replace(/[^a-z0-9\u4e00-\u9fa5\-_]+/g, "-")
        .replace(/^-+|-+$/g, "") || `agent-${Date.now()}`;
      await api.upsertSubagent({
        id,
        name,
        description: draftDesc.trim(),
        category: draftCat.trim() || "Default",
        content: draftBody,
      });
      setCreateOpen(false);
      setDraftName("");
      setDraftDesc("");
      setDraftBody("");
      await load();
      pushToast("success", `已创建 ${name}`);
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">子代理</h1>
          <div className="seg">
            <button data-active={lang === "zh"} onClick={() => setLang("zh")}>
              中文
            </button>
            <button data-active={lang === "en"} onClick={() => setLang("en")}>
              English
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button className="btn btn-sm" disabled={busy} onClick={() => void handleSyncRepo(lang)}>
            <ArrowsClockwise size={14} className={busy ? "animate-spin" : ""} /> 检查更新
          </button>
          <button className="btn btn-sm" disabled={busy} onClick={() => void handleImportDir()}>
            <FolderOpen size={14} /> 导入目录
          </button>
          <button className="btn btn-primary btn-sm" onClick={() => setCreateOpen(true)}>
            <Plus size={14} /> 新建
          </button>
        </div>
      </div>

      {/* Search + Sort + Count */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-[200px] max-w-md flex-1">
          <MagnifyingGlass
            size={14}
            className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2"
            style={{ color: "var(--text-muted)" }}
          />
          <input
            className="input h-8 pl-8 text-xs"
            placeholder="搜索子代理..."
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
          共 {filtered.length} 个子代理
        </span>
      </div>

      {/* Top Category Filter Pills */}
      {categories.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            className={selectedCat === CAT_ALL ? "btn btn-sm btn-selected" : "btn btn-sm"}
            onClick={() => setSelectedCat(CAT_ALL)}
          >
            全部 ({items.length})
          </button>
          {visibleCats.map(([cat, count]) => {
            const active = selectedCat === cat;
            return (
              <button
                key={cat}
                type="button"
                className={active ? "btn btn-sm btn-selected" : "btn btn-sm"}
                onClick={() => setSelectedCat(cat)}
              >
                {cat} ({count})
              </button>
            );
          })}
          {hiddenCatCount > 0 && (
            <button
              type="button"
              className="btn btn-ghost btn-sm"
              onClick={() => setShowAllCats((v) => !v)}
            >
              {showAllCats ? "收起" : `展开全部 (+${hiddenCatCount})`}
            </button>
          )}
        </div>
      )}

      {/* Card Grid (No Emojis, Category Tag on Right of Title) */}
      {items.length === 0 ? (
        <div className="card space-y-3 p-10 text-center">
          <div className="text-sm font-medium">还没有子代理角色</div>
          <div className="flex flex-wrap items-center justify-center gap-2">
            <button className="btn btn-primary btn-sm" disabled={busy} onClick={() => void handleSyncRepo(lang)}>
              <ArrowsClockwise size={14} className={busy ? "animate-spin" : ""} />{" "}
              {lang === "zh" ? "拉取官方中文子代理库" : "Pull Official Subagents Repo"}
            </button>
            <button className="btn btn-sm" disabled={busy} onClick={() => void handleImportDir()}>
              <FolderOpen size={14} /> 导入本地目录
            </button>
          </div>
        </div>
      ) : filtered.length === 0 ? (
        <div className="card p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
          无匹配子代理
        </div>
      ) : (
        <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
          {filtered.map((sa) => {
            const installed = activeAgents.filter((a) => sa.installedAgents.includes(a.manifest.id));
            const hasAny = installed.length > 0;
            return (
              <div
                key={sa.id}
                onClick={() => void openDetail(sa)}
                className="card flex min-h-[120px] cursor-pointer flex-col justify-between p-3.5 transition-colors"
                style={{ borderColor: "var(--border)" }}
                onMouseEnter={(e) => {
                  e.currentTarget.style.borderColor = "var(--accent)";
                }}
                onMouseLeave={(e) => {
                  e.currentTarget.style.borderColor = "var(--border)";
                }}
              >
                <div className="space-y-2">
                  {/* Top Row: Title on left + Category Tag on RIGHT */}
                  <div className="flex items-start justify-between gap-2">
                    <span className="truncate text-[13.5px] font-semibold leading-snug" title={sa.name}>
                      {sa.name}
                    </span>
                    <span
                      className="badge max-w-[92px] shrink-0 truncate"
                      style={{
                        background: "var(--accent-soft)",
                        color: "var(--accent)",
                      }}
                      title={sa.category}
                    >
                      {sa.category}
                    </span>
                  </div>

                  {/* Description */}
                  <p
                    className="m-0 line-clamp-2 text-xs leading-relaxed"
                    style={{ color: "var(--text-muted)" }}
                  >
                    {sa.description}
                  </p>
                </div>

                {/* Bottom Row: Installed Agent Icons */}
                <div
                  className="mt-2.5 flex items-center justify-between gap-2 border-t pt-2.5"
                  style={{ borderColor: "var(--border)" }}
                >
                  {hasAny ? (
                    <div className="flex items-center gap-1 overflow-hidden">
                      {installed.map((a) => (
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
                  <span
                    className="h-1.5 w-1.5 shrink-0 rounded-full"
                    style={{ background: hasAny ? "var(--accent)" : "var(--border-strong)" }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Left/Right 2-Column Detail & Distribution Modal */}
      {activeItem && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setActiveId(null)}
        >
          <div
            className="card flex max-h-[85vh] w-full max-w-3xl flex-col overflow-hidden"
            onClick={(e) => e.stopPropagation()}
          >
            <div
              className="flex items-start justify-between gap-3 border-b px-5 py-3.5"
              style={{ borderColor: "var(--border)" }}
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <h3 className="truncate text-[15px] font-semibold">{activeItem.name}</h3>
                <span className="badge shrink-0" style={{ background: "var(--accent-soft)", color: "var(--accent)" }}>
                  {activeItem.category}
                </span>
              </div>
              <button className="btn btn-ghost btn-sm p-1" onClick={() => setActiveId(null)}>
                <X size={15} />
              </button>
            </div>

            <div className="grid flex-1 gap-5 overflow-y-auto p-5 md:grid-cols-12">
              {/* Left: Content */}
              <div className="flex min-w-0 flex-col gap-2.5 md:col-span-7">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                    提示词内容
                  </span>
                  <button
                    className="btn btn-ghost btn-sm"
                    disabled={!activeContent}
                    onClick={async () => {
                      await navigator.clipboard.writeText(activeContent);
                      pushToast("success", "已复制");
                    }}
                  >
                    <Copy size={12} /> 复制
                  </button>
                </div>
                <pre
                  className="m-0 max-h-[50vh] flex-1 overflow-auto rounded-lg border p-3 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap"
                  style={{
                    background: "var(--bg)",
                    borderColor: "var(--border)",
                    color: "var(--text)",
                  }}
                >
                  {loadingContent ? "加载中..." : activeContent || activeItem.description}
                </pre>
              </div>

              {/* Right: Settings */}
              <div
                className="space-y-4 md:col-span-5 md:border-l md:pl-5"
                style={{ borderColor: "var(--border)" }}
              >
                <div className="space-y-1">
                  <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                    标识
                  </div>
                  <div className="truncate font-mono text-xs">{activeItem.id}</div>
                </div>

                <div className="space-y-2">
                  <div className="text-xs font-medium" style={{ color: "var(--text-muted)" }}>
                    安装到智能体
                  </div>
                  {activeAgents.length === 0 ? (
                    <div className="text-xs" style={{ color: "var(--text-muted)" }}>
                      暂无支持子代理目录的活跃智能体
                    </div>
                  ) : (
                    <div className="space-y-1.5">
                      {activeAgents.map((a) => {
                        const synced = activeItem.installedAgents.includes(a.manifest.id);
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
                                style={{ color: synced ? "var(--success)" : "var(--text-muted)" }}
                              >
                                {synced ? "已安装" : "未安装"}
                              </span>
                              <Switch
                                checked={synced}
                                onChange={async (checked) => {
                                  try {
                                    if (checked) {
                                      await api.installSubagent(activeItem.id, a.manifest.id);
                                    } else {
                                      await api.uninstallSubagent(activeItem.id, a.manifest.id);
                                    }
                                    await load();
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
                  )}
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
                  await api.deleteSubagent(activeItem.id);
                  setActiveId(null);
                  await load();
                  pushToast("success", "已删除");
                }}
              >
                <Trash size={13} /> 删除
              </button>
              <button className="btn btn-sm" onClick={() => setActiveId(null)}>
                关闭
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Create Subagent Modal */}
      {createOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
          onClick={() => setCreateOpen(false)}
        >
          <div className="card w-full max-w-lg space-y-3 p-4" onClick={(e) => e.stopPropagation()}>
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold">新建子代理</h3>
              <button className="btn btn-ghost btn-sm p-1" onClick={() => setCreateOpen(false)}>
                <X size={15} />
              </button>
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              <input
                className="input"
                placeholder="名称，如 安全工程师"
                value={draftName}
                onChange={(e) => setDraftName(e.target.value)}
              />
              <input
                className="input"
                placeholder="分类，如 engineering"
                value={draftCat}
                onChange={(e) => setDraftCat(e.target.value)}
              />
            </div>
            <input
              className="input"
              placeholder="一句话简介"
              value={draftDesc}
              onChange={(e) => setDraftDesc(e.target.value)}
            />
            <textarea
              className="textarea h-44 font-mono text-xs"
              placeholder="输入角色提示词内容（Markdown）..."
              value={draftBody}
              onChange={(e) => setDraftBody(e.target.value)}
            />
            <div className="flex justify-end gap-2">
              <button className="btn btn-sm" onClick={() => setCreateOpen(false)}>
                取消
              </button>
              <button
                className="btn btn-primary btn-sm"
                disabled={busy || !draftName.trim() || !draftDesc.trim()}
                onClick={() => void handleCreate()}
              >
                创建
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
