import { invoke } from "@tauri-apps/api/core";
import { ArrowDown, ArrowUp, CheckCircle2, ChevronDown, ChevronUp, X, XCircle } from "lucide-react";
import React, { useState } from "react";
import { useFileStore } from "../stores/fileStore";

function formatMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}

export const TransferDrawer: React.FC = () => {
  const transfers = useFileStore((s) => s.transfers);
  const [collapsed, setCollapsed] = useState(false);

  const list = Object.values(transfers);
  if (list.length === 0) return null;

  const activeCount = list.filter((t) => t.status === "running").length;

  return (
    <div className="fixed bottom-4 right-4 z-40 w-96 bg-zinc-900/95 backdrop-blur-md border border-zinc-700/80 rounded-xl shadow-2xl overflow-hidden cb-slide-up">
      <button
        onClick={() => setCollapsed((c) => !c)}
        className="w-full flex items-center justify-between px-4 py-2.5 bg-zinc-800/70 hover:bg-zinc-800 text-xs font-medium text-zinc-200"
      >
        <span>
          {activeCount > 0
            ? `Transferring (${activeCount} active)`
            : `Transfers (${list.length})`}
        </span>
        {collapsed ? (
          <ChevronUp className="w-4 h-4 text-zinc-400" />
        ) : (
          <ChevronDown className="w-4 h-4 text-zinc-400" />
        )}
      </button>

      {!collapsed && (
        <div className="max-h-60 overflow-y-auto divide-y divide-zinc-800/80">
          {list.map((t) => {
            const pct =
              t.bytesTotal > 0
                ? Math.min(100, Math.round((t.bytesDone / t.bytesTotal) * 100))
                : 100;
            return (
              <div key={t.id} className="p-3 space-y-1.5">
                <div className="flex items-center justify-between text-xs">
                  <div className="flex items-center gap-1.5 truncate">
                    {t.direction === "pull" ? (
                      <ArrowDown className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                    ) : (
                      <ArrowUp className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                    )}
                    <span className="truncate text-zinc-100 font-medium">
                      {t.currentFile}
                    </span>
                  </div>
                  <div className="flex items-center gap-2 shrink-0 text-zinc-400 tabular-nums">
                    <span>{t.mbPerSec.toFixed(1)} MB/s</span>
                    {t.status === "running" && (
                      <button
                        onClick={() => invoke("cancel_transfer", { id: t.id }).catch(() => {})}
                        title="Cancel transfer"
                        className="p-0.5 rounded hover:bg-zinc-700 text-zinc-400 hover:text-white"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    )}
                    {t.status === "completed" && (
                      <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                    )}
                    {(t.status === "error" || t.status === "cancelled") && (
                      <XCircle className="w-3.5 h-3.5 text-rose-400" />
                    )}
                  </div>
                </div>

                <div className="w-full h-1.5 bg-zinc-800 rounded-full overflow-hidden">
                  <div
                    className={`h-full w-full origin-left transition-transform duration-150 ease-out ${
                      t.status === "error" || t.status === "cancelled"
                        ? "bg-rose-500"
                        : t.status === "completed"
                        ? "bg-emerald-500"
                        : "bg-sky-500"
                    }`}
                    style={{ transform: `scaleX(${pct / 100})` }}
                  />
                </div>

                <div className="flex justify-between text-[11px] text-zinc-400 tabular-nums">
                  <span>
                    {t.filesDone} / {t.filesTotal} files
                  </span>
                  <span>
                    {formatMb(t.bytesDone)} / {formatMb(t.bytesTotal)} MB ({pct}%)
                  </span>
                </div>
                {t.error && (
                  <div className="text-[11px] text-rose-400 truncate" title={t.error}>
                    {t.error}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
