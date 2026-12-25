import { useEffect, useState } from "react";
import {
  Check,
  FloppyDisk,
  FolderOpen,
  HardDrives,
  Plug,
  Plus,
  Trash,
} from "@phosphor-icons/react";
import {
  api,
  HubPathsInfo,
  ProxySettings,
  RemoteHostEntry,
} from "../lib/api";
import {
  ACCENT_PRESETS,
  DEFAULT_ACCENT,
  normalizeHex,
  THEME_PRESETS,
} from "../lib/accent";
import { tr } from "../lib/i18n";
import { useHubStore } from "../lib/store";
import { Select } from "../components/Select";
import { Switch } from "../components/Switch";

type Tab = "general" | "proxy" | "hosts";

const EMPTY_HOST: RemoteHostEntry = {
  id: "",
  name: "",
  host: "",
  port: 22,
  user: "",
  keyPath: "",
  enabled: true,
};

export function AppSettingsPage() {
  const {
    localConfig,
    refreshLocalConfig,
    themePreset,
    setThemePreset,
    accentColor,
    setAccentColor,
    language,
    setLanguage,
    appVersion,
    updateInfo,
    updateStatus,
    updateError,
    checkForUpdate,
    setUpdateModalOpen,
    pushToast,
  } = useHubStore();

  const [tab, setTab] = useState<Tab>("general");
  const [paths, setPaths] = useState<HubPathsInfo | null>(null);
  const [deviceName, setDeviceName] = useState(localConfig?.deviceName ?? "");
  const [scanDepth, setScanDepth] = useState(localConfig?.scanDepth ?? 5);
  const [updateSource, setUpdateSource] = useState(localConfig?.updateSource ?? "");
  const [hexDraft, setHexDraft] = useState(accentColor);

  // Proxy state
  const [proxyMode, setProxyMode] = useState<ProxySettings["mode"]>(
    localConfig?.proxy?.mode ?? "system",
  );
  const [proxyUrl, setProxyUrl] = useState(localConfig?.proxy?.url ?? "");
  const [testUrl, setTestUrl] = useState("https://github.com");
  const [proxyTestMsg, setProxyTestMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [testingProxy, setTestingProxy] = useState(false);

  // Remote hosts state
  const [hostDraft, setHostDraft] = useState<RemoteHostEntry | null>(null);
  const [hostTestStatus, setHostTestStatus] = useState<Record<string, { ok: boolean; text: string }>>({});

  useEffect(() => {
    void api.getHubPaths().then(setPaths).catch(() => {});
  }, []);

  useEffect(() => {
    if (!localConfig) return;
    setDeviceName(localConfig.deviceName);
    setScanDepth(localConfig.scanDepth ?? 5);
    setUpdateSource(localConfig.updateSource ?? "");
    setProxyMode(localConfig.proxy?.mode ?? "system");
    setProxyUrl(localConfig.proxy?.url ?? "");
  }, [localConfig]);

  useEffect(() => {
    setHexDraft(accentColor);
  }, [accentColor]);

  if (!localConfig) {
    return (
      <div className="p-8 text-sm" style={{ color: "var(--text-muted)" }}>
        加载中...
      </div>
    );
  }

  const saveLocal = async (patch: Partial<typeof localConfig>, toast?: string) => {
    const next = { ...localConfig, ...patch };
    await api.saveDeviceLocal(next);
    await refreshLocalConfig();
    if (toast) pushToast("success", toast);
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

  const hosts = localConfig.remoteHosts ?? [];

  const pathRows = paths
    ? [
        { label: language === "zh" ? "应用数据目录" : "Data Directory", path: paths.root },
        { label: language === "zh" ? "日志目录" : "Logs Directory", path: paths.logsDir },
        { label: language === "zh" ? "同步与仓库缓存" : "Sync & Repo Cache", path: paths.syncWorkDir },
        { label: language === "zh" ? "备份快照目录" : "Backups Directory", path: paths.backupsDir },
      ]
    : [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-3">
          <h1 className="text-lg font-semibold">{tr(language, "settings.title")}</h1>
          <div className="seg">
            <button data-active={tab === "general"} onClick={() => setTab("general")}>
              {tr(language, "settings.tab.general")}
            </button>
            <button data-active={tab === "proxy"} onClick={() => setTab("proxy")}>
              {tr(language, "settings.tab.proxy")}
            </button>
            <button data-active={tab === "hosts"} onClick={() => setTab("hosts")}>
              {tr(language, "settings.tab.hosts")}
            </button>
          </div>
        </div>
      </div>

      {tab === "general" && (
        <div className="space-y-4">
          {/* Language */}
          <section className="card flex flex-wrap items-center justify-between gap-3 p-4">
            <h2 className="text-sm font-semibold">{language === "zh" ? "界面语言" : "Language"}</h2>
            <div className="seg">
              <button data-active={language === "zh"} onClick={() => void setLanguage("zh")}>
                中文
              </button>
              <button data-active={language === "en"} onClick={() => void setLanguage("en")}>
                English
              </button>
            </div>
          </section>

          {/* Theme Presets */}
          <section className="card space-y-3 p-4">
            <h2 className="text-sm font-semibold">
              {language === "zh" ? "主题预设" : "Theme Presets"}
            </h2>
            <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
              {THEME_PRESETS.map((p) => {
                const active = themePreset === p.id;
                return (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => void setThemePreset(p.id)}
                    className="flex flex-col gap-2 rounded-xl border p-2.5 text-left transition-colors"
                    style={{
                      background: "var(--bg)",
                      borderColor: active ? p.accent : "var(--border)",
                      cursor: "pointer",
                      boxShadow: active ? `0 0 0 1px ${p.accent}` : "none",
                    }}
                  >
                    {/* Mini Wireframe Preview */}
                    <div
                      className="flex h-14 w-full overflow-hidden rounded-lg border p-1.5"
                      style={{ background: p.bg, borderColor: p.border }}
                    >
                      <div
                        className="mr-1.5 w-6 shrink-0 rounded"
                        style={{ background: p.surface, border: `1px solid ${p.border}` }}
                      />
                      <div className="flex flex-1 flex-col justify-between">
                        <div className="h-2 w-10 rounded-full" style={{ background: p.borderStrong }} />
                        <div
                          className="flex items-center justify-between rounded p-1"
                          style={{ background: p.surface, border: `1px solid ${p.border}` }}
                        >
                          <div className="space-y-1">
                            <div className="h-1.5 w-8 rounded-full" style={{ background: p.borderStrong }} />
                            <div className="h-1.5 w-5 rounded-full" style={{ background: p.border }} />
                          </div>
                          <div className="h-3.5 w-3.5 rounded" style={{ background: p.accent }} />
                        </div>
                      </div>
                    </div>
                    <div className="flex items-center justify-between gap-1 px-0.5">
                      <span className="truncate text-xs font-semibold">
                        {language === "zh" ? p.nameZh : p.nameEn}
                      </span>
                      {active && <Check size={13} weight="bold" style={{ color: p.accent }} />}
                    </div>
                    <div className="truncate px-0.5 text-[10.5px]" style={{ color: "var(--text-muted)" }}>
                      {language === "zh" ? p.descZh : p.descEn}
                    </div>
                  </button>
                );
              })}
            </div>
          </section>

          {/* Custom Accent */}
          <section className="card space-y-3 p-4">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-sm font-semibold">
                {language === "zh" ? "强调色" : "Accent Color"}
              </h2>
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void setAccentColor(DEFAULT_ACCENT, true)}
              >
                {language === "zh" ? "恢复默认" : "Reset"}
              </button>
            </div>
            <div className="flex flex-wrap items-center gap-2.5">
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
                      boxShadow: active ? `0 0 0 2px var(--surface), 0 0 0 3.5px ${p.hex}` : "none",
                    }}
                  >
                    {active && <Check size={13} weight="bold" color="#ffffff" />}
                  </button>
                );
              })}
              <input
                type="color"
                value={accentColor}
                onChange={(e) => void setAccentColor(e.target.value, true)}
                className="h-7 w-9 cursor-pointer rounded border-0 bg-transparent p-0"
                title="自定义取色"
              />
              <input
                className="input h-7 w-28 font-mono text-xs"
                value={hexDraft}
                onChange={(e) => setHexDraft(e.target.value)}
                onBlur={commitHex}
                onKeyDown={(e) => {
                  if (e.key === "Enter") commitHex();
                }}
                placeholder="#10b981"
              />
            </div>
          </section>

          {/* General Preferences */}
          <section className="card space-y-3 p-4">
            <h2 className="text-sm font-semibold">
              {language === "zh" ? "通用设置" : "General"}
            </h2>

            <div className="flex flex-wrap items-center justify-between gap-3">
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "设备名称" : "Device Name"}
              </span>
              <div className="flex items-center gap-2">
                <input
                  className="input h-8 w-52 text-xs"
                  value={deviceName}
                  onChange={(e) => setDeviceName(e.target.value)}
                />
                <button
                  className="btn btn-primary btn-sm"
                  disabled={!deviceName.trim() || deviceName.trim() === localConfig.deviceName}
                  onClick={() => void saveLocal({ deviceName: deviceName.trim() }, "已保存")}
                >
                  <FloppyDisk size={13} /> {language === "zh" ? "保存" : "Save"}
                </button>
              </div>
            </div>

            <div
              className="flex flex-wrap items-center justify-between gap-3 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "Skills 默认安装方式" : "Skill Install Mode"}
              </span>
              <Select
                size="sm"
                className="w-36"
                value={localConfig.installMode}
                onChange={(installMode) => void saveLocal({ installMode }, "已更新")}
                options={[
                  { value: "copy", label: language === "zh" ? "复制" : "Copy" },
                  { value: "junction", label: language === "zh" ? "目录联接" : "Junction" },
                  { value: "symlink", label: language === "zh" ? "软链接" : "Symlink" },
                ]}
              />
            </div>

            <div
              className="flex flex-wrap items-center justify-between gap-3 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "日志级别" : "Log Level"}
              </span>
              <div className="seg">
                {(["error", "info", "debug"] as const).map((lvl) => (
                  <button
                    key={lvl}
                    data-active={(localConfig.logLevel ?? "info") === lvl}
                    onClick={() => void saveLocal({ logLevel: lvl })}
                  >
                    {lvl.toUpperCase()}
                  </button>
                ))}
              </div>
            </div>

            <div
              className="flex flex-wrap items-center justify-between gap-3 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "递归扫描深度 (1–20)" : "Scan Depth (1–20)"}
              </span>
              <div className="flex items-center gap-2">
                <input
                  type="number"
                  min={1}
                  max={20}
                  className="input h-8 w-20 text-xs"
                  value={scanDepth}
                  onChange={(e) => setScanDepth(Math.max(1, Math.min(20, Number(e.target.value) || 5)))}
                />
                <button
                  className="btn btn-sm"
                  disabled={scanDepth === (localConfig.scanDepth ?? 5)}
                  onClick={() => void saveLocal({ scanDepth }, "已保存")}
                >
                  {language === "zh" ? "应用" : "Apply"}
                </button>
              </div>
            </div>

            <div
              className="flex items-center justify-between gap-3 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "开机自动启动" : "Launch at startup"}
              </span>
              <Switch
                checked={!!localConfig.autoStart}
                onChange={async (checked) => {
                  try {
                    await api.setAutoStart(checked);
                    await refreshLocalConfig();
                    pushToast("success", checked ? "已开启开机自启" : "已关闭开机自启");
                  } catch (e) {
                    pushToast("error", String(e));
                  }
                }}
              />
            </div>

            <div
              className="flex items-center justify-between gap-3 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "关闭窗口时最小化到托盘" : "Minimize to tray on close"}
              </span>
              <Switch
                checked={localConfig.closeToTray !== false}
                onChange={(checked) => void saveLocal({ closeToTray: checked })}
              />
            </div>
          </section>

          {/* Software Update */}
          <section className="card space-y-3 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <h2 className="text-sm font-semibold">
                  {language === "zh" ? "软件更新" : "Software Update"}
                </h2>
                {appVersion && (
                  <span
                    className="badge font-mono"
                    style={{ background: "var(--surface-elevated)", color: "var(--text-secondary)" }}
                  >
                    v{appVersion}
                  </span>
                )}
              </div>
              {updateStatus === "latest" && (
                <span className="badge" style={{ background: "var(--success-soft)", color: "var(--success)" }}>
                  {language === "zh" ? "已是最新" : "Up to date"}
                </span>
              )}
              {updateStatus === "available" && updateInfo && (
                <span className="badge" style={{ background: "var(--accent-soft)", color: "var(--accent)" }}>
                  {language === "zh" ? `发现 v${updateInfo.latestVersion}` : `v${updateInfo.latestVersion} available`}
                </span>
              )}
              {updateStatus === "checking" && (
                <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  {language === "zh" ? "检查中..." : "Checking..."}
                </span>
              )}
            </div>

            <div className="flex items-center justify-between gap-3">
              <span className="text-xs" style={{ color: "var(--text-muted)" }}>
                {language === "zh" ? "启动时自动检查更新" : "Auto check on startup"}
              </span>
              <Switch
                checked={localConfig.autoCheckUpdate !== false}
                onChange={(autoCheckUpdate) => void saveLocal({ autoCheckUpdate })}
              />
            </div>

            <div
              className="flex flex-wrap items-center justify-between gap-2 border-t pt-3"
              style={{ borderColor: "var(--border)" }}
            >
              <input
                className="input h-8 min-w-[220px] flex-1 font-mono text-xs"
                placeholder="默认：Terrytan0707/Agent-Hub（留空使用官方源）"
                value={updateSource}
                onChange={(e) => setUpdateSource(e.target.value)}
              />
              <button
                className="btn btn-sm"
                disabled={updateSource.trim() === (localConfig.updateSource ?? "")}
                onClick={() =>
                  void saveLocal({ updateSource: updateSource.trim() }, "已保存更新源")
                }
              >
                <FloppyDisk size={13} /> {language === "zh" ? "保存" : "Save"}
              </button>
            </div>

            {updateStatus === "error" && updateError && (
              <div className="text-xs" style={{ color: "var(--danger)" }}>
                {updateError}
              </div>
            )}

            <div className="flex flex-wrap items-center justify-end gap-2">
              <button
                className="btn btn-sm"
                disabled={updateStatus === "checking" || updateStatus === "downloading"}
                onClick={() => void checkForUpdate(false, updateSource.trim() || undefined)}
              >
                {language === "zh" ? "检查更新" : "Check for Updates"}
              </button>
              {updateInfo?.hasUpdate && (
                <button
                  className="btn btn-primary btn-sm"
                  onClick={() => setUpdateModalOpen(true)}
                >
                  {language === "zh"
                    ? `查看并更新 (v${updateInfo.latestVersion})`
                    : `Update to v${updateInfo.latestVersion}`}
                </button>
              )}
            </div>
          </section>

          {/* Local Paths */}
          {pathRows.length > 0 && (
            <section className="card space-y-2.5 p-4">
              <h2 className="text-sm font-semibold">
                {language === "zh" ? "目录与路径" : "Directories"}
              </h2>
              <div className="space-y-2">
                {pathRows.map((row) => (
                  <div
                    key={row.label}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                    style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="font-medium">{row.label}</div>
                      <div className="truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {row.path}
                      </div>
                    </div>
                    <button
                      className="btn btn-sm shrink-0"
                      onClick={() => void api.openFolder(row.path)}
                    >
                      <FolderOpen size={13} /> {language === "zh" ? "打开" : "Open"}
                    </button>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>
      )}

      {tab === "proxy" && (
        <div className="space-y-4">
          <section className="card space-y-3 p-4">
            <h2 className="text-sm font-semibold">
              {language === "zh" ? "代理模式" : "Proxy Mode"}
            </h2>
            <div className="space-y-2">
              {([
                { id: "none", title: "不使用代理", desc: "直连网络" },
                { id: "system", title: "使用系统代理", desc: "读取 HTTP_PROXY / HTTPS_PROXY 环境变量" },
                { id: "manual", title: "手动配置", desc: "指定本地或远端代理地址" },
              ] as const).map((opt) => {
                const selected = proxyMode === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => setProxyMode(opt.id)}
                    className="flex w-full items-center gap-3 rounded-xl border px-3.5 py-2.5 text-left"
                    style={{
                      background: selected ? "var(--surface-elevated)" : "var(--field-surface)",
                      borderColor: selected ? "var(--border-strong)" : "var(--border)",
                      cursor: "pointer",
                    }}
                  >
                    <span
                      className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full border"
                      style={{
                        borderColor: selected ? "var(--accent)" : "var(--border-strong)",
                      }}
                    >
                      {selected && (
                        <span
                          className="h-2 w-2 rounded-full"
                          style={{ background: "var(--accent)" }}
                        />
                      )}
                    </span>
                    <div>
                      <div className="text-xs font-semibold" style={{ color: "var(--text)" }}>
                        {opt.title}
                      </div>
                      <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {opt.desc}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>

            {proxyMode === "manual" && (
              <input
                className="input font-mono text-xs"
                placeholder="http://127.0.0.1:7897"
                value={proxyUrl}
                onChange={(e) => setProxyUrl(e.target.value)}
              />
            )}

            <div className="flex justify-end">
              <button
                className="btn btn-primary btn-sm"
                onClick={() =>
                  void saveLocal({ proxy: { mode: proxyMode, url: proxyUrl.trim() } }, "代理已保存")
                }
              >
                <FloppyDisk size={13} /> 保存设置
              </button>
            </div>
          </section>

          <section className="card space-y-3 p-4">
            <h2 className="text-sm font-semibold">测试连接</h2>
            <div className="flex flex-wrap items-center gap-2">
              <input
                className="input flex-1 font-mono text-xs"
                value={testUrl}
                onChange={(e) => setTestUrl(e.target.value)}
                placeholder="https://github.com"
              />
              <button
                className="btn btn-sm"
                disabled={testingProxy}
                onClick={async () => {
                  setTestingProxy(true);
                  setProxyTestMsg(null);
                  try {
                    const r = await api.testProxy({ mode: proxyMode, url: proxyUrl.trim() }, testUrl);
                    setProxyTestMsg({
                      ok: r.ok,
                      text: `${r.message} · ${r.latencyMs}ms`,
                    });
                  } catch (e) {
                    setProxyTestMsg({ ok: false, text: String(e) });
                  } finally {
                    setTestingProxy(false);
                  }
                }}
              >
                <Plug size={13} /> {testingProxy ? "测试中..." : "测试连接"}
              </button>
            </div>
            {proxyTestMsg && (
              <div
                className="text-xs"
                style={{ color: proxyTestMsg.ok ? "var(--success)" : "var(--danger)" }}
              >
                {proxyTestMsg.text}
              </div>
            )}
          </section>
        </div>
      )}

      {tab === "hosts" && (
        <div className="space-y-4">
          <div className="flex items-center justify-between">
            <span className="text-xs" style={{ color: "var(--text-muted)" }}>
              记录 SSH 远程主机，支持连通性检测
            </span>
            <button
              className="btn btn-primary btn-sm"
              onClick={() =>
                setHostDraft({ ...EMPTY_HOST, id: `host-${Date.now()}` })
              }
            >
              <Plus size={14} /> 添加主机
            </button>
          </div>

          {hostDraft && (
            <section className="card space-y-2.5 p-4">
              <div className="grid gap-2 sm:grid-cols-2">
                <input
                  className="input"
                  placeholder="备注名称，如 开发机"
                  value={hostDraft.name}
                  onChange={(e) => setHostDraft({ ...hostDraft, name: e.target.value })}
                />
                <input
                  className="input font-mono text-xs"
                  placeholder="主机地址 / IP"
                  value={hostDraft.host}
                  onChange={(e) => setHostDraft({ ...hostDraft, host: e.target.value })}
                />
                <input
                  className="input"
                  placeholder="用户名"
                  value={hostDraft.user}
                  onChange={(e) => setHostDraft({ ...hostDraft, user: e.target.value })}
                />
                <input
                  type="number"
                  className="input"
                  placeholder="端口（默认 22）"
                  value={hostDraft.port}
                  onChange={(e) => setHostDraft({ ...hostDraft, port: Number(e.target.value) || 22 })}
                />
                <input
                  className="input sm:col-span-2 font-mono text-xs"
                  placeholder="SSH 私钥路径（可选）"
                  value={hostDraft.keyPath}
                  onChange={(e) => setHostDraft({ ...hostDraft, keyPath: e.target.value })}
                />
              </div>
              <div className="flex justify-end gap-2">
                <button className="btn btn-sm" onClick={() => setHostDraft(null)}>
                  取消
                </button>
                <button
                  className="btn btn-primary btn-sm"
                  disabled={!hostDraft.host.trim() || !hostDraft.user.trim()}
                  onClick={async () => {
                    const entry: RemoteHostEntry = {
                      ...hostDraft,
                      name: hostDraft.name.trim() || hostDraft.host.trim(),
                      host: hostDraft.host.trim(),
                      user: hostDraft.user.trim(),
                      keyPath: hostDraft.keyPath.trim(),
                    };
                    const exists = hosts.some((h) => h.id === entry.id);
                    const nextHosts = exists
                      ? hosts.map((h) => (h.id === entry.id ? entry : h))
                      : [...hosts, entry];
                    await saveLocal({ remoteHosts: nextHosts }, "已保存主机");
                    setHostDraft(null);
                  }}
                >
                  保存
                </button>
              </div>
            </section>
          )}

          {hosts.length === 0 ? (
            <div className="card p-8 text-center text-sm" style={{ color: "var(--text-muted)" }}>
              暂未配置远程主机
            </div>
          ) : (
            <div className="space-y-2">
              {hosts.map((h) => {
                const st = hostTestStatus[h.id];
                return (
                  <div
                    key={h.id}
                    className="card flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <HardDrives size={14} style={{ color: "var(--accent)" }} />
                        <span className="text-sm font-semibold">{h.name}</span>
                        {st && (
                          <span
                            className="text-[11px]"
                            style={{ color: st.ok ? "var(--success)" : "var(--danger)" }}
                          >
                            {st.text}
                          </span>
                        )}
                      </div>
                      <div className="mt-0.5 truncate font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                        {h.user}@{h.host}:{h.port}
                      </div>
                    </div>

                    <div className="flex items-center gap-2">
                      <button
                        className="btn btn-sm"
                        onClick={async () => {
                          setHostTestStatus((p) => ({ ...p, [h.id]: { ok: true, text: "检测中..." } }));
                          try {
                            const r = await api.testRemoteHost(h);
                            setHostTestStatus((p) => ({
                              ...p,
                              [h.id]: { ok: r.ok, text: `${r.message} (${r.latencyMs}ms)` },
                            }));
                          } catch (e) {
                            setHostTestStatus((p) => ({ ...p, [h.id]: { ok: false, text: String(e) } }));
                          }
                        }}
                      >
                        <Plug size={12} /> 测试 SSH
                      </button>
                      <Switch
                        checked={h.enabled}
                        onChange={(enabled) =>
                          void saveLocal({
                            remoteHosts: hosts.map((x) => (x.id === h.id ? { ...x, enabled } : x)),
                          })
                        }
                      />
                      <button className="btn btn-ghost btn-sm" onClick={() => setHostDraft(h)}>
                        编辑
                      </button>
                      <button
                        className="btn btn-danger btn-sm p-1.5"
                        onClick={() =>
                          void saveLocal({ remoteHosts: hosts.filter((x) => x.id !== h.id) }, "已删除")
                        }
                      >
                        <Trash size={13} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
