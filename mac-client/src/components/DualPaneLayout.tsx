import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowDownUp,
  ArrowLeft,
  Camera,
  ChevronRight,
  Columns2,
  Download,
  Eye,
  EyeOff,
  FileText,
  FolderPlus,
  HardDrive,
  Image,
  Laptop,
  LayoutGrid,
  List,
  RefreshCw,
  Search,
  Smartphone,
  Sparkles,
  Usb,
  Zap,
} from "lucide-react";
import React, { useEffect, useRef } from "react";
import { useClipboardStore } from "../stores/clipboardStore";
import { useFileStore, smartRootTargetPath } from "../stores/fileStore";
import { PaneOrigin, SortBy, VirtualCategory } from "../types";
import { clampAndroidPath, extractConflictFileName } from "../utils/format";
import { ConfirmDeleteModal } from "./ConfirmDeleteModal";
import { ConflictModal } from "./ConflictModal";
import { QuickLookModal } from "./QuickLookModal";
import { TransferDrawer } from "./TransferDrawer";
import { VirtualGrid } from "./VirtualGrid";

const SMART_ROOTS: { id: VirtualCategory; label: string; icon: React.ReactNode }[] = [
  { id: "camera", label: "Camera", icon: <Camera className="w-4 h-4 text-sky-400" /> },
  { id: "raw", label: "RAW Photos", icon: <Sparkles className="w-4 h-4 text-amber-400" /> },
  { id: "screenshots", label: "Screenshots", icon: <Image className="w-4 h-4 text-purple-400" /> },
  { id: "downloads", label: "Downloads", icon: <Download className="w-4 h-4 text-emerald-400" /> },
  { id: "docs", label: "Documents", icon: <FileText className="w-4 h-4 text-rose-400" /> },
  { id: "large", label: "Large (>100 MB)", icon: <HardDrive className="w-4 h-4 text-orange-400" /> },
];

