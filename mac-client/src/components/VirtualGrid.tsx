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
import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useClipboardStore } from "../stores/clipboardStore";
import { useFileStore, smartRootTargetPath } from "../stores/fileStore";
import { FileEntry, PaneOrigin } from "../types";
import {
  extractConflictFileName,
  formatBytes,
  isPreviewableMedia as isPreviewableName,
} from "../utils/format";

interface VirtualGridProps {
  pane: PaneOrigin;
  entries: FileEntry[];
  selectedPaths: Set<string>;
  viewMode: "grid" | "list";
  onOpenDir: (path: string) => void;
}

// Track already-decoded thumbnail URLs so scrolling back renders instantly with zero flicker
const loadedThumbUrls = new Set<string>();

function isPreviewableMedia(entry: FileEntry): boolean {
  return isPreviewableName(entry.name, entry.isDir);
}

function isContainPreview(name: string): boolean {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  return ["apk", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx"].includes(ext);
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

interface ThumbImgProps {
  src: string;
  alt: string;
  contain: boolean;
  entry: FileEntry;
}

const ThumbImg = React.memo<ThumbImgProps>(({ src, alt, contain, entry }) => {
  const [loaded, setLoaded] = useState(() => loadedThumbUrls.has(src));
  const [failed, setFailed] = useState(false);

  if (failed) {
    return <FileIcon entry={entry} />;
  }

  return (
    <img
      src={src}
      alt={alt}
      loading="lazy"
      decoding="async"
      onLoad={() => {
        loadedThumbUrls.add(src);
        setLoaded(true);
      }}
      onError={() => setFailed(true)}
      className={`w-full h-full ${
        contain ? "object-contain p-1.5" : "object-cover"
      } ${loaded ? "opacity-100 cb-thumb-loaded" : "opacity-0"}`}
    />
  );
});

interface GridTileProps {
  pane: PaneOrigin;
  entry: FileEntry;
  isSelected: boolean;
  isCut: boolean;
  isRenaming: boolean;
  renameValue: string;
  viewMode: "grid" | "list";
  onSelect: (path: string, multi: boolean, range: boolean) => void;
  onDoubleClick: (entry: FileEntry) => void;
  onContextMenu: (e: React.MouseEvent, entry: FileEntry) => void;
  onDragStart: (e: React.DragEvent, entry: FileEntry) => void;
  onRenameChange: (v: string) => void;
  onRenameCommit: (entry: FileEntry) => void;
  onRenameCancel: () => void;
}

const GridTile = React.memo<GridTileProps>(
  ({
    pane,
    entry,
    isSelected,
    isCut,
    isRenaming,
    renameValue,
    viewMode,
    onSelect,
    onDoubleClick,
    onContextMenu,
    onDragStart,
    onRenameChange,
    onRenameCommit,
    onRenameCancel,
  }) => {
    const showThumb =
      pane === "android" && Boolean(entry.thumbKey) && isPreviewableMedia(entry);

    if (viewMode === "list") {
      return (
        <div
          data-entry-path={entry.path}
          draggable
          onDragStart={(e) => onDragStart(e, entry)}
          onClick={(e) =>
            onSelect(entry.path, e.metaKey || e.ctrlKey, e.shiftKey)
          }
          onDoubleClick={() => onDoubleClick(entry)}
          onContextMenu={(e) => onContextMenu(e, entry)}
          className={`w-full flex items-center gap-3 px-3 py-1.5 rounded-md cursor-default text-sm transition-[background-color,box-shadow,opacity] duration-100 ${
            isSelected
              ? "bg-sky-600/30 ring-1 ring-sky-400/60"
              : "hover:bg-zinc-800/70"
          } ${isCut ? "opacity-45 border border-dashed border-amber-400/70" : ""}`}
        >
          <FileIcon entry={entry} />
          <span className="flex-1 truncate text-zinc-100">{entry.name}</span>
          <span className="w-24 text-right text-xs text-zinc-400 tabular-nums">
            {entry.isDir ? "Folder" : formatBytes(entry.size)}
          </span>
          <span className="w-36 text-right text-xs text-zinc-500 tabular-nums">
            {entry.mtimeMs ? new Date(entry.mtimeMs).toLocaleDateString() : "—"}
          </span>
        </div>
      );
    }

    const thumbSrc = showThumb
      ? `phone-thumb://localhost/${entry.thumbKey}?path=${encodeURIComponent(
          entry.path
        )}&dim=320`
      : "";

    return (
      <div
        data-entry-path={entry.path}
        draggable
        onDragStart={(e) => onDragStart(e, entry)}
        onClick={(e) =>
          onSelect(entry.path, e.metaKey || e.ctrlKey, e.shiftKey)
        }
        onDoubleClick={() => onDoubleClick(entry)}
        onContextMenu={(e) => onContextMenu(e, entry)}
        className={`group flex flex-col items-center p-2 rounded-lg cursor-default transition-[transform,background-color,box-shadow,opacity] duration-120 ease-out active:scale-[0.985] ${
          isSelected
            ? "bg-sky-500/20 ring-1 ring-sky-400"
            : "hover:bg-zinc-800/60"
        } ${isCut ? "opacity-45 border border-dashed border-amber-400/70" : ""}`}
      >
        <div className="w-full h-24 rounded-md bg-zinc-900/90 flex items-center justify-center overflow-hidden border border-zinc-800/80">
          {showThumb ? (
            <ThumbImg
              src={thumbSrc}
              alt={entry.name}
              contain={isContainPreview(entry.name)}
              entry={entry}
            />
          ) : (
            <FileIcon entry={entry} />
          )}
        </div>

        {isRenaming ? (
          <input
            autoFocus
            value={renameValue}
            onChange={(e) => onRenameChange(e.target.value)}
            onBlur={() => onRenameCommit(entry)}
            onKeyDown={(e) => {
              if (e.key === "Enter") onRenameCommit(entry);
              if (e.key === "Escape") onRenameCancel();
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
  }
);

export const VirtualGrid: React.FC<VirtualGridProps> = ({
  pane,
  entries,
  selectedPaths,
  viewMode,
  onOpenDir,
}) => {
  const parentRef = useRef<HTMLDivElement>(null);
  const cutPaths = useClipboardStore((s) => s.cutPaths);

  // Granular Zustand selectors — never re-render the grid on unrelated store changes
  const selectEntry = useFileStore((s) => s.selectEntry);
  const setSelectedPaths = useFileStore((s) => s.setSelectedPaths);
  const clearSelection = useFileStore((s) => s.clearSelection);
  const setQuickLookEntry = useFileStore((s) => s.setQuickLookEntry);
  const refreshActivePane = useFileStore((s) => s.refreshActivePane);
  const searchQuery = useFileStore((s) => s.searchQuery);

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
    rafId: number | null;
    lastClientX: number;
    lastClientY: number;
  } | null>(null);

  useEffect(() => {
    const updateMarquee = () => {
      const m = marqueeRef.current;
      const container = parentRef.current;
      if (!m || !container) return;
      m.rafId = null;

      const rect = container.getBoundingClientRect();
      const curX = m.lastClientX - rect.left;
      const curY = m.lastClientY - rect.top + container.scrollTop;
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

    const onMouseMove = (e: MouseEvent) => {
      const m = marqueeRef.current;
      if (!m) return;
      m.lastClientX = e.clientX;
      m.lastClientY = e.clientY;
      if (m.rafId === null) {
        m.rafId = window.requestAnimationFrame(updateMarquee);
      }
    };

    const onMouseUp = () => {
      const m = marqueeRef.current;
      if (m) {
        if (m.rafId !== null) window.cancelAnimationFrame(m.rafId);
        marqueeRef.current = null;
        setMarquee(null);
      }
    };

    const onCloseMenu = () => setContextMenu(null);

    const onF2Key = (e: KeyboardEvent) => {
      if (e.key !== "F2") return;
      const st = useFileStore.getState();
      if (st.activePane !== pane) return;
      const selected = st[pane].entries.filter((i) =>
        st[pane].selectedPaths.has(i.path)
      );
      if (selected.length === 1) {
        e.preventDefault();
        setRenamingPath(selected[0].path);
        setRenameValue(selected[0].name);
      }
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("click", onCloseMenu);
    window.addEventListener("keydown", onF2Key);
    return () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("click", onCloseMenu);
      window.removeEventListener("keydown", onF2Key);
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
    overscan: 8,
  });

  const commitRename = useCallback(
    async (entry: FileEntry) => {
      const trimmed = renameValue.trim();
      setRenamingPath(null);
      if (!trimmed || trimmed === entry.name) return;
      const cmd = pane === "android" ? "android_file_ops" : "mac_file_ops";
      try {
        await invoke(cmd, {
          action: "RENAME",
          sources: [entry.path],
          dest: null,
          newName: trimmed,
        });
        await refreshActivePane();
        useFileStore.getState().setLastError(null);
      } catch (err) {
        useFileStore.getState().setLastError(String(err));
      }
    },
    [pane, renameValue, refreshActivePane]
  );

  const handleCancelRename = useCallback(() => setRenamingPath(null), []);

  const handleSelect = useCallback(
    (path: string, multi: boolean, range: boolean) => {
      selectEntry(pane, path, multi, range);
    },
    [pane, selectEntry]
  );

  const handleDoubleClick = useCallback(
    (entry: FileEntry) => {
      if (entry.isDir) {
        onOpenDir(entry.path);
      } else if (pane === "android") {
        setQuickLookEntry(entry);
      }
    },
    [onOpenDir, pane, setQuickLookEntry]
  );

  const startDrag = useCallback(
    (e: React.DragEvent, entry: FileEntry) => {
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
    },
    [pane, filtered, selectedPaths]
  );

  const handleTileContextMenu = useCallback(
    (e: React.MouseEvent, entry: FileEntry) => {
      e.preventDefault();
      e.stopPropagation();
      if (!selectedPaths.has(entry.path)) {
        selectEntry(pane, entry.path, false);
      }
      setContextMenu({ x: e.clientX, y: e.clientY, entry });
    },
    [pane, selectedPaths, selectEntry]
  );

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
      try {
        await clipboard.setClipboard("copy", pane, targets);
        store.setLastError(null);
      } catch (err) {
        store.setLastError(String(err));
      }
    } else if (action === "cut" && targets.length > 0) {
      try {
        await clipboard.setClipboard("cut", pane, targets);
        store.setLastError(null);
      } catch (err) {
        store.setLastError(String(err));
      }
    } else if (action === "paste") {
      let destDir = store[pane].path;
      if (pane === "android" && store.virtualCategory) {
        const mapped = smartRootTargetPath(
          store.virtualCategory,
          store.deviceInfo?.rootPath || "/storage/emulated/0"
        );
        if (!mapped) {
          store.setLastError(
            "Open a folder (like Internal Storage or Downloads) to paste files."
          );
          return;
        }
        destDir = mapped;
      }
      if (!destDir) return;
      try {
        await invoke("clipboard_paste", {
          destOrigin: pane,
          destDir,
          conflictPolicy: store.conflictPolicy,
        });
        await clipboard.syncFromBackend();
        await store.refreshActivePane();
        store.setLastError(null);
      } catch (err) {
        const conflictFile = extractConflictFileName(err);
        if (conflictFile) {
          store.setPendingConflict({
            destOrigin: pane,
            destDir,
            fileName: conflictFile,
          });
        } else {
          store.setLastError(String(err));
        }
      }
    } else if (action === "rename" && entry) {
      setRenamingPath(entry.path);
      setRenameValue(entry.name);
    } else if (action === "delete" && targets.length > 0) {
      if (pane === "android") {
        const label =
          targets.length === 1
            ? `"${targets[0].name}"`
            : `${targets.length} items`;
        store.setPendingDelete({
          pane,
          paths: targets.map((t) => t.path),
          label,
        });
        return;
      }
      try {
        await invoke("mac_file_ops", {
          action: "DELETE",
          sources: targets.map((t) => t.path),
          dest: null,
          newName: null,
        });
        await store.refreshActivePane();
        store.setLastError(null);
      } catch (err) {
        store.setLastError(String(err));
      }
    }
  };

  return (
    <div
      ref={parentRef}
      className="relative flex-1 cb-scroll px-3 py-2 focus:outline-none select-none"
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
          rafId: null,
          lastClientX: e.clientX,
          lastClientY: e.clientY,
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
                transform: `translate3d(0, ${virtualRow.start}px, 0)`,
              }}
              className={`cb-grid-row ${
                viewMode === "list"
                  ? "flex items-center"
                  : "grid grid-cols-5 gap-2.5 py-1"
              }`}
            >
              {rowItems.map((entry) => (
                <GridTile
                  key={entry.path}
                  pane={pane}
                  entry={entry}
                  isSelected={selectedPaths.has(entry.path)}
                  isCut={cutPaths.has(entry.path)}
                  isRenaming={renamingPath === entry.path}
                  renameValue={renamingPath === entry.path ? renameValue : ""}
                  viewMode={viewMode}
                  onSelect={handleSelect}
                  onDoubleClick={handleDoubleClick}
                  onContextMenu={handleTileContextMenu}
                  onDragStart={startDrag}
                  onRenameChange={setRenameValue}
                  onRenameCommit={commitRename}
                  onRenameCancel={handleCancelRename}
                />
              ))}
            </div>
          );
        })}
      </div>

      {contextMenu && (
        <div
          style={{ left: contextMenu.x, top: contextMenu.y }}
          className="fixed z-50 w-44 py-1 bg-zinc-900 border border-zinc-700 rounded-lg shadow-2xl text-xs text-zinc-200 cb-pop-in"
          onClick={(e) => e.stopPropagation()}
        >
          {contextMenu.entry && (
            <>
              <button
                onClick={() => handleContextAction("open")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30 transition-colors"
              >
                {contextMenu.entry.isDir ? "Open Folder" : "QuickLook Preview"}
              </button>
              <button
                onClick={() => handleContextAction("copy")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30 transition-colors"
              >
                Copy (Cmd+C)
              </button>
              <button
                onClick={() => handleContextAction("cut")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30 transition-colors"
              >
                Cut (Cmd+X)
              </button>
              <button
                onClick={() => handleContextAction("rename")}
                className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30 transition-colors"
              >
                Rename (F2)
              </button>
              <div className="my-1 border-t border-zinc-800" />
              <button
                onClick={() => handleContextAction("delete")}
                className="w-full text-left px-3 py-1.5 text-rose-400 hover:bg-rose-500/20 transition-colors"
              >
                Delete
              </button>
            </>
          )}
          {!contextMenu.entry && (
            <button
              onClick={() => handleContextAction("paste")}
              className="w-full text-left px-3 py-1.5 hover:bg-sky-600/30 transition-colors"
            >
              Paste Here (Cmd+V)
            </button>
          )}
        </div>
      )}
    </div>
  );
};
