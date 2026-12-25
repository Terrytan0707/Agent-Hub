import { create } from "zustand";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import {
  api,
  DetectionReport,
  DeviceLocalConfig,
  SchedulerState,
  UpdateCheckResult,
  UpdateProgress,
} from "./api";
import { applyThemePreset, DEFAULT_ACCENT, DEFAULT_THEME_PRESET, normalizeHex } from "./accent";
import type { Lang } from "./i18n";

export interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
}

export type UpdateStatus =
  | "idle"
  | "checking"
  | "available"
  | "latest"
  | "downloading"
  | "downloaded"
  | "error";

interface HubStore {
  report: DetectionReport | null;
  localConfig: DeviceLocalConfig | null;
  scheduler: SchedulerState | null;
  theme: "dark" | "light";
  themePreset: string;
  accentColor: string;
  language: Lang;
  toasts: Toast[];

  appVersion: string;
  updateInfo: UpdateCheckResult | null;
  updateStatus: UpdateStatus;
  updateProgress: UpdateProgress | null;
  downloadedPath: string | null;
  updateError: string;
  updateModalOpen: boolean;

  refreshAgents: () => Promise<void>;
  refreshLocalConfig: () => Promise<void>;
  refreshScheduler: () => Promise<void>;
  loadAppVersion: () => Promise<void>;
  checkForUpdate: (silent?: boolean, sourceOverride?: string) => Promise<void>;
  startUpdateDownloadAndInstall: () => Promise<void>;
  retryInstallDownloaded: () => Promise<void>;
  cancelUpdateDownload: () => Promise<void>;
  setUpdateModalOpen: (open: boolean) => void;
  setTheme: (theme: "dark" | "light") => Promise<void>;
  setThemePreset: (presetId: string) => Promise<void>;
  setAccentColor: (hex: string, persist?: boolean) => Promise<void>;
  setLanguage: (lang: Lang) => Promise<void>;
  pushToast: (kind: Toast["kind"], message: string) => void;
  dismissToast: (id: number) => void;
}

let toastSeq = 1;
let progressUnlisten: UnlistenFn | null = null;

if (typeof document !== "undefined") {
  applyThemePreset(DEFAULT_THEME_PRESET, DEFAULT_ACCENT);
}

