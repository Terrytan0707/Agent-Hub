import { invoke } from "@tauri-apps/api/core";

export interface AgentManifest {
  id: string;
  displayName: string;
  vendor: string;
  description: string;
  homepage: string;
  detect: {
    dirs: string[];
    files: string[];
    binaries: string[];
    envVars: string[];
  };
  capabilities: {
    skills?: { scanDirs: string[]; pushDir: string };
    subagents?: { dir: string };
    mcp?: {
      driver: string;
      path: string;
      altPaths?: string[];
      rootKey?: string;
      schemaPreset?: string;
      headersKey?: string;
      envKey?: string;
      urlKey?: string;
      omitType?: boolean;
      disabledKey?: string;
      enabledKey?: string;
      idPrefix?: string;
      matchField?: string;
      matchValue?: string;
      unsupportedTransports?: string[];
    };
    memory?: { mainFile: string; rulesDir: string };
    plugins?: {
      driver: string;
      path: string;
      rootKey?: string;
      matchField?: string;
      excludeValues?: string[];
    };
    hooks?: {
      driver: string;
      path: string;
      scanPaths?: string[];
      rootKey?: string;
      matchField?: string;
      matchValue?: string;
    };
    cli?: {
      binary: string;
      versionArgs: string[];
      installCmd?: string;
      updateCmd?: string;
      envKeys: string[];
    };
  };
  isCustom: boolean;
}

export interface LocalAgentOverride {
  enabled: boolean;
  archived: boolean;
  autoDistributeSkills: boolean;
  autoDistributeMcp?: boolean;
  skillsPushDir?: string | null;
  mcpConfigPath?: string | null;
  memoryMainFile?: string | null;
  rulesDir?: string | null;
  pluginsPath?: string | null;
  hooksPath?: string | null;
}

export interface DetectedAgent {
  manifest: AgentManifest;
  detected: boolean;
  evidence: string[];
  active: boolean;
  archived: boolean;
  autoDistributeSkills: boolean;
  localOverride: LocalAgentOverride;
}

export interface UnknownCandidate {
  id: string;
  dir: string;
  reasons: string[];
  suggestedManifest: AgentManifest;
}

export interface DetectionReport {
  active: DetectedAgent[];
  availableTemplates: DetectedAgent[];
  uninstalledGhosts: DetectedAgent[];
  unknownCandidates: UnknownCandidate[];
}

export interface SharedConfig {
  schemaVersion: number;
  remoteRegistryUrl: string;
  defaultSkillCategory: string;
  subagentSourceLang?: string;
}

export interface AutomationSettings {
  autoDistributeSkills: boolean;
  gitAutoPush: boolean;
  autoPullOnStartup: boolean;
  backgroundSyncEnabled: boolean;
  syncIntervalMinutes: number;
  autoBackupEnabled: boolean;
  backupIntervalMinutes: number;
  backupRetention: number;
}

export interface ProxySettings {
  mode: "none" | "system" | "manual";
  url: string;
}

export interface RemoteHostEntry {
  id: string;
  name: string;
  host: string;
  port: number;
  user: string;
  keyPath: string;
  enabled: boolean;
}

export interface HubPathsInfo {
  root: string;
  logsDir: string;
  syncWorkDir: string;
  backupsDir: string;
  skillsDir: string;
  subagentsDir: string;
}

export interface DeviceLocalConfig {
  deviceName: string;
  installMode: "copy" | "junction" | "symlink";
  theme: "dark" | "light";
  themePreset?: string;
  accentColor?: string;
  language?: "zh" | "en";
  logLevel?: "error" | "info" | "debug";
  scanDepth?: number;
  proxy?: ProxySettings;
  remoteHosts?: RemoteHostEntry[];
  autoStart?: boolean;
  closeToTray?: boolean;
  updateSource?: string;
  autoCheckUpdate?: boolean;
  agents: Record<string, LocalAgentOverride>;
  skillDeployments: Record<string, string[]>;
  automation: AutomationSettings;
  ignoredCandidates: string[];
}

export interface SyncScope {
  skills: boolean;
  subagents: boolean;
  mcp: boolean;
  hooks: boolean;
  prompts: boolean;
  registry: boolean;
}

