export type UsbSpeedTier = "Usb3Gen2" | "Usb3Gen1" | "Usb2" | "Unknown";

export interface ConnectedDevice {
  serial: string;
  model: string;
  speed: UsbSpeedTier;
  link_label: string;
}

export interface DeviceInfo {
  model: string;
  androidVersion: string;
  sdkInt: number;
  batteryLevel: number;
  totalBytes: number;
  freeBytes: number;
  rootPath: string;
}

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  size: number;
  mtimeMs: number;
  mime: string;
  thumbKey: string;
}

export type PaneOrigin = "android" | "mac";
export type ClipboardMode = "copy" | "cut";
export type ConflictPolicy = "ask" | "replace" | "skip" | "keepBoth";
export type SortBy = "name" | "size" | "mtime" | "type";
export type VirtualCategory =
  | "camera"
  | "raw"
  | "screenshots"
  | "downloads"
  | "docs"
  | "large";

export interface TransferProgress {
  id: string;
  direction: "pull" | "push";
  currentFile: string;
  filesDone: number;
  filesTotal: number;
  bytesDone: number;
  bytesTotal: number;
  mbPerSec: number;
  status: "running" | "completed" | "error";
  error?: string;
}

export interface ConflictPromptState {
  fileName: string;
  destOrigin: PaneOrigin;
  destDir: string;
}
