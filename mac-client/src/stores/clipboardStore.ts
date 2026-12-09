import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import { ClipboardMode, FileEntry, PaneOrigin } from "../types";

interface ClipboardStoreState {
  mode: ClipboardMode | null;
  origin: PaneOrigin | null;
  cutPaths: Set<string>;
  itemCount: number;
  setClipboard: (mode: ClipboardMode, origin: PaneOrigin, entries: FileEntry[]) => Promise<void>;
  clearClipboard: () => Promise<void>;
  syncFromBackend: () => Promise<void>;
}

export const useClipboardStore = create<ClipboardStoreState>((set) => ({
  mode: null,
  origin: null,
  cutPaths: new Set<string>(),
  itemCount: 0,

  setClipboard: async (mode, origin, entries) => {
    const items = entries.map((e) => ({
      path: e.path,
      name: e.name,
      isDir: e.isDir,
      size: e.size,
    }));
    await invoke("clipboard_set", { mode, origin, items });
    set({
      mode,
      origin,
      itemCount: entries.length,
      cutPaths: mode === "cut" ? new Set(entries.map((e) => e.path)) : new Set(),
    });
  },

  clearClipboard: async () => {
    await invoke("clipboard_clear");
    set({
      mode: null,
      origin: null,
      itemCount: 0,
      cutPaths: new Set(),
    });
  },

  syncFromBackend: async () => {
    const state = await invoke<{
      mode: ClipboardMode | null;
      origin: PaneOrigin | null;
      items: { path: string }[];
    }>("clipboard_get_state");
    set({
      mode: state.mode,
      origin: state.origin,
      itemCount: state.items.length,
      cutPaths:
        state.mode === "cut"
          ? new Set(state.items.map((i) => i.path))
          : new Set(),
    });
  },
}));