export const useHubStore = create<HubStore>((set, get) => ({
  report: null,
  localConfig: null,
  scheduler: null,
  theme: "dark",
  themePreset: DEFAULT_THEME_PRESET,
  accentColor: DEFAULT_ACCENT,
  language: "zh",
  toasts: [],

  appVersion: "",
  updateInfo: null,
  updateStatus: "idle",
  updateProgress: null,
  downloadedPath: null,
  updateError: "",
  updateModalOpen: false,

  refreshAgents: async () => {
    const report = await api.detectAgents();
    set({ report });
  },

  refreshLocalConfig: async () => {
    const localConfig = await api.getDeviceLocal();
    const theme = localConfig.theme === "light" ? "light" : "dark";
    const themePreset = localConfig.themePreset || DEFAULT_THEME_PRESET;
    const accentColor = normalizeHex(localConfig.accentColor ?? "") ?? DEFAULT_ACCENT;
    const language: Lang = localConfig.language === "en" ? "en" : "zh";
    applyThemePreset(themePreset, accentColor, theme);
    set({ localConfig, theme, themePreset, accentColor, language });
  },

  refreshScheduler: async () => {
    try {
      const scheduler = await api.schedulerStatus();
      set({ scheduler });
    } catch {
      // ignore startup race
    }
  },

  loadAppVersion: async () => {
    try {
      const appVersion = await api.appVersion();
      set({ appVersion });
    } catch {
      // ignore
    }
  },

  checkForUpdate: async (silent = false, sourceOverride?: string) => {
    if (get().updateStatus === "checking" || get().updateStatus === "downloading") return;
    set({ updateStatus: "checking", updateError: "" });
    try {
      const info = await api.checkUpdate(sourceOverride);
      if (info.hasUpdate) {
        set({
          updateInfo: info,
          updateStatus: "available",
          updateError: "",
        });
        if (!silent) {
          set({ updateModalOpen: true });
        }
      } else {
        set({
          updateInfo: info,
          updateStatus: "latest",
          updateError: "",
        });
        if (!silent) {
          get().pushToast("success", `当前已是最新版本 v${info.currentVersion}`);
        }
      }
    } catch (e) {
      const msg = String(e);
      if (silent && msg.includes("未配置更新仓库地址")) {
        set({ updateStatus: "idle", updateError: "" });
        return;
      }
      set({ updateStatus: "error", updateError: msg });
      if (!silent) {
        get().pushToast("error", msg);
      }
    }
  },

  startUpdateDownloadAndInstall: async () => {
    const info = get().updateInfo;
    if (!info || get().updateStatus === "downloading") return;
    set({
      updateStatus: "downloading",
      updateProgress: {
        downloadedBytes: 0,
        totalBytes: info.assetSize,
        percent: 0,
        bytesPerSecond: 0,
      },
      updateError: "",
    });

    if (progressUnlisten) {
      progressUnlisten();
      progressUnlisten = null;
    }
    try {
      progressUnlisten = await listen<UpdateProgress>("app-update-progress", (ev) => {
        set({ updateProgress: ev.payload });
      });
      const path = await api.downloadUpdate(info);
      set({
        downloadedPath: path,
        updateStatus: "downloaded",
        updateProgress: null,
      });
      try {
        await api.installDownloadedUpdate(path);
      } catch (installErr) {
        set({ updateError: String(installErr) });
        get().pushToast("error", String(installErr));
      }
    } catch (e) {
      const msg = String(e);
      if (msg.includes("已取消下载")) {
        set({ updateStatus: "available", updateProgress: null, updateError: "" });
      } else {
        set({ updateStatus: "error", updateProgress: null, updateError: msg });
      }
    } finally {
      if (progressUnlisten) {
        progressUnlisten();
        progressUnlisten = null;
      }
    }
  },

  retryInstallDownloaded: async () => {
    const path = get().downloadedPath;
    if (!path) return;
    try {
      await api.installDownloadedUpdate(path);
    } catch (e) {
      const msg = String(e);
      set({ updateError: msg });
      get().pushToast("error", msg);
    }
  },

  cancelUpdateDownload: async () => {
    try {
      await api.cancelUpdateDownload();
    } catch {
      // ignore
    }
  },

  setUpdateModalOpen: (open) => set({ updateModalOpen: open }),

  setTheme: async (theme) => {
    const { themePreset, accentColor } = get();
    applyThemePreset(themePreset, accentColor, theme);
    set({ theme });
    const current = get().localConfig;
    if (current) {
      const updated = { ...current, theme };
      set({ localConfig: updated });
      await api.saveDeviceLocal(updated);
    }
  },

  setThemePreset: async (presetId) => {
    const applied = applyThemePreset(presetId);
    set({
      themePreset: applied.preset.id,
      theme: applied.mode,
      accentColor: applied.accent,
    });
    const current = get().localConfig;
    if (current) {
      const updated: DeviceLocalConfig = {
        ...current,
        themePreset: applied.preset.id,
        theme: applied.mode,
        accentColor: applied.accent,
      };
      set({ localConfig: updated });
      await api.saveDeviceLocal(updated);
    }
  },

  setAccentColor: async (hex, persist = true) => {
    const { theme, themePreset } = get();
    const normalized = applyThemePreset(themePreset, hex, theme).accent;
    set({ accentColor: normalized });
    if (!persist) return;
    const current = get().localConfig;
    if (current) {
      const updated = { ...current, accentColor: normalized };
      set({ localConfig: updated });
      await api.saveDeviceLocal(updated);
    }
  },

  setLanguage: async (language) => {
    set({ language });
    const current = get().localConfig;
    if (current) {
      const updated = { ...current, language };
      set({ localConfig: updated });
      await api.saveDeviceLocal(updated);
    }
  },

  pushToast: (kind, message) => {
    const id = toastSeq++;
    set((s) => ({ toasts: [...s.toasts, { id, kind, message }] }));
    window.setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
    }, 3400);
  },

  dismissToast: (id) => {
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
  },
}));
