export function formatBytes(bytes: number): string {
  if (bytes <= 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const idx = Math.min(
    units.length - 1,
    Math.floor(Math.log(bytes) / Math.log(1024))
  );
  return `${(bytes / Math.pow(1024, idx)).toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

const PREVIEWABLE_EXTS = new Set([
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
  "m4v",
  "pdf",
  "docx",
  "pptx",
  "xlsx",
  "apk",
]);

export function isPreviewableMedia(name: string, isDir: boolean): boolean {
  if (isDir) return false;
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  return PREVIEWABLE_EXTS.has(ext);
}

export function extractConflictFileName(err: unknown): string | null {
  const msg = String(err ?? "");
  const marker = "CONFLICT:";
  const idx = msg.indexOf(marker);
  if (idx === -1) return null;
  const name = msg.slice(idx + marker.length).trim();
  return name || "file";
}

export function clampAndroidPath(
  path: string | null | undefined,
  rootPath = "/storage/emulated/0"
): string {
  const normRoot = rootPath.replace(/\/+$/, "") || "/storage/emulated/0";
  const candidate = (path ?? "").trim().replace(/\/+$/, "");
  if (!candidate || candidate === normRoot || !candidate.startsWith(`${normRoot}/`)) {
    return normRoot;
  }
  return candidate;
}
