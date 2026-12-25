import { useEffect, useState } from "react";
import {
  Robot,
  BookOpen,
  UsersThree,
  PlugsConnected,
  WebhooksLogo,
  NotePencil,
  CloudCheck,
  GearSix,
  Sun,
  Moon,
  X,
} from "@phosphor-icons/react";
import { useHubStore } from "./lib/store";
import { tr, I18nKey } from "./lib/i18n";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { BrandLogo } from "./components/BrandLogo";
import { AccentPicker } from "./components/AccentPicker";
import { UpdateModal } from "./components/UpdateModal";
import { AgentsPage } from "./pages/AgentsPage";
import { SkillsPage } from "./pages/SkillsPage";
import { SubagentsPage } from "./pages/SubagentsPage";
import { McpPage } from "./pages/McpPage";
import { HooksPage } from "./pages/HooksPage";
import { PromptsPage } from "./pages/PromptsPage";
import { SyncSettingsPage } from "./pages/SyncSettingsPage";
import { AppSettingsPage } from "./pages/AppSettingsPage";

type PageId =
  | "agents"
  | "skills"
  | "subagents"
  | "mcp"
  | "hooks"
  | "prompts"
  | "sync"
  | "settings";

const NAV_ITEMS: { id: PageId; labelKey: I18nKey; icon: typeof Robot }[] = [
  { id: "agents", labelKey: "nav.agents", icon: Robot },
  { id: "skills", labelKey: "nav.skills", icon: BookOpen },
  { id: "subagents", labelKey: "nav.subagents", icon: UsersThree },
  { id: "mcp", labelKey: "nav.mcp", icon: PlugsConnected },
  { id: "hooks", labelKey: "nav.hooks", icon: WebhooksLogo },
  { id: "prompts", labelKey: "nav.prompts", icon: NotePencil },
  { id: "sync", labelKey: "nav.sync", icon: CloudCheck },
  { id: "settings", labelKey: "nav.settings", icon: GearSix },
];

export function App() {
  const [page, setPage] = useState<PageId>("agents");
  const {
    report,
    localConfig,
    appVersion,
    updateInfo,
    updateStatus,
    updateProgress,
    theme,
    language,
    toasts,
    refreshAgents,
    refreshLocalConfig,
    refreshScheduler,
    loadAppVersion,
    checkForUpdate,
    setUpdateModalOpen,
    setTheme,
    dismissToast,
  } = useHubStore();

  useEffect(() => {
    void Promise.all([
      refreshLocalConfig(),
      refreshAgents(),
      refreshScheduler(),
      loadAppVersion(),
    ]);
  }, []);

  useEffect(() => {
    if (!localConfig) return;
    if (localConfig.autoCheckUpdate === false) return;
    const t = window.setTimeout(() => {
      void checkForUpdate(true);
    }, 1500);
    return () => window.clearTimeout(t);
  }, [localConfig?.autoCheckUpdate, localConfig?.updateSource]);

  const activeCount = report?.active.length ?? 0;

  return (
    <ErrorBoundary>
      <div className="flex h-full w-full overflow-hidden">
        <aside
          className="flex w-48 shrink-0 flex-col border-r p-3"
          style={{ background: "var(--surface)", borderColor: "var(--border)" }}
        >
          <div className="mb-5 flex items-center justify-between gap-1 px-1.5 pt-1">
            <div className="flex min-w-0 items-center gap-2">
              <BrandLogo size={26} />
              <div className="min-w-0">
                <div className="truncate text-[13.5px] font-semibold tracking-tight">Agent Hub</div>
                <div className="text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                  {activeCount} {tr(language, "sidebar.detected")}
                </div>
              </div>
            </div>
            <div className="flex shrink-0 items-center">
              <AccentPicker />
              <button
                className="btn btn-ghost btn-sm p-1.5"
                title="切换主题"
                onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
              >
                {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
              </button>
            </div>
          </div>

          <nav className="flex-1 space-y-0.5">
            {NAV_ITEMS.map(({ id, labelKey, icon: Icon }) => {
              const selected = page === id;
              return (
                <button
                  key={id}
                  className="nav-item"
                  data-active={selected}
                  onClick={() => setPage(id)}
                >
                  <Icon size={16} weight={selected ? "fill" : "regular"} />
                  <span>{tr(language, labelKey)}</span>
                </button>
              );
            })}
          </nav>

          {(updateStatus === "available" || updateStatus === "downloading" || updateStatus === "downloaded") && updateInfo ? (
            <button
              className="mt-2 flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-left text-[11.5px] font-medium"
              style={{
                background: "var(--surface-elevated)",
                borderColor: "var(--accent)",
                color: "var(--text)",
                cursor: "pointer",
              }}
              onClick={() => setUpdateModalOpen(true)}
            >
              <span className="flex items-center gap-1.5 truncate">
                <span
                  className="inline-block h-2 w-2 shrink-0 rounded-full"
                  style={{ background: "var(--accent)" }}
                />
                <span className="truncate">
                  {updateStatus === "downloading"
                    ? `下载中 ${(updateProgress?.percent ?? 0).toFixed(0)}%`
                    : `更新 v${updateInfo.latestVersion}`}
                </span>
              </span>
            </button>
          ) : appVersion ? (
            <button
              className="mt-2 flex items-center justify-between rounded-lg px-2.5 py-1.5 text-left font-mono text-[11px] transition-colors"
              style={{
                background: "transparent",
                border: "none",
                color: "var(--text-muted)",
                cursor: "pointer",
              }}
              onClick={() => setPage("settings")}
              title="软件更新与设置"
            >
              <span>v{appVersion}</span>
            </button>
          ) : null}
        </aside>

        <main className="flex-1 overflow-y-auto px-6 py-5">
          <div className="mx-auto max-w-5xl">
            {page === "agents" && <AgentsPage />}
            {page === "skills" && <SkillsPage />}
            {page === "subagents" && <SubagentsPage />}
            {page === "mcp" && <McpPage />}
            {page === "hooks" && <HooksPage />}
            {page === "prompts" && <PromptsPage />}
            {page === "sync" && <SyncSettingsPage />}
            {page === "settings" && <AppSettingsPage />}
          </div>
        </main>

        {toasts.length > 0 && (
          <div className="fixed right-4 bottom-4 z-50 flex flex-col gap-2">
            {toasts.map((t) => (
              <div
                key={t.id}
                className="card floating-shadow flex max-w-sm items-center gap-2 px-3 py-2 text-xs"
                style={{
                  borderColor:
                    t.kind === "error"
                      ? "var(--danger)"
                      : t.kind === "success"
                        ? "var(--success)"
                        : "var(--accent)",
                }}
              >
                <span className="flex-1 break-words">{t.message}</span>
                <button
                  style={{ background: "none", border: "none", color: "var(--text-muted)", cursor: "pointer" }}
                  onClick={() => dismissToast(t.id)}
                >
                  <X size={13} />
                </button>
              </div>
            ))}
          </div>
        )}
        <UpdateModal />
      </div>
    </ErrorBoundary>
  );
}
