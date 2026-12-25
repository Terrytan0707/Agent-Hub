import { useEffect, useState } from "react";
import {
  Archive,
  ArrowsLeftRight,
  CloudArrowDown,
  CloudArrowUp,
  FloppyDisk,
  PaperPlaneTilt,
  Plug,
} from "@phosphor-icons/react";
import { api, SnapshotInfo, SyncConfig, SyncReport, SyncScope } from "../lib/api";
import { useHubStore } from "../lib/store";
import { Switch } from "../components/Switch";

const DEFAULT_SCOPE: SyncScope = {
  skills: true,
  subagents: true,
  mcp: true,
  hooks: true,
  prompts: true,
  registry: true,
};

const SCOPE_ITEMS: { key: keyof SyncScope; label: string }[] = [
  { key: "skills", label: "Skills 与分类" },
  { key: "subagents", label: "子代理角色库" },
  { key: "mcp", label: "MCP 服务配置" },
  { key: "hooks", label: "Hooks 规则" },
  { key: "prompts", label: "全局提示词与 Rules" },
  { key: "registry", label: "智能体清单" },
];

export function SyncSettingsPage() {
  const { localConfig, refreshLocalConfig, scheduler, refreshScheduler, pushToast } = useHubStore();
  const [syncCfg, setSyncCfg] = useState<SyncConfig | null>(null);
  const [logs, setLogs] = useState<SyncReport[]>([]);
  const [snaps, setSnaps] = useState<SnapshotInfo[]>([]);
  const [busy, setBusy] = useState(false);

  const load = async () => {
    try {
      const [sc, lg, sn] = await Promise.all([
        api.getSyncConfig(),
        api.listSyncLogs(),
        api.listSnapshots(),
      ]);
      setSyncCfg({ ...sc, scope: { ...DEFAULT_SCOPE, ...(sc.scope ?? {}) } });
      setLogs(lg);
      setSnaps(sn);
      await refreshScheduler();
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  useEffect(() => {
    void load();
  }, []);

  if (!syncCfg || !localConfig) {
    return (
      <div className="p-8 text-sm" style={{ color: "var(--text-muted)" }}>
        加载中...
      </div>
    );
  }

  const scope: SyncScope = { ...DEFAULT_SCOPE, ...(syncCfg.scope ?? {}) };
  const enabledScopeCount = SCOPE_ITEMS.filter((it) => scope[it.key]).length;

  const updateSyncCfg = async (next: SyncConfig, toast?: string) => {
    setSyncCfg(next);
    await api.saveSyncConfig(next);
    if (toast) pushToast("success", toast);
  };

  const updateScope = async (key: keyof SyncScope, val: boolean) => {
    const next: SyncConfig = { ...syncCfg, scope: { ...scope, [key]: val } };
    await updateSyncCfg(next);
  };

  const updateAuto = async (patch: Partial<typeof localConfig.automation>) => {
    const next = { ...localConfig, automation: { ...localConfig.automation, ...patch } };
    await api.saveDeviceLocal(next);
    await refreshLocalConfig();
  };

  const runAction = async (fn: () => Promise<SyncReport>) => {
    setBusy(true);
    try {
      await api.saveSyncConfig(syncCfg);
      const rep = await fn();
      pushToast("success", rep.message);
      await load();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusy(false);
    }
  };

  const lastLog = logs[0] ?? null;
  const provider = syncCfg.provider;

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between gap-3">
        <h1 className="text-lg font-semibold">同步设置</h1>
        <span className="text-xs" style={{ color: "var(--text-muted)" }}>
          本机：{localConfig.deviceName}
        </span>
      </div>

      {/* Sync Provider Switcher Card */}
      <section className="card space-y-3.5 p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="seg">
            {(["git", "webdav", "s3"] as const).map((p) => (
              <button
                key={p}
                data-active={provider === p}
                onClick={() => void updateSyncCfg({ ...syncCfg, provider: p })}
              >
                {p === "git" ? "Git" : p === "webdav" ? "WebDAV" : "S3 存储"}
              </button>
            ))}
          </div>
          <label className="flex items-center gap-2 text-xs" style={{ color: "var(--text-muted)" }}>
            <span>{syncCfg.enabled ? "已启用" : "已停用"}</span>
            <Switch
              checked={syncCfg.enabled}
              onChange={(enabled) => void updateSyncCfg({ ...syncCfg, enabled })}
            />
          </label>
        </div>

        {provider === "git" && (
          <div className="grid gap-2.5 sm:grid-cols-4">
            <input
              className="input sm:col-span-2 font-mono text-xs"
              placeholder="仓库地址（HTTPS / SSH / 本地路径）"
              value={syncCfg.git.repoUrl}
              onChange={(e) => setSyncCfg({ ...syncCfg, git: { ...syncCfg.git, repoUrl: e.target.value } })}
            />
            <input
              className="input"
              placeholder="分支"
              value={syncCfg.git.branch}
              onChange={(e) => setSyncCfg({ ...syncCfg, git: { ...syncCfg.git, branch: e.target.value } })}
            />
            <input
              className="input"
              placeholder="子目录（可选）"
              value={syncCfg.git.remotePath}
              onChange={(e) => setSyncCfg({ ...syncCfg, git: { ...syncCfg.git, remotePath: e.target.value } })}
            />
          </div>
        )}

        {provider === "webdav" && (
          <div className="space-y-2.5">
            <div className="grid gap-2.5 sm:grid-cols-3">
              <input
                className="input font-mono text-xs"
                placeholder="Base URL"
                value={syncCfg.webdav.baseUrl}
                onChange={(e) => setSyncCfg({ ...syncCfg, webdav: { ...syncCfg.webdav, baseUrl: e.target.value } })}
              />
              <input
                className="input"
                placeholder="用户名"
                value={syncCfg.webdav.username}
                onChange={(e) => setSyncCfg({ ...syncCfg, webdav: { ...syncCfg.webdav, username: e.target.value } })}
              />
              <input
                className="input"
                placeholder="远程目录"
                value={syncCfg.webdav.remotePath}
                onChange={(e) => setSyncCfg({ ...syncCfg, webdav: { ...syncCfg.webdav, remotePath: e.target.value } })}
              />
            </div>
            <input
              type="password"
              className="input"
              placeholder="密码（仅存本机）"
              value={syncCfg.webdav.password ?? ""}
              onChange={(e) =>
                setSyncCfg({ ...syncCfg, webdav: { ...syncCfg.webdav, password: e.target.value } })
              }
            />
          </div>
        )}

        {provider === "s3" && (
          <div className="space-y-2.5">
            <div className="grid gap-2.5 sm:grid-cols-2">
              <input
                className="input font-mono text-xs"
                placeholder="Endpoint"
                value={syncCfg.s3.endpoint}
                onChange={(e) => setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, endpoint: e.target.value } })}
              />
              <input
                className="input"
                placeholder="Bucket"
                value={syncCfg.s3.bucket}
                onChange={(e) => setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, bucket: e.target.value } })}
              />
              <input
                className="input"
                placeholder="Region"
                value={syncCfg.s3.region}
                onChange={(e) => setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, region: e.target.value } })}
              />
              <input
                className="input"
                placeholder="前缀路径"
                value={syncCfg.s3.prefix}
                onChange={(e) => setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, prefix: e.target.value } })}
              />
            </div>
            <div className="grid gap-2.5 sm:grid-cols-2">
              <input
                className="input font-mono text-xs"
                placeholder="Access Key（仅存本机）"
                value={syncCfg.s3.accessKey ?? ""}
                onChange={(e) =>
                  setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, accessKey: e.target.value } })
                }
              />
              <input
                type="password"
                className="input font-mono text-xs"
                placeholder="Secret Key（仅存本机）"
                value={syncCfg.s3.secretKey ?? ""}
                onChange={(e) =>
                  setSyncCfg({ ...syncCfg, s3: { ...syncCfg.s3, secretKey: e.target.value } })
                }
              />
            </div>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-end gap-2">
          <button
            className="btn btn-sm"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                const msg = await api.testSyncConnection(syncCfg);
                pushToast("success", msg);
              } catch (e) {
                pushToast("error", String(e));
              } finally {
                setBusy(false);
              }
            }}
          >
            <Plug size={13} /> 测试连接
          </button>
          <button
            className="btn btn-primary btn-sm"
            onClick={() => void updateSyncCfg(syncCfg, "已保存")}
          >
            <FloppyDisk size={13} /> 保存
          </button>
        </div>
      </section>

      {/* Sync Scope Card */}
      <section className="card space-y-3 p-4">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <h2 className="text-sm font-semibold">允许同步的内容</h2>
            <span className="badge" style={{ background: "var(--surface-elevated)", color: "var(--text-muted)" }}>
              已开启 {enabledScopeCount}/{SCOPE_ITEMS.length}
            </span>
          </div>
          {enabledScopeCount < SCOPE_ITEMS.length && (
            <button
              className="btn btn-ghost btn-sm"
              onClick={() => void updateSyncCfg({ ...syncCfg, scope: { ...DEFAULT_SCOPE } })}
            >
              全部开启
            </button>
          )}
        </div>

        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {SCOPE_ITEMS.map((item) => (
            <label
              key={item.key}
              className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs"
              style={{ borderColor: "var(--border)", background: "var(--bg)" }}
            >
              <span>{item.label}</span>
              <Switch
                checked={scope[item.key]}
                onChange={(v) => void updateScope(item.key, v)}
              />
            </label>
          ))}
        </div>
      </section>

      {/* Sync Actions Card */}
      <section className="card space-y-3 p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">执行同步与分发</h2>
          {lastLog && (
            <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
              上次：{lastLog.timestamp.slice(0, 19).replace("T", " ")} · {lastLog.message}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <button className="btn btn-sm" disabled={busy} onClick={() => void runAction(api.runPull)}>
            <CloudArrowDown size={14} /> 立即拉取
          </button>
          <button className="btn btn-sm" disabled={busy} onClick={() => void runAction(api.runPush)}>
            <CloudArrowUp size={14} /> 立即推送
          </button>
          <button className="btn btn-primary btn-sm" disabled={busy} onClick={() => void runAction(api.runSync)}>
            <ArrowsLeftRight size={14} /> 双向同步
          </button>
          <button
            className="btn btn-sm"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                const r = await api.distributeAllAssets();
                pushToast(
                  r.errors.length > 0 ? "info" : "success",
                  `已分发：Skills ${r.skillsPushed} · MCP ${r.mcpsApplied} · Hooks ${r.hooksApplied} · 提示词 ${r.promptsApplied}`,
                );
              } catch (e) {
                pushToast("error", String(e));
              } finally {
                setBusy(false);
              }
            }}
          >
            <PaperPlaneTilt size={14} /> 分发全部到本机
          </button>
        </div>
      </section>

      {/* Auto Sync Strategy Card */}
      <section className="card space-y-3 p-4">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold">自动同步策略</h2>
          {scheduler && (
            <span
              className="badge"
              style={{
                background: scheduler.running ? "var(--success-soft)" : "var(--surface-elevated)",
                color: scheduler.running ? "var(--success)" : "var(--text-muted)",
              }}
            >
              {scheduler.running ? "后台运行中" : "已停止"}
            </span>
          )}
        </div>

        <div className="grid gap-2.5 sm:grid-cols-2">
          <label className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs" style={{ borderColor: "var(--border)" }}>
            <span>变更自动推送</span>
            <Switch
              checked={localConfig.automation.gitAutoPush}
              onChange={(gitAutoPush) => void updateAuto({ gitAutoPush })}
            />
          </label>
          <label className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs" style={{ borderColor: "var(--border)" }}>
            <span>启动自动拉取</span>
            <Switch
              checked={localConfig.automation.autoPullOnStartup}
              onChange={(autoPullOnStartup) => void updateAuto({ autoPullOnStartup })}
            />
          </label>
          <label className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs" style={{ borderColor: "var(--border)" }}>
            <span>Skills 自动分发到本机</span>
            <Switch
              checked={localConfig.automation.autoDistributeSkills}
              onChange={(autoDistributeSkills) => void updateAuto({ autoDistributeSkills })}
            />
          </label>
          <div className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2 text-xs" style={{ borderColor: "var(--border)" }}>
            <span className="shrink-0">定时同步（分钟）</span>
            <div className="flex items-center gap-2.5">
              <input
                type="number"
                className="input w-20 py-1 text-center text-xs"
                value={localConfig.automation.syncIntervalMinutes}
                onChange={(e) =>
                  void updateAuto({ syncIntervalMinutes: Math.max(1, Number(e.target.value) || 30) })
                }
              />
              <Switch
                checked={localConfig.automation.backgroundSyncEnabled}
                onChange={(backgroundSyncEnabled) => void updateAuto({ backgroundSyncEnabled })}
              />
            </div>
          </div>
        </div>
      </section>

      {/* Collapsed Backups & Logs */}
      <div className="space-y-2">
        <details className="fold">
          <summary>
            <span className="flex items-center gap-1.5">
              <Archive size={14} /> 备份快照（{snaps.length}）
            </span>
          </summary>
          <div className="space-y-2 p-3">
            <div className="flex justify-end">
              <button
                className="btn btn-sm"
                onClick={async () => {
                  await api.createSnapshot("manual");
                  await load();
                  pushToast("success", "已创建快照");
                }}
              >
                立即备份
              </button>
            </div>
            {snaps.length === 0 ? (
              <div className="py-3 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                暂无快照
              </div>
            ) : (
              snaps.slice(0, 12).map((s) => (
                <div
                  key={s.id}
                  className="flex items-center justify-between rounded-lg border px-3 py-2 text-xs"
                  style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                >
                  <div>
                    <div className="font-medium">{s.id}</div>
                    <div style={{ color: "var(--text-muted)" }}>
                      {s.fileCount} 文件 · {s.reason}
                    </div>
                  </div>
                  <button
                    className="btn btn-sm"
                    onClick={async () => {
                      await api.restoreSnapshot(s.id);
                      await load();
                      pushToast("success", "已恢复快照");
                    }}
                  >
                    恢复
                  </button>
                </div>
              ))
            )}
          </div>
        </details>

        <details className="fold">
          <summary>同步记录（{logs.length}）</summary>
          <div className="space-y-1.5 p-3">
            {logs.length === 0 ? (
              <div className="py-3 text-center text-xs" style={{ color: "var(--text-muted)" }}>
                暂无记录
              </div>
            ) : (
              logs.slice(0, 20).map((lg, i) => (
                <div
                  key={`${lg.timestamp}-${i}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-1.5 text-xs"
                  style={{ borderColor: "var(--border)", background: "var(--bg)" }}
                >
                  <span>{lg.message}</span>
                  <span className="font-mono text-[11px]" style={{ color: "var(--text-muted)" }}>
                    {lg.timestamp.slice(0, 19).replace("T", " ")}
                  </span>
                </div>
              ))
            )}
          </div>
        </details>
      </div>
    </div>
  );
}
