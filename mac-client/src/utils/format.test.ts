import assert from "node:assert/strict";
import test from "node:test";
import {
  clampAndroidPath,
  extractConflictFileName,
  formatBytes,
  isPreviewableMedia,
} from "./format.ts";

test("formatBytes formats sizes cleanly", () => {
  assert.equal(formatBytes(0), "—");
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(1024), "1.0 KB");
  assert.equal(formatBytes(5 * 1024 * 1024), "5.0 MB");
  assert.equal(formatBytes(2 * 1024 * 1024 * 1024), "2.0 GB");
});

test("isPreviewableMedia classifies media and directories", () => {
  assert.equal(isPreviewableMedia("DCIM", true), false);
  assert.equal(isPreviewableMedia("IMG_1234.dng", false), true);
  assert.equal(isPreviewableMedia("clip.mkv", false), true);
  assert.equal(isPreviewableMedia("report.pdf", false), true);
  assert.equal(isPreviewableMedia("archive.zip", false), false);
});

test("extractConflictFileName parses CONFLICT marker errors", () => {
  assert.equal(extractConflictFileName("CONFLICT:photo.jpg"), "photo.jpg");
  assert.equal(
    extractConflictFileName("Error: CONFLICT: holiday.mp4"),
    "holiday.mp4"
  );
  assert.equal(extractConflictFileName("Network timeout"), null);
});

test("clampAndroidPath keeps navigation inside storage root", () => {
  assert.equal(clampAndroidPath("/"), "/storage/emulated/0");
  assert.equal(clampAndroidPath("/storage"), "/storage/emulated/0");
  assert.equal(clampAndroidPath("/storage/emulated"), "/storage/emulated/0");
  assert.equal(clampAndroidPath("/storage/emulated/0/"), "/storage/emulated/0");
  assert.equal(
    clampAndroidPath("/storage/emulated/0/DCIM/Camera"),
    "/storage/emulated/0/DCIM/Camera"
  );
});
