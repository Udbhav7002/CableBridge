import { invoke } from "@tauri-apps/api/core";
import { AlertTriangle } from "lucide-react";
import React, { useState } from "react";
import { useClipboardStore } from "../stores/clipboardStore";
import { useFileStore } from "../stores/fileStore";
import { ConflictPolicy } from "../types";

export const ConflictModal: React.FC = () => {
  const pending = useFileStore((s) => s.pendingConflict);
  const setPending = useFileStore((s) => s.setPendingConflict);
  const setConflictPolicy = useFileStore((s) => s.setConflictPolicy);
  const refreshActivePane = useFileStore((s) => s.refreshActivePane);
  const syncFromBackend = useClipboardStore((s) => s.syncFromBackend);
  const [applyAll, setApplyAll] = useState(false);

  if (!pending) return null;

  const choose = async (policy: ConflictPolicy) => {
    if (applyAll) {
      setConflictPolicy(policy);
    }
    const { destOrigin, destDir } = pending;
    setPending(null);
    try {
      await invoke("clipboard_paste", {
        destOrigin,
        destDir,
        conflictPolicy: policy,
      });
      await syncFromBackend();
      await refreshActivePane();
      useFileStore.getState().setLastError(null);
    } catch (err) {
      useFileStore.getState().setLastError(String(err));
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4 cb-fade-in">
      <div className="w-full max-w-md bg-zinc-900 border border-zinc-700 rounded-xl shadow-2xl p-5 space-y-4 cb-pop-in">
        <div className="flex items-start gap-3">
          <AlertTriangle className="w-5 h-5 text-amber-400 shrink-0 mt-0.5" />
          <div>
            <h3 className="text-sm font-semibold text-zinc-100">
              File Conflict
            </h3>
            <p className="text-xs text-zinc-400 mt-1">
              <span className="text-zinc-200 font-medium">{pending.fileName}</span>{" "}
              already exists in the destination folder.
            </p>
          </div>
        </div>

        <label className="flex items-center gap-2 text-xs text-zinc-300 cursor-pointer">
          <input
            type="checkbox"
            checked={applyAll}
            onChange={(e) => setApplyAll(e.target.checked)}
            className="rounded border-zinc-600 bg-zinc-800"
          />
          Apply to all remaining conflicts
        </label>

        <div className="flex items-center justify-end gap-2 pt-2">
          <button
            onClick={() => setPending(null)}
            className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-300"
          >
            Cancel
          </button>
          <button
            onClick={() => choose("skip")}
            className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-100"
          >
            Skip
          </button>
          <button
            onClick={() => choose("keepBoth")}
            className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-100"
          >
            Keep Both
          </button>
          <button
            onClick={() => choose("replace")}
            className="px-3 py-1.5 text-xs rounded-md bg-sky-600 hover:bg-sky-500 text-white font-medium"
          >
            Replace
          </button>
        </div>
      </div>
    </div>
  );
};
