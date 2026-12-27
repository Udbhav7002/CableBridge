import { X } from "lucide-react";
import React, { useEffect } from "react";
import { useFileStore } from "../stores/fileStore";

export const QuickLookModal: React.FC = () => {
  const entry = useFileStore((s) => s.quickLookEntry);
  const setQuickLookEntry = useFileStore((s) => s.setQuickLookEntry);

  useEffect(() => {
    if (!entry) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === " ") {
        e.preventDefault();
        setQuickLookEntry(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [entry, setQuickLookEntry]);

  if (!entry) return null;

  const ext = entry.name.split(".").pop()?.toLowerCase() ?? "";
  const isVideo = ["mp4", "mov", "mkv", "webm", "m4v"].includes(ext);

  return (
    <div
      className="fixed inset-0 z-50 bg-black/80 backdrop-blur-md flex flex-col items-center justify-center p-6 cb-fade-in"
      onClick={() => setQuickLookEntry(null)}
    >
      <div
        className="relative max-w-5xl w-full max-h-[85vh] bg-zinc-900 border border-zinc-700/80 rounded-xl shadow-2xl overflow-hidden flex flex-col cb-pop-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-4 py-2.5 border-b border-zinc-800 bg-zinc-900/95">
          <div className="flex items-center gap-3 truncate">
            <span className="text-sm font-medium text-zinc-100 truncate">
              {entry.name}
            </span>
            <span className="text-xs text-zinc-400">
              {(entry.size / (1024 * 1024)).toFixed(2)} MB
            </span>
          </div>
          <button
            onClick={() => setQuickLookEntry(null)}
            className="p-1 rounded hover:bg-zinc-800 text-zinc-400 hover:text-zinc-100"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 flex items-center justify-center bg-black p-4 overflow-hidden">
          {isVideo ? (
            <video
              controls
              autoPlay
              className="max-h-[72vh] max-w-full rounded"
              src={`phone-stream://localhost/stream?path=${encodeURIComponent(
                entry.path
              )}&size=${entry.size}`}
            />
          ) : (
            <img
              src={`phone-thumb://localhost/${entry.thumbKey}?path=${encodeURIComponent(
                entry.path
              )}&dim=1600`}
              alt={entry.name}
              className="max-h-[72vh] max-w-full object-contain rounded"
            />
          )}
        </div>
      </div>
    </div>
  );
};
