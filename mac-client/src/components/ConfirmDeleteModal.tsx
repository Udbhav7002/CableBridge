import { invoke } from "@tauri-apps/api/core";
import { AlertTriangle } from "lucide-react";
import React, { useCallback, useEffect, useState } from "react";
import { useFileStore } from "../stores/fileStore";

export const ConfirmDeleteModal: React.FC = () => {
  const pending = useFileStore((s) => s.pendingDelete);
  const setPending = useFileStore((s) => s.setPendingDelete);
  const refreshActivePane = useFileStore((s) => s.refreshActivePane);
  const setLastError = useFileStore((s) => s.setLastError);
  const [deleting, setDeleting] = useState(false);

  const confirm = useCallback(async () => {
    if (!pending || deleting) return;
    const { pane, paths } = pending;
    setDeleting(true);
    try {
      const cmd = pane === "android" ? "android_file_ops" : "mac_file_ops";
      await invoke(cmd, {
        action: "DELETE",
        sources: paths,
        dest: null,
        newName: null,
      });
      setPending(null);
      await refreshActivePane();
      setLastError(null);
    } catch (err) {
      setPending(null);
      setLastError(String(err));
    } finally {
      setDeleting(false);
    }
  }, [pending, deleting, setPending, refreshActivePane, setLastError]);

  useEffect(() => {
    if (!pending) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        confirm();
      } else if (e.key === "Escape" && !deleting) {
        e.preventDefault();
        e.stopPropagation();
        setPending(null);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [pending, deleting, confirm, setPending]);

  if (!pending) return null;

  const { label } = pending;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4 cb-fade-in"
      onClick={() => !deleting && setPending(null)}
    >
      <div
        className="w-full max-w-md bg-zinc-900 border border-zinc-700 rounded-xl shadow-2xl p-5 space-y-4 cb-pop-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start gap-3">
          <AlertTriangle className="w-5 h-5 text-rose-400 shrink-0 mt-0.5" />
          <div>
            <h3 className="text-sm font-semibold text-zinc-100">
              Delete from Android?
            </h3>
            <p className="text-xs text-zinc-400 mt-1">
              Permanently delete{" "}
              <span className="text-zinc-200 font-medium">{label}</span> from your
              phone? This cannot be undone.
            </p>
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 pt-2">
          <button
            disabled={deleting}
            onClick={() => setPending(null)}
            className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-300 disabled:opacity-50"
          >
            Cancel (Esc)
          </button>
          <button
            autoFocus
            disabled={deleting}
            onClick={confirm}
            className="px-3 py-1.5 text-xs rounded-md bg-rose-600 hover:bg-rose-500 text-white font-medium disabled:opacity-50 focus:outline-none focus:ring-2 focus:ring-rose-400"
          >
            {deleting ? "Deleting..." : "Delete Permanently (Enter)"}
          </button>
        </div>
      </div>
    </div>
  );
};
