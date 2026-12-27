import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  AdbStatus,
  AgentStatus,
  ConflictPolicy,
  ConnectedDevice,
  DeviceInfo,
  FileEntry,
  PaneOrigin,
  PendingDeleteState,
  SortBy,
  TransferProgress,
  VirtualCategory,
} from "../types";
import { clampAndroidPath } from "../utils/format";

export function smartRootTargetPath(
  cat: VirtualCategory,
  rootPath = "/storage/emulated/0"
): string | null {
  const root = rootPath.replace(/\/+$/, "") || "/storage/emulated/0";
  switch (cat) {
    case "camera":
      return `${root}/DCIM/Camera`;
    case "downloads":
      return `${root}/Download`;
    case "screenshots":
      return `${root}/Pictures/Screenshots`;
    default:
      return null;
  }
}

interface PaneState {
  path: string;
  entries: FileEntry[];
  selectedPaths: Set<string>;
  lastSelectedPath: string | null;
  loading: boolean;
  error: string | null;
}

interface CacheEntry {
  entries: FileEntry[];
  ts: number;
}

const CACHE_TTL_MS = 30_000;
const androidDirCache = new Map<string, CacheEntry>();
const androidVirtualCache = new Map<string, CacheEntry>();
let androidLoadSeq = 0;
let macLoadSeq = 0;

function dirCacheKey(path: string, sortBy: SortBy, sortDesc: boolean, showHidden: boolean) {
  return `${path}|${sortBy}|${sortDesc}|${showHidden}`;
}

function virtualCacheKey(cat: VirtualCategory, showHidden: boolean) {
  return `${cat}|${showHidden}`;
}

interface FileStoreState {
  devices: ConnectedDevice[];
  activeDevice: ConnectedDevice | null;
  deviceInfo: DeviceInfo | null;
  adbStatus: AdbStatus | null;
  agentStatus: AgentStatus;
  lastError: string | null;
  dualPane: boolean;
  activePane: PaneOrigin;
  viewMode: "grid" | "list";
  sortBy: SortBy;
  sortDesc: boolean;
  showHidden: boolean;
  searchQuery: string;
  virtualCategory: VirtualCategory | null;
  quickLookEntry: FileEntry | null;
  transfers: Record<string, TransferProgress>;
  conflictPolicy: ConflictPolicy;
  pendingConflict: { destOrigin: PaneOrigin; destDir: string; fileName: string } | null;
  pendingDelete: PendingDeleteState | null;

  android: PaneState;
  mac: PaneState;

  setDevices: (devs: ConnectedDevice[]) => void;
  setAdbStatus: (status: AdbStatus) => void;
  setAgentStatus: (status: AgentStatus) => void;
  setLastError: (err: string | null) => void;
  selectDevice: (serial: string) => Promise<void>;
  toggleDualPane: () => void;
  setActivePane: (pane: PaneOrigin) => void;
  setViewMode: (mode: "grid" | "list") => void;
  toggleShowHidden: () => Promise<void>;
  setSearchQuery: (q: string) => void;
  setSort: (by: SortBy) => Promise<void>;
  setQuickLookEntry: (entry: FileEntry | null) => void;
  upsertTransfer: (p: TransferProgress) => void;
  setConflictPolicy: (policy: ConflictPolicy) => void;
  setPendingConflict: (c: { destOrigin: PaneOrigin; destDir: string; fileName: string } | null) => void;
  setPendingDelete: (d: PendingDeleteState | null) => void;

  loadAndroidDir: (path?: string, opts?: { force?: boolean }) => Promise<void>;
  loadAndroidVirtual: (cat: VirtualCategory, opts?: { force?: boolean }) => Promise<void>;
  loadMacDir: (path?: string) => Promise<void>;
  refreshActivePane: () => Promise<void>;
  invalidateAndroidCache: () => void;
  selectEntry: (pane: PaneOrigin, path: string, multi: boolean, range?: boolean) => void;
  setSelectedPaths: (pane: PaneOrigin, paths: Set<string>) => void;
  selectAll: (pane: PaneOrigin) => void;
  clearSelection: (pane: PaneOrigin) => void;
}

const initialPane = (path: string): PaneState => ({
  path,
  entries: [],
  selectedPaths: new Set(),
  lastSelectedPath: null,
  loading: false,
  error: null,
});

