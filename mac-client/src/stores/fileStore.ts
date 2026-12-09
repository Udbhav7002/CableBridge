import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  ConflictPolicy,
  ConnectedDevice,
  DeviceInfo,
  FileEntry,
  PaneOrigin,
  SortBy,
  TransferProgress,
  VirtualCategory,
} from "../types";

interface PaneState {
  path: string;
  entries: FileEntry[];
  selectedPaths: Set<string>;
  lastSelectedPath: string | null;
  loading: boolean;
  error: string | null;
}

interface FileStoreState {
  devices: ConnectedDevice[];
  activeDevice: ConnectedDevice | null;
  deviceInfo: DeviceInfo | null;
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

  android: PaneState;
  mac: PaneState;

  setDevices: (devs: ConnectedDevice[]) => void;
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

  loadAndroidDir: (path?: string) => Promise<void>;
  loadAndroidVirtual: (cat: VirtualCategory) => Promise<void>;
  loadMacDir: (path?: string) => Promise<void>;
  refreshActivePane: () => Promise<void>;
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

  android: initialPane("/storage/emulated/0"),
  mac: initialPane(""),

  setDevices: (devs) => {
    const active = devs[0] ?? null;
    set({ devices: devs, activeDevice: active });
    if (active) {
      invoke<DeviceInfo>("get_device_info")
        .then((info) => {
          set({ deviceInfo: info });
          get().loadAndroidDir(info.rootPath || "/storage/emulated/0");
        })
        .catch(() => {
          get().loadAndroidDir("/storage/emulated/0");
        });
    } else {
      set((s) => ({
        deviceInfo: null,
        android: { ...s.android, entries: [], error: null },
      }));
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

  loadAndroidDir: async (path) => {
    const target = path ?? get().android.path;
    const { sortBy, sortDesc, showHidden } = get();
    set((s) => ({
      virtualCategory: null,
      android: { ...s.android, path: target, loading: true, error: null },
    }));
    try {
      const entries = await invoke<FileEntry[]>("list_android_dir", {
        path: target,
        sortBy,
        sortDesc,
        showHidden,
      });
      set((s) => ({
        android: {
          ...s.android,
          path: target,
          entries,
          selectedPaths: new Set(),
          loading: false,
        },
      }));
    } catch (e) {
      set((s) => ({
        android: {
          ...s.android,
          loading: false,
          error: String(e),
        },
      }));
    }
  },

  loadAndroidVirtual: async (cat) => {
    const { showHidden } = get();
    set((s) => ({
      virtualCategory: cat,
      activePane: "android",
      android: { ...s.android, loading: true, error: null },
    }));
    try {
      const entries = await invoke<FileEntry[]>("list_android_virtual", {
        category: cat,
        showHidden,
      });
      set((s) => ({
        android: {
          ...s.android,
          entries,
          selectedPaths: new Set(),
          loading: false,
        },
      }));
    } catch (e) {
      set((s) => ({
        android: { ...s.android, loading: false, error: String(e) },
      }));
    }
  },

  loadMacDir: async (path) => {
    const target = path ?? get().mac.path;
    const { sortBy, sortDesc, showHidden } = get();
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
      set((s) => ({
        mac: { ...s.mac, loading: false, error: String(e) },
      }));
    }
  },

  refreshActivePane: async () => {
    const { activePane, virtualCategory, loadAndroidDir, loadAndroidVirtual, loadMacDir, dualPane } = get();
    if (activePane === "android") {
      if (virtualCategory) await loadAndroidVirtual(virtualCategory);
      else await loadAndroidDir();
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
