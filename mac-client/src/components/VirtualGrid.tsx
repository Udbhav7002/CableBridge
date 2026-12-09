import { useVirtualizer } from "@tanstack/react-virtual";
import { invoke } from "@tauri-apps/api/core";
import {
  File,
  FileArchive,
  FileText,
  Film,
  Folder,
  Image as ImageIcon,
} from "lucide-react";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { useClipboardStore } from "../stores/clipboardStore";
import { useFileStore } from "../stores/fileStore";
import { FileEntry, PaneOrigin } from "../types";

interface VirtualGridProps {
  pane: PaneOrigin;
  entries: FileEntry[];
  selectedPaths: Set<string>;
  viewMode: "grid" | "list";
  onOpenDir: (path: string) => void;
}

function formatBytes(bytes: number): string {
  if (bytes === 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.floor(Math.log(bytes) / Math.log(1024));
  return `${(bytes / Math.pow(1024, idx)).toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

function isPreviewableMedia(entry: FileEntry): boolean {
  if (entry.isDir) return false;
  const ext = entry.name.split(".").pop()?.toLowerCase() ?? "";
  return [
    "jpg",
    "jpeg",
    "png",
    "webp",
    "gif",
    "heic",
    "dng",
    "arw",
    "cr2",
    "cr3",
    "nef",
    "raf",
    "mp4",
    "mov",
    "mkv",
    "webm",
    "pdf",
    "docx",
    "pptx",
    "xlsx",
    "apk",
  ].includes(ext);
}

function FileIcon({ entry }: { entry: FileEntry }) {
  if (entry.isDir) {
    return <Folder className="w-8 h-8 text-sky-400 fill-sky-400/20" />;
  }
  const ext = entry.name.split(".").pop()?.toLowerCase() ?? "";
  if (["mp4", "mov", "mkv", "avi", "webm"].includes(ext)) {
    return <Film className="w-7 h-7 text-purple-400" />;
  }
  if (["jpg", "jpeg", "png", "webp", "dng", "arw", "cr3", "heic"].includes(ext)) {
    return <ImageIcon className="w-7 h-7 text-emerald-400" />;
  }
  if (["zip", "tar", "gz", "7z", "rar"].includes(ext)) {
    return <FileArchive className="w-7 h-7 text-amber-400" />;
  }
  if (["pdf", "txt", "md", "doc", "docx"].includes(ext)) {
    return <FileText className="w-7 h-7 text-rose-400" />;
  }
  return <File className="w-7 h-7 text-zinc-400" />;
}

export const VirtualGrid: React.FC<VirtualGridProps> = ({
  pane,
  entries,
  selectedPaths,
  viewMode,
  onOpenDir,
}) => {
  const parentRef = useRef<HTMLDivElement>(null);
  const cutPaths = useClipboardStore((s) => s.cutPaths);
  const {
    selectEntry,
    setSelectedPaths,
    clearSelection,
    setQuickLookEntry,
    refreshActivePane,
    searchQuery,
  } = useFileStore();

  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    entry: FileEntry | null;
  } | null>(null);
  const [marquee, setMarquee] = useState<{
    startX: number;
    startY: number;
    curX: number;
    curY: number;
  } | null>(null);
  const marqueeRef = useRef<{
    startX: number;
    startY: number;
    additive: boolean;
    baseSelection: Set<string>;
  } | null>(null);

  useEffect(() => {
    const onMouseMove = (e: MouseEvent) => {
      const m = marqueeRef.current;
      const container = parentRef.current;
      if (!m || !container) return;

      const rect = container.getBoundingClientRect();
      const curX = e.clientX - rect.left;
      const curY = e.clientY - rect.top + container.scrollTop;
      setMarquee({ startX: m.startX, startY: m.startY, curX, curY });

      const left = Math.min(m.startX, curX);
      const right = Math.max(m.startX, curX);
      const top = Math.min(m.startY, curY);
      const bottom = Math.max(m.startY, curY);

      const next = m.additive ? new Set(m.baseSelection) : new Set<string>();
      const nodes = container.querySelectorAll<HTMLElement>("[data-entry-path]");
      nodes.forEach((node) => {
        const nr = node.getBoundingClientRect();
        const nLeft = nr.left - rect.left;
        const nRight = nr.right - rect.left;
        const nTop = nr.top - rect.top + container.scrollTop;
        const nBottom = nr.bottom - rect.top + container.scrollTop;

        if (nRight >= left && nLeft <= right && nBottom >= top && nTop <= bottom) {
          const path = node.getAttribute("data-entry-path");
          if (path) next.add(path);
        }
      });
      setSelectedPaths(pane, next);
    };

    const onMouseUp = () => {
      if (marqueeRef.current) {
        marqueeRef.current = null;
        setMarquee(null);
      }
    };

    const onCloseMenu = () => setContextMenu(null);

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("click", onCloseMenu);
    return () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("click", onCloseMenu);
    };
  }, [pane, setSelectedPaths]);

  const filtered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.name.toLowerCase().includes(q));
  }, [entries, searchQuery]);

  const columns = viewMode === "list" ? 1 : 5;
  const rowCount = Math.ceil(filtered.length / columns);

  const rowVirtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => parentRef.current,
    estimateSize: () => (viewMode === "list" ? 40 : 148),
    overscan: 6,
  });

  const commitRename = async (entry: FileEntry) => {
    const trimmed = renameValue.trim();
    setRenamingPath(null);
    if (!trimmed || trimmed === entry.name) return;
    const cmd = pane === "android" ? "android_file_ops" : "mac_file_ops";
    await invoke(cmd, {
      action: "RENAME",
      sources: [entry.path],
      dest: null,
      newName: trimmed,
    });
    await refreshActivePane();
  };

  const handleDoubleClick = (entry: FileEntry) => {
    if (entry.isDir) {
      onOpenDir(entry.path);
    } else if (pane === "android") {
      setQuickLookEntry(entry);
    }
  };

  const startDrag = (e: React.DragEvent, entry: FileEntry) => {
    const selected = selectedPaths.has(entry.path)
      ? filtered.filter((item) => selectedPaths.has(item.path))
      : [entry];
    const payload = {
      origin: pane,
      items: selected.map((item) => ({
        path: item.path,
        name: item.name,
        isDir: item.isDir,
        size: item.size,
      })),
    };
    e.dataTransfer.setData("application/x-fastfiles-drag", JSON.stringify(payload));
    e.dataTransfer.effectAllowed = "copyMove";
  };

  const handleContextAction = async (
    action: "open" | "copy" | "cut" | "paste" | "rename" | "delete"
  ) => {
    const entry = contextMenu?.entry ?? null;
    setContextMenu(null);
    const clipboard = useClipboardStore.getState();
    const store = useFileStore.getState();
    const targets =
      entry && selectedPaths.has(entry.path)
        ? filtered.filter((i) => selectedPaths.has(i.path))
        : entry
        ? [entry]
        : [];

    if (action === "open" && entry) {
      handleDoubleClick(entry);
    } else if (action === "copy" && targets.length > 0) {
      await clipboard.setClipboard("copy", pane, targets);
    } else if (action === "cut" && targets.length > 0) {
      await clipboard.setClipboard("cut", pane, targets);
    } else if (action === "paste") {
      const destDir = store[pane].path;
      if (!destDir) return;
      await invoke("clipboard_paste", {
        destOrigin: pane,
        destDir,
        conflictPolicy: store.conflictPolicy,
      });
      await clipboard.syncFromBackend();
      await store.refreshActivePane();
    } else if (action === "rename" && entry) {
      setRenamingPath(entry.path);
      setRenameValue(entry.name);
    } else if (action === "delete" && targets.length > 0) {
      const cmd = pane === "android" ? "android_file_ops" : "mac_file_ops";
      await invoke(cmd, {
        action: "DELETE",
        sources: targets.map((t) => t.path),
        dest: null,
        newName: null,
      });
      await store.refreshActivePane();
    }
  };

  return (
    <div
      ref={parentRef}
      className="relative flex-1 overflow-y-auto px-3 py-2 focus:outline-none select-none"
      tabIndex={0}
      onContextMenu={(e) => {
        if ((e.target as HTMLElement).closest("[data-entry-path]")) return;
        e.preventDefault();
        setContextMenu({ x: e.clientX, y: e.clientY, entry: null });
      }}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        const target = e.target as HTMLElement;
        if (target.closest("[data-entry-path]") || target.tagName === "INPUT") {
          return;
        }
        const container = parentRef.current;
        if (!container) return;
        const rect = container.getBoundingClientRect();
        const startX = e.clientX - rect.left;
        const startY = e.clientY - rect.top + container.scrollTop;
        const additive = e.metaKey || e.ctrlKey;
        if (!additive) {
          clearSelection(pane);
        }
        marqueeRef.current = {
          startX,
          startY,
          additive,
          baseSelection: new Set(selectedPaths),
        };
        setMarquee({ startX, startY, curX: startX, curY: startY });
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          useFileStore.getState().setActivePane(pane);
        }
      }}
    >
      {marquee && (
        <div
          className="pointer-events-none absolute z-30 bg-sky-500/20 border border-sky-400/80 rounded-sm"
          style={{
            left: Math.min(marquee.startX, marquee.curX),
            top: Math.min(marquee.startY, marquee.curY),
            width: Math.abs(marquee.curX - marquee.startX),
            height: Math.abs(marquee.curY - marquee.startY),
          }}
        />
      )}
      <div
        style={{
          height: `${rowVirtualizer.getTotalSize()}px`,
          width: "100%",
          position: "relative",
        }}
      >
        {rowVirtualizer.getVirtualItems().map((virtualRow) => {
          const startIdx = virtualRow.index * columns;
          const rowItems = filtered.slice(startIdx, startIdx + columns);

          return (
            <div
              key={virtualRow.key}
              style={{
                position: "absolute",
                top: 0,
                left: 0,
                width: "100%",
                height: `${virtualRow.size}px`,
                transform: `translateY(${virtualRow.start}px)`,
              }}
              className={
                viewMode === "list"
                  ? "flex items-center"
                  : "grid grid-cols-5 gap-2.5 py-1"
              }
            >
              {rowItems.map((entry) => {
                const isSelected = selectedPaths.has(entry.path);
                const isCut = cutPaths.has(entry.path);
                const showThumb =
                  pane === "android" &&
                  entry.thumbKey &&
                  isPreviewableMedia(entry);

                if (viewMode === "list") {
                  return (
                    <div
                      key={entry.path}
                      data-entry-path={entry.path}
                      draggable
                      onDragStart={(e) => startDrag(e, entry)}
                      onClick={(e) =>
                        selectEntry(
                          pane,
                          entry.path,
                          e.metaKey || e.ctrlKey,
                          e.shiftKey
                        )
                      }
                      onDoubleClick={() => handleDoubleClick(entry)}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        if (!selectedPaths.has(entry.path)) {
                          selectEntry(pane, entry.path, false);
                        }
                        setContextMenu({ x: e.clientX, y: e.clientY, entry });
                      }}
                      className={`w-full flex items-center gap-3 px-3 py-1.5 rounded-md cursor-default text-sm transition-colors ${
                        isSelected
                          ? "bg-sky-600/30 ring-1 ring-sky-400/60"
                          : "hover:bg-zinc-800/70"
                      } ${isCut ? "opacity-45 border border-dashed border-amber-400/70" : ""}`}
                    >
                      <FileIcon entry={entry} />
                      <span className="flex-1 truncate text-zinc-100">
                        {entry.name}
                      </span>
                      <span className="w-24 text-right text-xs text-zinc-400 tabular-nums">
                        {entry.isDir ? "Folder" : formatBytes(entry.size)}
                      </span>
                      <span className="w-36 text-right text-xs text-zinc-500 tabular-nums">
                        {entry.mtimeMs
                          ? new Date(entry.mtimeMs).toLocaleDateString()
                          : "—"}
                      </span>
                    </div>
                  );
                }

                return (
                  <div
                    key={entry.path}
                    data-entry-path={entry.path}
                    draggable
                    onDragStart={(e) => startDrag(e, entry)}
                    onClick={(e) =>
                      selectEntry(
                        pane,
                        entry.path,
                        e.metaKey || e.ctrlKey,
                        e.shiftKey
                      )
                    }
                    onDoubleClick={() => handleDoubleClick(entry)}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      if (!selectedPaths.has(entry.path)) {
                        selectEntry(pane, entry.path, false);
                      }
                      setContextMenu({ x: e.clientX, y: e.clientY, entry });
                    }}
                    className={`group flex flex-col items-center p-2 rounded-lg cursor-default transition-all ${
                      isSelected
                        ? "bg-sky-500/20 ring-1 ring-sky-400"
                        : "hover:bg-zinc-800/60"
                    } ${isCut ? "opacity-45 border border-dashed border-amber-400/70" : ""}`}
                  >
                    <div className="w-full h-24 rounded-md bg-zinc-900/90 flex items-center justify-center overflow-hidden border border-zinc-800/80">
                      {showThumb ? (
                        <img
                          src={`phone-thumb://localhost/${entry.thumbKey}?path=${encodeURIComponent(
                            entry.path
                          )}&dim=320`}
                          alt={entry.name}
                          loading="lazy"
                          decoding="async"
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <FileIcon entry={entry} />
                      )}
                    </div>

                    {renamingPath === entry.path ? (
                      <input
                        autoFocus
                        value={renameValue}
                        onChange={(e) => setRenameValue(e.target.value)}
                        onBlur={() => commitRename(entry)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") commitRename(entry);
                          if (e.key === "Escape") setRenamingPath(null);
                        }}
                        className="mt-1.5 w-full px-1 py-0.5 text-xs bg-zinc-950 border border-sky-500 rounded text-center text-zinc-100 outline-none"
                      />
                    ) : (
                      <span
                        title={entry.name}
                        className="mt-1.5 w-full text-center text-xs text-zinc-200 truncate"
                      >
                        {entry.name}
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>

      {contextMenu && (
        <div
          style={{ left: contextMenu.x, top: contextMenu.y }}
          className="fixed z-50 w-44 py-1 bg-zinc-900 border border-zinc-700 rounded-lg shadow-2xl text-xs text-zinc-200"
          onClick={(e) => e.stopPropagation()}
        >
          {contextMenu.entry && (
            <>
              <button
                onClick={() => handleContextAction("open")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30"
              >
                {contextMenu.entry.isDir ? "Open Folder" : "QuickLook Preview"}
              </button>
              <button
                onClick={() => handleContextAction("copy")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30"
              >
                Copy (Cmd+C)
              </button>
              <button
                onClick={() => handleContextAction("cut")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30"
              >
                Cut (Cmd+X)
              </button>
              <button
                onClick={() => handleContextAction("rename")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30"
              >
                Rename (F2)
              </button>
              <div className="my-1 border-t border-zinc-800" />
              <button
                onClick={() => handleContextAction("delete")}
                className="w-full text-left px-3 py-1.5 text-rose-400 hover:bg-rose-500/20"
              >
                Delete
              </button>
            </>
          )}
          {!contextMenu.entry && (
            <button
              onClick={() => handleContextAction("paste")}
              className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30"
            >
              Paste Here (Cmd+V)
            </button>
          )}
        </div>
      )}
    </div>
  );
};