export const useFileStore = create<FileStoreState>((set, get) => ({
  devices: [],
  activeDevice: null,
  deviceInfo: null,
  adbStatus: null,
  agentStatus: "disconnected",
  lastError: null,
  dualPane: false,
  activePane: "android",
  viewMode: "grid",
  sortBy: "name",
  sortDesc: false,
  showHidden: false,
  searchQuery: "",
  virtualCategory: null,
  quickLookEntry: null,
  transfers: {},
  conflictPolicy: "ask",
  pendingConflict: null,
  pendingDelete: null,

  android: initialPane("/storage/emulated/0"),
  mac: initialPane(""),

  setDevices: (devs) => {
    const ready = devs.find((d) => d.state === "device") ?? null;
    const active = ready ?? devs[0] ?? null;
    set({ devices: devs, activeDevice: active });
    if (ready) {
      invoke("select_device", { serial: ready.serial }).catch(() => {});
      invoke<DeviceInfo>("get_device_info")
        .then((info) => {
          set({ deviceInfo: info });
          get().loadAndroidDir(info.rootPath || "/storage/emulated/0");
        })
        .catch(() => {
          get().loadAndroidDir("/storage/emulated/0");
        });
    } else if (active && active.hint) {
      set((s) => ({
        deviceInfo: null,
        android: { ...s.android, entries: [], error: active.hint ?? null },
      }));
    } else {
      set((s) => ({
        deviceInfo: null,
        android: { ...s.android, entries: [], error: null },
      }));
    }
  },

  setAdbStatus: (status) => set({ adbStatus: status }),
  setAgentStatus: (status) => set({ agentStatus: status }),
  setLastError: (err) => set({ lastError: err }),

  selectDevice: async (serial) => {
    const target = get().devices.find((d) => d.serial === serial) ?? null;
    if (!target) return;
    set({ activeDevice: target });
    if (target.state === "device") {
      await invoke("select_device", { serial });
      await get().loadAndroidDir("/storage/emulated/0");
    }
  },

  toggleDualPane: () => {
    const next = !get().dualPane;
    set({ dualPane: next });
    if (next && !get().mac.path) {
      invoke<string>("get_mac_home").then((home) => get().loadMacDir(home));
    }
  },

  setActivePane: (pane) => set({ activePane: pane }),
  setViewMode: (mode) => set({ viewMode: mode }),

  toggleShowHidden: async () => {
    set((s) => ({ showHidden: !s.showHidden }));
    await get().refreshActivePane();
  },

  setSearchQuery: (q) => set({ searchQuery: q }),

  setSort: async (by) => {
    const cur = get().sortBy;
    const desc = cur === by ? !get().sortDesc : false;
    set({ sortBy: by, sortDesc: desc });
    await get().refreshActivePane();
  },

  setQuickLookEntry: (entry) => set({ quickLookEntry: entry }),

  upsertTransfer: (p) =>
    set((s) => ({
      transfers: { ...s.transfers, [p.id]: p },
    })),

  setConflictPolicy: (policy) => set({ conflictPolicy: policy }),
  setPendingConflict: (c) => set({ pendingConflict: c }),
  setPendingDelete: (d) => set({ pendingDelete: d }),

  invalidateAndroidCache: () => {
    androidDirCache.clear();
    androidVirtualCache.clear();
  },

  loadAndroidDir: async (path, opts) => {
    const force = opts?.force ?? false;
    const rootPath = get().deviceInfo?.rootPath || "/storage/emulated/0";
    const target = clampAndroidPath(path ?? get().android.path, rootPath);
    const { sortBy, sortDesc, showHidden } = get();
    const key = dirCacheKey(target, sortBy, sortDesc, showHidden);
    const cached = !force ? androidDirCache.get(key) : undefined;
    const isFresh = cached && Date.now() - cached.ts < CACHE_TTL_MS;
    const seq = ++androidLoadSeq;

    if (cached) {
      set((s) => ({
        virtualCategory: null,
        android: {
          ...s.android,
          path: target,
          entries: cached.entries,
          selectedPaths: new Set(),
          loading: !isFresh,
          error: null,
        },
      }));
      if (isFresh) return;
    } else {
      set((s) => ({
        virtualCategory: null,
        android: { ...s.android, path: target, loading: true, error: null },
      }));
    }

    try {
      const entries = await invoke<FileEntry[]>("list_android_dir", {
        path: target,
        sortBy,
        sortDesc,
        showHidden,
      });
      androidDirCache.set(key, { entries, ts: Date.now() });
      if (seq !== androidLoadSeq) return;
      set((s) => ({
        android: {
          ...s.android,
          path: target,
          entries,
          selectedPaths: new Set(),
          loading: false,
          error: null,
        },
      }));
    } catch (e) {
      if (seq !== androidLoadSeq) return;
      set((s) => ({
        android: {
          ...s.android,
          loading: false,
          error: String(e),
        },
      }));
    }
  },

  loadAndroidVirtual: async (cat, opts) => {
    const force = opts?.force ?? false;
    const { showHidden, deviceInfo } = get();
    const mappedPath = smartRootTargetPath(cat, deviceInfo?.rootPath || "/storage/emulated/0");
    const key = virtualCacheKey(cat, showHidden);
    const cached = !force ? androidVirtualCache.get(key) : undefined;
    const isFresh = cached && Date.now() - cached.ts < CACHE_TTL_MS;
    const seq = ++androidLoadSeq;

    if (cached) {
      set((s) => ({
        virtualCategory: cat,
        activePane: "android",
        android: {
          ...s.android,
          path: mappedPath ?? s.android.path,
          entries: cached.entries,
          selectedPaths: new Set(),
          loading: !isFresh,
          error: null,
        },
      }));
      if (isFresh) return;
    } else {
      set((s) => ({
        virtualCategory: cat,
        activePane: "android",
        android: {
          ...s.android,
          path: mappedPath ?? s.android.path,
          loading: true,
          error: null,
        },
      }));
    }

    try {
      const entries = await invoke<FileEntry[]>("list_android_virtual", {
        category: cat,
        showHidden,
      });
      androidVirtualCache.set(key, { entries, ts: Date.now() });
      if (seq !== androidLoadSeq) return;
      set((s) => ({
        android: {
          ...s.android,
          entries,
          selectedPaths: new Set(),
          loading: false,
          error: null,
        },
      }));
    } catch (e) {
      if (seq !== androidLoadSeq) return;
      set((s) => ({
        android: { ...s.android, loading: false, error: String(e) },
      }));
    }
  },

  loadMacDir: async (path) => {
    const target = path ?? get().mac.path;
    const { sortBy, sortDesc, showHidden } = get();
    const seq = ++macLoadSeq;
    set((s) => ({
      mac: { ...s.mac, path: target, loading: true, error: null },
    }));
    try {
      const raw = await invoke<
        { name: string; path: string; isDir: boolean; size: number; mtimeMs: number }[]
      >("list_mac_dir", {
        path: target,
        sortBy,
        sortDesc,
        showHidden,
      });
      if (seq !== macLoadSeq) return;
      const entries: FileEntry[] = raw.map((r) => ({
        ...r,
        mime: r.isDir ? "inode/directory" : "application/octet-stream",
        thumbKey: "",
      }));
      set((s) => ({
        mac: {
          ...s.mac,
          path: target,
          entries,
          selectedPaths: new Set(),
          loading: false,
        },
      }));
    } catch (e) {
      if (seq !== macLoadSeq) return;
      set((s) => ({
        mac: { ...s.mac, loading: false, error: String(e) },
      }));
    }
  },

  refreshActivePane: async () => {
    const { activePane, virtualCategory, loadAndroidDir, loadAndroidVirtual, loadMacDir, dualPane } = get();
    if (activePane === "android") {
      androidDirCache.clear();
      androidVirtualCache.clear();
      if (virtualCategory) await loadAndroidVirtual(virtualCategory, { force: true });
      else await loadAndroidDir(undefined, { force: true });
    } else if (dualPane) {
      await loadMacDir();
    }
  },

  selectEntry: (pane, path, multi, range = false) => {
    set((s) => {
      const entries = s[pane].entries;
      const cur = s[pane].selectedPaths;
      if (range && s[pane].lastSelectedPath) {
        const a = entries.findIndex((e) => e.path === s[pane].lastSelectedPath);
        const b = entries.findIndex((e) => e.path === path);
        if (a !== -1 && b !== -1) {
          const [start, end] = a < b ? [a, b] : [b, a];
          const next = multi ? new Set(cur) : new Set<string>();
          for (let i = start; i <= end; i++) next.add(entries[i].path);
          return {
            activePane: pane,
            [pane]: { ...s[pane], selectedPaths: next },
          };
        }
      }
      const next = multi ? new Set(cur) : new Set<string>();
      if (multi && next.has(path)) next.delete(path);
      else next.add(path);
      return {
        activePane: pane,
        [pane]: { ...s[pane], selectedPaths: next, lastSelectedPath: path },
      };
    });
  },

  setSelectedPaths: (pane, paths) => {
    set((s) => ({
      activePane: pane,
      [pane]: { ...s[pane], selectedPaths: paths },
    }));
  },

  selectAll: (pane) => {
    set((s) => ({
      [pane]: {
        ...s[pane],
        selectedPaths: new Set(s[pane].entries.map((e) => e.path)),
      },
    }));
  },

  clearSelection: (pane) => {
    set((s) => ({
      [pane]: { ...s[pane], selectedPaths: new Set() },
    }));
  },
}));
