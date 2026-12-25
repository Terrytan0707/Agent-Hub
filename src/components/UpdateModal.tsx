import { ArrowRight, DownloadSimple, X } from "@phosphor-icons/react";
import { useHubStore } from "../lib/store";

function fmtMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(2);
}

export function UpdateModal() {
  const {
    updateModalOpen,
    setUpdateModalOpen,
    updateInfo,
    updateStatus,
    updateProgress,
    downloadedPath,
    updateError,
    startUpdateDownloadAndInstall,
    retryInstallDownloaded,
    cancelUpdateDownload,
  } = useHubStore();

  if (!updateModalOpen || !updateInfo) return null;

  const isDownloading = updateStatus === "downloading";
  const isDownloaded = updateStatus === "downloaded" && !!downloadedPath;
  const percent = Math.max(0, Math.min(100, updateProgress?.percent ?? 0));
  const published = updateInfo.publishedAt ? updateInfo.publishedAt.slice(0, 10) : "";

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
      onClick={() => {
        if (!isDownloading) setUpdateModalOpen(false);
      }}
    >
      <div
        className="card floating-shadow flex w-full max-w-md flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold">发现新版本</h3>
            <span
              className="badge font-mono"
              style={{ background: "var(--surface-elevated)", color: "var(--text)" }}
            >
              v{updateInfo.currentVersion}
              <ArrowRight size={11} />
              v{updateInfo.latestVersion}
            </span>
          </div>
          {!isDownloading && (
            <button
              className="btn btn-ghost btn-sm p-1"
              onClick={() => setUpdateModalOpen(false)}
              aria-label="关闭"
            >
              <X size={15} />
            </button>
          )}
        </div>

        <div className="space-y-3 p-4 text-xs">
          <div className="flex items-center justify-between" style={{ color: "var(--text-muted)" }}>
            <span>{updateInfo.assetName || "安装包"}</span>
            <span>
              {updateInfo.assetSize > 0 ? `${fmtMb(updateInfo.assetSize)} MB` : ""}
              {updateInfo.assetSize > 0 && published ? " · " : ""}
              {published}
            </span>
          </div>

          <div
            className="max-h-52 overflow-y-auto whitespace-pre-wrap rounded-md border p-3 text-xs leading-relaxed"
            style={{
              background: "var(--field-surface)",
              borderColor: "var(--border)",
              color: "var(--text-secondary)",
            }}
          >
            {updateInfo.releaseNotes.trim() || "暂无更新说明"}
          </div>

          {isDownloading && (
            <div className="space-y-1.5">
              <div
                className="h-2 w-full overflow-hidden rounded-full"
                style={{ background: "var(--field-surface)" }}
              >
                <div
                  className="h-full rounded-full transition-all"
                  style={{
                    width: `${percent}%`,
                    background: "var(--accent-strong)",
                  }}
                />
              </div>
              <div
                className="flex items-center justify-between font-mono text-[11px]"
                style={{ color: "var(--text-muted)" }}
              >
                <span>
                  {percent.toFixed(1)}% · {fmtMb(updateProgress?.downloadedBytes ?? 0)}
                  {updateProgress?.totalBytes ? ` / ${fmtMb(updateProgress.totalBytes)} MB` : " MB"}
                </span>
                <span>{fmtMb(updateProgress?.bytesPerSecond ?? 0)} MB/s</span>
              </div>
            </div>
          )}

          {updateError && (
            <div className="rounded-md px-2.5 py-2 text-xs" style={{ background: "var(--danger-soft)", color: "var(--danger)" }}>
              {updateError}
            </div>
          )}
        </div>

        <div
          className="flex items-center justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: "var(--border)" }}
        >
          {isDownloading ? (
            <button className="btn btn-sm" onClick={() => void cancelUpdateDownload()}>
              取消下载
            </button>
          ) : (
            <>
              <button className="btn btn-sm" onClick={() => setUpdateModalOpen(false)}>
                稍后提醒
              </button>
              {isDownloaded ? (
                <button
                  className="btn btn-primary btn-sm"
                  onClick={() => void retryInstallDownloaded()}
                >
                  <DownloadSimple size={14} /> 立即安装并重启
                </button>
              ) : (
                <button
                  className="btn btn-primary btn-sm"
                  onClick={() => void startUpdateDownloadAndInstall()}
                >
                  <DownloadSimple size={14} /> 立即下载并更新
                </button>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