export const DualPaneLayout: React.FC = () => {
  const store = useFileStore();
  const searchInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKeyDown = async (e: KeyboardEvent) => {
      const store = useFileStore.getState();
      const clipboard = useClipboardStore.getState();
      if (store.pendingDelete || store.pendingConflict) return;

      const target = e.target as HTMLElement | null;
      const isEditingText =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable);

      const mod = e.ctrlKey || e.metaKey;

      // Esc clears Cut ghosting or selection
      if (e.key === "Escape") {
        if (clipboard.mode === "cut") {
          await clipboard.clearClipboard();
        }
        return;
      }

      // Toggle Dual-Pane (Cmd+\ or Ctrl+\)
      if (mod && e.key === "\\") {
        e.preventDefault();
        store.toggleDualPane();
        return;
      }

      // Toggle hidden files (Cmd+Shift+. or Ctrl+Shift+.)
      if (mod && e.shiftKey && (e.key === "." || e.key === ">")) {
        e.preventDefault();
        await store.toggleShowHidden();
        return;
      }

      // Focus search (Ctrl/Cmd+F)
      if (mod && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchInputRef.current?.focus();
        return;
      }

      // Bypass file clipboard/grid shortcuts while typing in inputs
      if (isEditingText) return;

      const pane: PaneOrigin = store.activePane;
      const paneState = store[pane];
      const selectedEntries = paneState.entries.filter((item) =>
        paneState.selectedPaths.has(item.path)
      );

      if (mod && e.key.toLowerCase() === "a") {
        e.preventDefault();
        store.selectAll(pane);
        return;
      }

      if (mod && e.key.toLowerCase() === "c") {
        if (selectedEntries.length > 0) {
          e.preventDefault();
          try {
            await clipboard.setClipboard("copy", pane, selectedEntries);
            store.setLastError(null);
          } catch (err) {
            store.setLastError(String(err));
          }
        }
        return;
      }

      if (mod && e.key.toLowerCase() === "x") {
        if (selectedEntries.length > 0) {
          e.preventDefault();
          try {
            await clipboard.setClipboard("cut", pane, selectedEntries);
            store.setLastError(null);
          } catch (err) {
            store.setLastError(String(err));
          }
        }
        return;
      }

      if (mod && e.key.toLowerCase() === "v") {
        e.preventDefault();
        let destDir = paneState.path;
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
          if (store.dualPane) {
            if (store.virtualCategory) {
              await store.loadAndroidVirtual(store.virtualCategory);
            } else {
              await store.loadAndroidDir();
            }
            await store.loadMacDir();
          } else {
            await store.refreshActivePane();
          }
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
        return;
      }

      if (mod && e.key.toLowerCase() === "z") {
        e.preventDefault();
        try {
          const undone = await invoke<boolean>("clipboard_undo");
          if (undone) await store.refreshActivePane();
        } catch (err) {
          store.setLastError(String(err));
        }
        return;
      }

      if (e.key === " " && selectedEntries.length === 1 && !selectedEntries[0].isDir) {
        if (pane === "android") {
          e.preventDefault();
          store.setQuickLookEntry(selectedEntries[0]);
        }
        return;
      }

      if (e.key === "Delete" || e.key === "Backspace") {
        if (selectedEntries.length > 0) {
          e.preventDefault();
          if (pane === "android") {
            const label =
              selectedEntries.length === 1
                ? `"${selectedEntries[0].name}"`
                : `${selectedEntries.length} items`;
            store.setPendingDelete({
              pane,
              paths: selectedEntries.map((s) => s.path),
              label,
            });
            return;
          }
          try {
            await invoke("mac_file_ops", {
              action: "DELETE",
              sources: selectedEntries.map((s) => s.path),
              dest: null,
              newName: null,
            });
            await store.refreshActivePane();
            store.setLastError(null);
          } catch (err) {
            store.setLastError(String(err));
          }
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // Accept drag-and-drop of files/folders from Finder/Desktop into FastFiles
  useEffect(() => {
    const unlisten = getCurrentWindow().onDragDropEvent(async (event) => {
      if (event.payload.type === "drop") {
        const paths = event.payload.paths;
        if (!paths || paths.length === 0) return;
        const st = useFileStore.getState();
        const destOrigin: PaneOrigin = st.dualPane ? st.activePane : "android";
        const destDir =
          destOrigin === "mac"
            ? st.mac.path
            : st.android.path || "/storage/emulated/0/Download";
        if (!destDir) return;
        const items = paths.map((p) => ({
          path: p,
          name: p.split("/").pop() || "file",
          isDir: false,
          size: 0,
        }));
        try {
          await invoke("transfer_drop_paths", {
            srcOrigin: "mac",
            destOrigin,
            sources: items,
            destDir,
          });
          if (destOrigin === "mac") await st.loadMacDir();
          else {
            st.invalidateAndroidCache();
            await st.loadAndroidDir(undefined, { force: true });
          }
          st.setLastError(null);
        } catch (err) {
          st.setLastError(String(err));
        }
      }
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const handlePaneDrop = async (e: React.DragEvent, destOrigin: PaneOrigin) => {
    const raw = e.dataTransfer.getData("application/x-fastfiles-drag");
    if (!raw) return;
    e.preventDefault();
    try {
      const parsed = JSON.parse(raw) as {
        origin: PaneOrigin;
        items: { path: string; name: string; isDir: boolean; size: number }[];
      };
      if (parsed.origin === destOrigin) return;
      const destDir =
        destOrigin === "android"
          ? store.android.path || "/storage/emulated/0"
          : store.mac.path;
      if (!destDir) return;
      await invoke("transfer_drop_paths", {
        srcOrigin: parsed.origin,
        destOrigin,
        sources: parsed.items,
        destDir,
      });
      if (destOrigin === "android") {
        store.invalidateAndroidCache();
        await store.loadAndroidDir(undefined, { force: true });
      } else await store.loadMacDir();
      store.setLastError(null);
    } catch (err) {
      store.setLastError(String(err));
    }
  };

  const androidRoot = store.deviceInfo?.rootPath || "/storage/emulated/0";

  const renderBreadcrumbs = (pane: PaneOrigin, fullPath: string) => {
    if (pane === "android") {
      const safePath = clampAndroidPath(fullPath, androidRoot);
      const normRoot = androidRoot.replace(/\/+$/, "");
      const rel = safePath.slice(normRoot.length).replace(/^\/+/, "");
      const relParts = rel ? rel.split("/").filter(Boolean) : [];
      return (
        <div className="flex items-center gap-0.5 overflow-x-auto text-xs font-mono text-zinc-300">
          <button
            onClick={() => store.loadAndroidDir(normRoot)}
            className={`px-1 py-0.5 rounded hover:bg-zinc-800 shrink-0 ${
              relParts.length === 0 ? "text-zinc-100 font-medium" : "text-zinc-400"
            }`}
          >
            Internal Storage
          </button>
          {relParts.map((part, idx) => {
            const target = `${normRoot}/${relParts.slice(0, idx + 1).join("/")}`;
            const isLast = idx === relParts.length - 1;
            return (
              <React.Fragment key={target}>
                <ChevronRight className="w-3 h-3 text-zinc-600 shrink-0" />
                <button
                  onClick={() => store.loadAndroidDir(target)}
                  className={`px-1 py-0.5 rounded hover:bg-zinc-800 truncate max-w-[140px] ${
                    isLast ? "text-zinc-100 font-medium" : "text-zinc-400"
                  }`}
                >
                  {part}
                </button>
              </React.Fragment>
            );
          })}
        </div>
      );
    }

    const parts = fullPath.split("/").filter(Boolean);
    return (
      <div className="flex items-center gap-0.5 overflow-x-auto text-xs font-mono text-zinc-300">
        {parts.map((part, idx) => {
          const target = "/" + parts.slice(0, idx + 1).join("/");
          const isLast = idx === parts.length - 1;
          return (
            <React.Fragment key={target}>
              <ChevronRight className="w-3 h-3 text-zinc-600 shrink-0" />
              <button
                onClick={() => store.loadMacDir(target)}
                className={`px-1 py-0.5 rounded hover:bg-zinc-800 truncate max-w-[140px] ${
                  isLast ? "text-zinc-100 font-medium" : "text-zinc-400"
                }`}
              >
                {part}
              </button>
            </React.Fragment>
          );
        })}
      </div>
    );
  };

  const renderStatusBar = (pane: PaneOrigin) => {
    const st = store[pane];
    const total = st.entries.length;
    const selEntries = st.entries.filter((e) => st.selectedPaths.has(e.path));
    const selBytes = selEntries.reduce((acc, e) => acc + (e.isDir ? 0 : e.size), 0);
    const selMb = (selBytes / (1024 * 1024)).toFixed(1);
    return (
      <div className="h-6 px-3 border-t border-zinc-800/80 bg-zinc-900/40 flex items-center justify-between text-[11px] text-zinc-500 shrink-0">
        <span>{total} items</span>
        {selEntries.length > 0 && (
          <span className="text-sky-400">
            {selEntries.length} selected ({selMb} MB)
          </span>
        )}
      </div>
    );
  };

  const navigateUp = (pane: PaneOrigin) => {
    if (pane === "android") {
      if (store.virtualCategory) {
        store.loadAndroidDir(androidRoot);
        return;
      }
      const cur = clampAndroidPath(store.android.path, androidRoot);
      const normRoot = androidRoot.replace(/\/+$/, "");
      if (cur === normRoot) return;
      const parts = cur.split("/").filter(Boolean);
      parts.pop();
      const next = clampAndroidPath("/" + parts.join("/"), normRoot);
      store.loadAndroidDir(next);
      return;
    }

    const cur = store.mac.path;
    if (!cur || cur === "/") return;
    const parts = cur.split("/").filter(Boolean);
    parts.pop();
    store.loadMacDir("/" + parts.join("/") || "/");
  };

  const createNewFolder = async (pane: PaneOrigin) => {
    const name = window.prompt("New folder name:");
    if (!name?.trim()) return;
    const base = store[pane].path;
    const full = `${base.replace(/\/$/, "")}/${name.trim()}`;
    const cmd = pane === "android" ? "android_file_ops" : "mac_file_ops";
    try {
      await invoke(cmd, {
        action: "MKDIR",
        sources: [],
        dest: full,
        newName: null,
      });
      await store.refreshActivePane();
      store.setLastError(null);
    } catch (err) {
      store.setLastError(String(err));
    }
  };

  const renderSpeedBadge = () => {
    const dev = store.activeDevice;
    if (!dev) {
      return (
        <div className="flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-zinc-800/80 border border-zinc-700 text-xs text-zinc-400">
          <Usb className="w-3.5 h-3.5" />
          <span>No Android USB Device</span>
        </div>
      );
    }

    const isUsb2 = dev.speed === "Usb2";
    const isSuper = dev.speed === "Usb3Gen1" || dev.speed === "Usb3Gen2";
    return (
      <div
        className={`flex items-center gap-1.5 px-2.5 py-1 rounded-full border text-xs font-medium ${
          isUsb2
            ? "bg-amber-500/15 border-amber-500/40 text-amber-300"
            : isSuper
            ? "bg-emerald-500/15 border-emerald-500/40 text-emerald-300"
            : "bg-sky-500/15 border-sky-500/40 text-sky-300"
        }`}
      >
        <Zap className="w-3.5 h-3.5" />
        <span>{dev.model} · {dev.linkLabel}</span>
      </div>
    );
  };

  return (
    <div className="h-screen w-screen flex flex-col bg-zinc-950 text-zinc-100">
      {/* Top Toolbar */}
      <header className="h-12 px-4 border-b border-zinc-800/90 bg-zinc-900/70 flex items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-2 font-semibold text-sm tracking-tight text-zinc-100">
            <Smartphone className="w-4 h-4 text-sky-400" />
            <span>CableBridge</span>
          </div>
          {renderSpeedBadge()}
        </div>

        <div className="flex items-center gap-2">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              ref={searchInputRef}
              value={store.searchQuery}
              onChange={(e) => store.setSearchQuery(e.target.value)}
              placeholder="Filter files (Cmd+F)"
              className="w-48 pl-8 pr-3 py-1 text-xs bg-zinc-950 border border-zinc-800 rounded-md text-zinc-200 placeholder:text-zinc-500 focus:border-sky-500 outline-none"
            />
          </div>

          <div className="flex items-center gap-1 bg-zinc-950 border border-zinc-800 rounded-md px-2 py-1 text-xs text-zinc-300">
            <ArrowDownUp className="w-3.5 h-3.5 text-zinc-400" />
            <select
              value={store.sortBy}
              onChange={(e) => store.setSort(e.target.value as SortBy)}
              className="bg-transparent outline-none cursor-pointer"
            >
              <option value="name" className="bg-zinc-900">Name</option>
              <option value="mtime" className="bg-zinc-900">Date</option>
              <option value="size" className="bg-zinc-900">Size</option>
              <option value="type" className="bg-zinc-900">Type</option>
            </select>
          </div>

          <button
            onClick={() => store.refreshActivePane()}
            title="Refresh"
            className="p-1.5 rounded-md bg-zinc-800/80 hover:bg-zinc-700 text-zinc-300"
          >
            <RefreshCw className="w-4 h-4" />
          </button>

          <button
            onClick={() => store.setViewMode(store.viewMode === "grid" ? "list" : "grid")}
            title="Toggle Grid / List"
            className="p-1.5 rounded-md bg-zinc-800/80 hover:bg-zinc-700 text-zinc-300"
          >
            {store.viewMode === "grid" ? (
              <List className="w-4 h-4" />
            ) : (
              <LayoutGrid className="w-4 h-4" />
            )}
          </button>

          <button
            onClick={() => store.toggleShowHidden()}
            title="Toggle Hidden Files (Cmd+Shift+.)"
            className={`p-1.5 rounded-md border text-xs ${
              store.showHidden
                ? "bg-sky-500/20 border-sky-500/40 text-sky-300"
                : "bg-zinc-800/80 border-transparent text-zinc-300 hover:bg-zinc-700"
            }`}
          >
            {store.showHidden ? <Eye className="w-4 h-4" /> : <EyeOff className="w-4 h-4" />}
          </button>

          <button
            onClick={() => store.toggleDualPane()}
            title="Toggle Dual-Pane Mac + Android (Cmd+\)"
            className={`flex items-center gap-1.5 px-2.5 py-1.5 rounded-md border text-xs font-medium transition-colors ${
              store.dualPane
                ? "bg-sky-600 border-sky-500 text-white"
                : "bg-zinc-800/80 border-zinc-700 text-zinc-200 hover:bg-zinc-700"
            }`}
          >
            <Columns2 className="w-3.5 h-3.5" />
            <span>Dual Pane</span>
          </button>
        </div>
      </header>

      {/* Main Workspace */}
      <div className="flex-1 flex overflow-hidden">
        {/* Sidebar */}
        <aside className="w-52 border-r border-zinc-800/90 bg-zinc-900/40 p-3 flex flex-col gap-4 shrink-0">
          <div>
            <div className="px-2 mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
              Smart Roots
            </div>
            <div className="space-y-0.5">
              {SMART_ROOTS.map((root) => {
                const active = store.virtualCategory === root.id;
                return (
                  <button
                    key={root.id}
                    onClick={() => store.loadAndroidVirtual(root.id)}
                    className={`w-full flex items-center gap-2.5 px-2.5 py-1.5 rounded-md text-xs transition-colors ${
                      active
                        ? "bg-sky-500/20 text-sky-200 font-medium"
                        : "text-zinc-300 hover:bg-zinc-800/70"
                    }`}
                  >
                    {root.icon}
                    <span>{root.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <div className="px-2 mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-zinc-500">
              Device Storage
            </div>
            <button
              onClick={() =>
                store.loadAndroidDir(
                  store.deviceInfo?.rootPath || "/storage/emulated/0"
                )
              }
              className={`w-full flex items-center gap-2.5 px-2.5 py-1.5 rounded-md text-xs ${
                store.virtualCategory === null
                  ? "bg-zinc-800 text-zinc-100 font-medium"
                  : "text-zinc-300 hover:bg-zinc-800/70"
              }`}
            >
              <Smartphone className="w-4 h-4 text-sky-400" />
              <span>Internal Storage</span>
            </button>
          </div>

          {store.deviceInfo && (
            <div className="mt-auto p-2.5 rounded-lg bg-zinc-900 border border-zinc-800 text-[11px] text-zinc-400 space-y-1">
              <div className="font-medium text-zinc-200 truncate">
                {store.deviceInfo.model}
              </div>
              <div>
                Android {store.deviceInfo.androidVersion} · {store.deviceInfo.batteryLevel}%
              </div>
              <div>
                {Math.round(store.deviceInfo.freeBytes / 1e9)} GB free of{" "}
                {Math.round(store.deviceInfo.totalBytes / 1e9)} GB
              </div>
            </div>
          )}
        </aside>

        {/* Optional Left Mac Pane (Dual-Pane Mode) */}
        {store.dualPane && (
          <section
            onClick={() => store.setActivePane("mac")}
            onDragOver={(e) => {
              if (e.dataTransfer.types.includes("application/x-fastfiles-drag")) {
                e.preventDefault();
              }
            }}
            onDrop={(e) => handlePaneDrop(e, "mac")}
            className={`flex-1 flex flex-col border-r border-zinc-800 overflow-hidden ${
              store.activePane === "mac" ? "bg-zinc-950" : "bg-zinc-950/70"
            }`}
          >
            <div className="h-9 px-3 border-b border-zinc-800/80 flex items-center justify-between bg-zinc-900/50 text-xs">
              <div className="flex items-center gap-1.5 truncate">
                <Laptop className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                <button
                  onClick={() => navigateUp("mac")}
                  className="p-1 rounded hover:bg-zinc-800 text-zinc-400"
                >
                  <ArrowLeft className="w-3.5 h-3.5" />
                </button>
                {renderBreadcrumbs("mac", store.mac.path)}
              </div>
              <button
                onClick={() => createNewFolder("mac")}
                title="New Folder"
                className="p-1 rounded hover:bg-zinc-800 text-zinc-400"
              >
                <FolderPlus className="w-3.5 h-3.5" />
              </button>
            </div>
            <VirtualGrid
              pane="mac"
              entries={store.mac.entries}
              selectedPaths={store.mac.selectedPaths}
              viewMode={store.viewMode}
              onOpenDir={(p) => store.loadMacDir(p)}
            />
            {renderStatusBar("mac")}
          </section>
        )}

        {/* Primary Android Pane */}
        <section
          onClick={() => store.setActivePane("android")}
          onDragOver={(e) => {
            if (e.dataTransfer.types.includes("application/x-fastfiles-drag")) {
              e.preventDefault();
            }
          }}
          onDrop={(e) => handlePaneDrop(e, "android")}
          className={`flex-1 flex flex-col overflow-hidden ${
            store.activePane === "android" ? "bg-zinc-950" : "bg-zinc-950/70"
          }`}
        >
          <div className="h-9 px-3 border-b border-zinc-800/80 flex items-center justify-between bg-zinc-900/50 text-xs">
            <div className="flex items-center gap-1.5 truncate">
              <Smartphone className="w-3.5 h-3.5 text-sky-400 shrink-0" />
              <button
                onClick={() => navigateUp("android")}
                disabled={
                  !store.virtualCategory &&
                  clampAndroidPath(store.android.path, androidRoot) ===
                    androidRoot.replace(/\/+$/, "")
                }
                className="p-1 rounded hover:bg-zinc-800 text-zinc-400 disabled:opacity-30 disabled:hover:bg-transparent"
              >
                <ArrowLeft className="w-3.5 h-3.5" />
              </button>
              {store.virtualCategory ? (
                <span className="font-mono text-zinc-200 truncate">
                  Smart Root: {store.virtualCategory}
                </span>
              ) : (
                renderBreadcrumbs("android", store.android.path)
              )}
            </div>
            <button
              onClick={() => createNewFolder("android")}
              title="New Folder"
              className="p-1 rounded hover:bg-zinc-800 text-zinc-400"
            >
              <FolderPlus className="w-3.5 h-3.5" />
            </button>
          </div>

          {store.android.error ? (
            <div className="flex-1 flex flex-col items-center justify-center gap-3 px-6 text-center cb-fade-in">
              <div className="text-sm font-medium text-rose-400">
                {store.android.error.includes("early eof") ||
                store.android.error.includes("Connection refused")
                  ? "CableBridge is not running on your phone yet."
                  : store.activeDevice?.state === "unauthorized"
                  ? "Allow USB debugging on your phone"
                  : store.android.error}
              </div>
              {(store.android.error.includes("early eof") ||
                store.android.error.includes("Connection refused")) && (
                <p className="text-xs text-zinc-400 max-w-md">
                  Install or open <span className="text-zinc-200 font-medium">CableBridge</span> on your phone, grant <span className="text-zinc-200 font-medium">All Files Access</span>, then click Retry.
                </p>
              )}
              <div className="flex items-center gap-2 flex-wrap justify-center">
                {store.activeDevice?.state === "device" &&
                  (store.android.error.includes("early eof") ||
                    store.android.error.includes("Connection refused")) && (
                    <>
                      <button
                        onClick={async () => {
                          if (!store.activeDevice) return;
                          try {
                            await invoke("install_android_agent", {
                              serial: store.activeDevice.serial,
                            });
                            await invoke("launch_android_agent", {
                              serial: store.activeDevice.serial,
                            });
                            store.setLastError(null);
                            setTimeout(() => store.refreshActivePane(), 1200);
                          } catch (err) {
                            store.setLastError(String(err));
                          }
                        }}
                        className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 text-zinc-100 font-medium transition-colors"
                      >
                        Install &amp; Open on Phone
                      </button>
                      <button
                        onClick={async () => {
                          if (!store.activeDevice) return;
                          try {
                            await invoke("launch_android_agent", {
                              serial: store.activeDevice.serial,
                            });
                            store.setLastError(null);
                            setTimeout(() => store.refreshActivePane(), 1000);
                          } catch (err) {
                            store.setLastError(String(err));
                          }
                        }}
                        className="px-3 py-1.5 text-xs rounded-md bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 text-zinc-100 font-medium transition-colors"
                      >
                        Open on Phone
                      </button>
                    </>
                  )}
                <button
                  onClick={() => {
                    const err = store.android.error ?? "";
                    if (err.includes("Path outside storage root")) {
                      store.loadAndroidDir(androidRoot);
                    } else {
                      store.refreshActivePane();
                    }
                  }}
                  className="px-3 py-1.5 text-xs rounded-md bg-sky-600 hover:bg-sky-500 text-white font-medium transition-colors"
                >
                  Retry Connection
                </button>
              </div>
            </div>
          ) : !store.activeDevice ? (
            <div className="flex-1 flex flex-col items-center justify-center gap-2.5 px-6 text-center cb-fade-in">
              <Usb className="w-8 h-8 text-zinc-600 mb-1" />
              <div className="text-sm font-medium text-zinc-200">
                {store.adbStatus && !store.adbStatus.available
                  ? "USB helper (adb) is missing"
                  : "Connect your Android phone"}
              </div>
              <p className="text-xs text-zinc-500 max-w-sm">
                {store.adbStatus && !store.adbStatus.available
                  ? store.adbStatus.error ||
                    "Install android-platform-tools or run the bundled CableBridge app."
                  : "Plug in with a USB data cable and enable USB debugging in Developer Options."}
              </p>
            </div>
          ) : (
            <div
              className={`flex-1 flex flex-col overflow-hidden transition-opacity duration-150 ease-out ${
                store.android.loading && store.android.entries.length > 0
                  ? "opacity-75"
                  : "opacity-100"
              }`}
            >
              <VirtualGrid
                pane="android"
                entries={store.android.entries}
                selectedPaths={store.android.selectedPaths}
                viewMode={store.viewMode}
                onOpenDir={(p) => store.loadAndroidDir(p)}
              />
              {renderStatusBar("android")}
            </div>
          )}
        </section>
      </div>

      <QuickLookModal />
      <TransferDrawer />
      <ConflictModal />
      <ConfirmDeleteModal />
      {store.lastError && (
        <div className="fixed bottom-4 left-4 z-50 max-w-md px-3 py-2 rounded-md bg-rose-950/95 border border-rose-700 text-xs text-rose-200 flex items-center gap-3">
          <span className="truncate">{store.lastError}</span>
          <button
            onClick={() => store.setLastError(null)}
            className="text-rose-300 hover:text-white shrink-0"
          >
            Dismiss
          </button>
        </div>
      )}
    </div>
  );
};