export interface SyncConfig {
  enabled: boolean;
  provider: "git" | "webdav" | "s3";
  scope?: SyncScope;
  git: { repoUrl: string; branch: string; remotePath: string };
  webdav: { baseUrl: string; username: string; password: string; remotePath: string };
  s3: {
    endpoint: string;
    region: string;
    bucket: string;
    prefix: string;
    accessKey: string;
    secretKey: string;
    forcePathStyle: boolean | null;
  };
}

export interface SkillInfo {
  id: string;
  name: string;
  description: string;
  category: string;
  hubPath: string;
  contentHash: string;
  agentStatus: Record<string, string>;
  assignedAgents: string[];
}

export interface SubagentInfo {
  id: string;
  name: string;
  description: string;
  category: string;
  source: string;
  filePath: string;
  installedAgents: string[];
}

export interface SubagentSyncResult {
  lang: string;
  repoUrl: string;
  added: number;
  updated: number;
  unchanged: number;
  total: number;
}

export interface DiscoveredExternalSkill {
  id: string;
  name: string;
  description: string;
  agentId: string;
  path: string;
  contentHash: string;
  inHub: boolean;
  hubMatches: boolean;
}

export interface SkillRepoSource {
  id: string;
  name: string;
  repoUrl: string;
  branch: string;
  lastSyncedAt?: string | null;
  discoveredSkills: string[];
}

export interface BatchResult {
  applied: number;
  skipped: number;
  errors: string[];
}

export interface McpServerEntry {
  id: string;
  name: string;
  description: string;
  tags: string[];
  spec: Record<string, unknown>;
  enabled: boolean;
  targetAgents: string[];
}

export interface McpFieldMeta {
  kind: "env" | "header" | string;
  key: string;
  hasValue: boolean;
}

export interface McpMatrixRow {
  entry: McpServerEntry;
  agentStatus: Record<string, string>;
  transport: string;
  summary: string;
  fields: McpFieldMeta[];
}

export interface DiscoveredExternalMcp {
  entry: McpServerEntry;
  agentId: string;
  inHub: boolean;
}

export interface HookEntry {
  id: string;
  name: string;
  event: string;
  matcher: string;
  command: string;
  commandWindows?: string | null;
  statusMessage?: string | null;
  description: string;
  enabled: boolean;
  timeoutSecs?: number | null;
}

export interface HookMatrixRow {
  entry: HookEntry;
  agentStatus: Record<string, string>;
}

export interface DiscoveredExternalHook {
  id: string;
  name: string;
  event: string;
  matcher: string;
  command: string;
  commandWindows?: string | null;
  statusMessage?: string | null;
  timeoutSecs?: number | null;
  agentId: string;
  sourceLabel: string;
  sourcePath: string;
  inHub: boolean;
}

export interface PluginEntry {
  id: string;
  name: string;
  agentId: string;
  driver: string;
  path: string;
  enabled: boolean;
}

export interface LatencyResult {
  ok: boolean;
  statusCode?: number | null;
  latencyMs: number;
  message: string;
}

export interface PromptTemplate {
  id: string;
  title: string;
  category: string;
  tags: string[];
  content: string;
  updatedAt: string;
}

export interface MemoryModule {
  id: string;
  title: string;
  enabled: boolean;
  content: string;
}

export interface GlobalPromptProfile {
  id: string;
  name: string;
  content: string;
  updatedAt: string;
}

export interface MemoryStore {
  mainContent: string;
  modules: MemoryModule[];
  profiles: GlobalPromptProfile[];
  activeProfileId?: string | null;
}

export interface AgentPromptStatus {
  agentId: string;
  displayName: string;
  targetPath: string;
  exists: boolean;
  status: "synced" | "outdated" | "missing" | string;
  matchedProfileId?: string | null;
  preview: string;
}

export interface DiffPreview {
  agentId: string;
  targetPath: string;
  before: string;
  after: string;
  unifiedDiff: string;
  hasChanges: boolean;
}

export interface BackupEntry {
  id: string;
  targetPath: string;
  backupPath: string;
  reason: string;
  createdAt: string;
  existedBefore: boolean;
}

export interface SnapshotInfo {
  id: string;
  path: string;
  createdAt: string;
  fileCount: number;
  totalBytes: number;
  reason: string;
}

export interface SyncReport {
  provider: string;
  direction: string;
  pushed: number;
  pulled: number;
  conflicts: string[];
  deletedLocal: number;
  deletedRemote: number;
  message: string;
  timestamp: string;
}

export interface DistributeAllReport {
  skillsPushed: number;
  mcpsApplied: number;
  hooksApplied: number;
  promptsApplied: number;
  errors: string[];
}

export interface SchedulerState {
  running: boolean;
  lastAutoSync?: string | null;
  lastAutoBackup?: string | null;
  lastError?: string | null;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseNotes: string;
  publishedAt: string;
  assetName: string;
  downloadUrl: string;
  assetSize: number;
  sha256?: string | null;
  releasePageUrl: string;
  source: string;
}

export interface UpdateProgress {
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  bytesPerSecond: number;
}

export const api = {
  detectAgents: () => invoke<DetectionReport>("cmd_detect_agents"),
  listRegistry: () => invoke<AgentManifest[]>("cmd_list_registry"),
  saveManifest: (manifest: AgentManifest) => invoke<void>("cmd_save_manifest", { manifest }),
  deleteCustomManifest: (agentId: string) => invoke<boolean>("cmd_delete_custom_manifest", { agentId }),
  refreshRemoteRegistry: (url: string) => invoke<number>("cmd_refresh_remote_registry", { url }),
  updateLocalAgent: (agentId: string, ov: LocalAgentOverride) =>
    invoke<void>("cmd_update_local_agent", { agentId, ov }),
  ignoreCandidate: (candidateId: string) => invoke<void>("cmd_ignore_candidate", { candidateId }),

  getSharedConfig: () => invoke<SharedConfig>("cmd_get_shared_config"),
  saveSharedConfig: (cfg: SharedConfig) => invoke<void>("cmd_save_shared_config", { cfg }),
  getDeviceLocal: () => invoke<DeviceLocalConfig>("cmd_get_device_local"),
  saveDeviceLocal: (cfg: DeviceLocalConfig) => invoke<void>("cmd_save_device_local", { cfg }),
  getAutoStart: () => invoke<boolean>("cmd_get_auto_start"),
  setAutoStart: (enabled: boolean) => invoke<boolean>("cmd_set_auto_start", { enabled }),
  getHubPaths: () => invoke<HubPathsInfo>("cmd_get_hub_paths"),
  openFolder: (path: string) => invoke<void>("cmd_open_folder", { path }),
  testProxy: (proxy: ProxySettings, url: string) =>
    invoke<LatencyResult>("cmd_test_proxy", { proxy, url }),
  testRemoteHost: (host: RemoteHostEntry) =>
    invoke<LatencyResult>("cmd_test_remote_host", { host }),

  listSkills: () => invoke<SkillInfo[]>("cmd_list_skills"),
  listSkillCategories: () => invoke<string[]>("cmd_list_skill_categories"),
  addSkillCategory: (name: string) => invoke<string[]>("cmd_add_skill_category", { name }),
  renameSkillCategory: (oldName: string, newName: string) =>
    invoke<string[]>("cmd_rename_skill_category", { oldName, newName }),
  deleteSkillCategory: (name: string) => invoke<string[]>("cmd_delete_skill_category", { name }),
  setSkillCategory: (skillId: string, category: string) =>
    invoke<void>("cmd_set_skill_category", { skillId, category }),

  listSubagents: () => invoke<SubagentInfo[]>("cmd_list_subagents"),
  readSubagentContent: (id: string) => invoke<string>("cmd_read_subagent_content", { id }),
  upsertSubagent: (payload: {
    id: string;
    name: string;
    description: string;
    category: string;
    content: string;
  }) => invoke<SubagentInfo>("cmd_upsert_subagent", payload),
  deleteSubagent: (id: string) => invoke<boolean>("cmd_delete_subagent", { id }),
  installSubagent: (id: string, agentId: string) =>
    invoke<string>("cmd_install_subagent", { id, agentId }),
  uninstallSubagent: (id: string, agentId: string) =>
    invoke<void>("cmd_uninstall_subagent", { id, agentId }),
  importSubagentsDir: (dir: string) =>
    invoke<[number, number, number]>("cmd_import_subagents_dir", { dir }),
  syncBuiltinSubagents: (lang: string) =>
    invoke<SubagentSyncResult>("cmd_sync_builtin_subagents", { lang }),
  scanExternalSkills: () => invoke<DiscoveredExternalSkill[]>("cmd_scan_external_skills"),
  adoptSkill: (sourcePath: string, customId?: string) =>
    invoke<string>("cmd_adopt_skill", { sourcePath, customId: customId ?? null }),
  removeHubSkill: (skillId: string) => invoke<void>("cmd_remove_hub_skill", { skillId }),
  pushSkill: (skillId: string, agentId: string) => invoke<string>("cmd_push_skill", { skillId, agentId }),
  uninstallSkill: (skillId: string, agentId: string) =>
    invoke<void>("cmd_uninstall_skill", { skillId, agentId }),
  autoDistributeSkills: () =>
    invoke<{ pushed: number; skipped: number; errors: string[] }>("cmd_auto_distribute_skills"),
  listSkillSources: () => invoke<SkillRepoSource[]>("cmd_list_skill_sources"),
  addSkillSource: (name: string, repoUrl: string, branch: string) =>
    invoke<SkillRepoSource>("cmd_add_skill_source", { name, repoUrl, branch }),
  removeSkillSource: (id: string) => invoke<boolean>("cmd_remove_skill_source", { id }),
  syncSkillSource: (id: string) => invoke<SkillRepoSource>("cmd_sync_skill_source", { id }),
  installSkillFromSource: (sourceId: string, relPath: string) =>
    invoke<string>("cmd_install_skill_from_source", { sourceId, relPath }),

  listMcp: () => invoke<McpServerEntry[]>("cmd_list_mcp"),
  listMcpMatrix: () => invoke<McpMatrixRow[]>("cmd_list_mcp_matrix"),
  scanAllExternalMcps: () => invoke<DiscoveredExternalMcp[]>("cmd_scan_all_external_mcps"),
  adoptAllMcps: () => invoke<number>("cmd_adopt_all_mcps"),
  adoptMcp: (entry: McpServerEntry) => invoke<McpServerEntry>("cmd_adopt_mcp", { entry }),
  setMcpEnabled: (id: string, enabled: boolean) =>
    invoke<McpServerEntry>("cmd_set_mcp_enabled", { id, enabled }),
  deleteMcpWithAgents: (id: string, removeFromAgents: boolean) =>
    invoke<boolean>("cmd_delete_mcp_with_agents", { id, removeFromAgents }),
  distributeAllMcps: () => invoke<BatchResult>("cmd_distribute_all_mcps"),
  upsertMcp: (entry: McpServerEntry) => invoke<McpServerEntry>("cmd_upsert_mcp", { entry }),
  deleteMcp: (id: string) => invoke<boolean>("cmd_delete_mcp", { id }),
  parseMcpSnippet: (snippet: string) => invoke<McpServerEntry[]>("cmd_parse_mcp_snippet", { snippet }),
  scanAgentMcp: (agentId: string) => invoke<McpServerEntry[]>("cmd_scan_agent_mcp", { agentId }),
  previewMcp: (agentId: string, serverId: string, entry: McpServerEntry | null) =>
    invoke<DiffPreview>("cmd_preview_mcp", { agentId, serverId, entry }),
  applyMcp: (agentId: string, serverId: string, entry: McpServerEntry | null) =>
    invoke<[DiffPreview, string | null]>("cmd_apply_mcp", { agentId, serverId, entry }),

  listHooks: () => invoke<HookEntry[]>("cmd_list_hooks"),
  listHooksMatrix: () => invoke<HookMatrixRow[]>("cmd_list_hooks_matrix"),
  scanExternalHooks: () => invoke<DiscoveredExternalHook[]>("cmd_scan_external_hooks"),
  adoptHook: (item: DiscoveredExternalHook) => invoke<HookEntry>("cmd_adopt_hook", { item }),
  adoptAllHooks: () => invoke<number>("cmd_adopt_all_hooks"),
  distributeAllHooks: () => invoke<BatchResult>("cmd_distribute_all_hooks"),
  upsertHook: (entry: HookEntry) => invoke<HookEntry>("cmd_upsert_hook", { entry }),
  deleteHook: (id: string) => invoke<boolean>("cmd_delete_hook", { id }),
  previewHook: (agentId: string, hookId: string, hook: HookEntry | null) =>
    invoke<DiffPreview>("cmd_preview_hook", { agentId, hookId, hook }),
  applyHook: (agentId: string, hookId: string, hook: HookEntry | null) =>
    invoke<[DiffPreview, string | null]>("cmd_apply_hook", { agentId, hookId, hook }),

  listPlugins: () => invoke<PluginEntry[]>("cmd_list_plugins"),
  togglePlugin: (agentId: string, pluginId: string, enabled: boolean) =>
    invoke<void>("cmd_toggle_plugin", { agentId, pluginId, enabled }),
  installPluginDir: (agentId: string, srcDir: string) =>
    invoke<string>("cmd_install_plugin_dir", { agentId, srcDir }),
  uninstallPlugin: (agentId: string, pluginId: string) =>
    invoke<void>("cmd_uninstall_plugin", { agentId, pluginId }),

  listPrompts: () => invoke<PromptTemplate[]>("cmd_list_prompts"),
  upsertPrompt: (prompt: PromptTemplate) => invoke<PromptTemplate>("cmd_upsert_prompt", { prompt }),
  deletePrompt: (id: string) => invoke<boolean>("cmd_delete_prompt", { id }),
  extractPromptVars: (template: string) => invoke<string[]>("cmd_extract_prompt_vars", { template }),
  renderPrompt: (template: string, values: Record<string, string>) =>
    invoke<string>("cmd_render_prompt", { template, values }),
  loadMemory: () => invoke<MemoryStore>("cmd_load_memory"),
  saveMemory: (store: MemoryStore) => invoke<void>("cmd_save_memory", { store }),
  listGlobalPromptStatuses: () => invoke<AgentPromptStatus[]>("cmd_list_global_prompt_statuses"),
  adoptAgentGlobalPrompt: (agentId: string, profileName?: string) =>
    invoke<GlobalPromptProfile>("cmd_adopt_agent_global_prompt", {
      agentId,
      profileName: profileName ?? null,
    }),
  switchAndSyncAllPrompts: (profileId: string, mode: "merge" | "takeover") =>
    invoke<BatchResult>("cmd_switch_and_sync_all_prompts", { profileId, mode }),
  appendSnippetAllPrompts: (snippet: string) =>
    invoke<BatchResult>("cmd_append_snippet_all_prompts", { snippet }),
  previewMemoryPush: (agentId: string, mode: "merge" | "takeover") =>
    invoke<DiffPreview>("cmd_preview_memory_push", { agentId, mode }),
  applyMemoryPush: (agentId: string, mode: "merge" | "takeover", pushRules: boolean) =>
    invoke<[DiffPreview, string | null, number]>("cmd_apply_memory_push", {
      agentId,
      mode,
      pushRules,
    }),

  getSyncConfig: () => invoke<SyncConfig>("cmd_get_sync_config"),
  saveSyncConfig: (cfg: SyncConfig) => invoke<void>("cmd_save_sync_config", { cfg }),
  testSyncConnection: (cfg: SyncConfig) => invoke<string>("cmd_test_sync_connection", { cfg }),
  runSync: () => invoke<SyncReport>("cmd_run_sync"),
  runPull: () => invoke<SyncReport>("cmd_run_pull"),
  runPush: () => invoke<SyncReport>("cmd_run_push"),
  distributeAllAssets: () => invoke<DistributeAllReport>("cmd_distribute_all_assets"),
  listSyncLogs: () => invoke<SyncReport[]>("cmd_list_sync_logs"),
  schedulerStatus: () => invoke<SchedulerState>("cmd_scheduler_status"),
  listBackups: (targetFilter?: string) =>
    invoke<BackupEntry[]>("cmd_list_backups", { targetFilter: targetFilter ?? null }),
  restoreBackup: (backupId: string) => invoke<string>("cmd_restore_backup", { backupId }),
  listSnapshots: () => invoke<SnapshotInfo[]>("cmd_list_snapshots"),
  createSnapshot: (reason: string) => invoke<SnapshotInfo>("cmd_create_snapshot", { reason }),
  restoreSnapshot: (snapshotId: string) => invoke<SnapshotInfo>("cmd_restore_snapshot", { snapshotId }),

  appVersion: () => invoke<string>("cmd_app_version"),
  checkUpdate: (sourceOverride?: string) =>
    invoke<UpdateCheckResult>("cmd_check_update", { sourceOverride: sourceOverride ?? null }),
  downloadUpdate: (info: UpdateCheckResult) => invoke<string>("cmd_download_update", { info }),
  cancelUpdateDownload: () => invoke<void>("cmd_cancel_update_download"),
  installDownloadedUpdate: (path: string) => invoke<void>("cmd_install_downloaded_update", { path }),
};
