/**
 * Shared row model for the file table (Files and Recents), plus pure sort/group helpers.
 */
import type { FileKind, FsEntry, RecentItem } from "./ipc";

export interface FileRow {
  key: string;
  name: string;
  path: string;
  isDir: boolean;
  isPackage: boolean;
  /** Folders without a scan have no size. */
  size: number | null;
  lastOpened: number | null;
  modified: number | null;
  created: number | null;
  added: number | null;
  kind: FileKind;
  badges: string[];
}

export type SortKey = "name" | "size" | "lastOpened" | "modified" | "created" | "added" | "kind";

export const KIND_LABELS: Record<FileKind, string> = {
  folder: "Folder",
  application: "App",
  document: "Document",
  image: "Image",
  video: "Video",
  audio: "Audio",
  code: "Code",
  archive: "Archive",
  installer: "Installer",
  other: "Other",
};

/** Folders open in place; packages (apps, libraries) behave like files. */
export function isBrowsable(row: Pick<FileRow, "isDir" | "isPackage">): boolean {
  return row.isDir && !row.isPackage;
}

export function rowFromEntry(e: FsEntry, lastOpened: number | null = null): FileRow {
  const badges: string[] = [];
  if (e.summarized) badges.push("Cache");
  if (e.dataless) badges.push("In cloud");
  if (e.isSymlink) badges.push("Alias");
  return {
    key: e.path,
    name: e.name,
    path: e.path,
    isDir: e.isDir,
    isPackage: e.isPackage,
    size: e.size,
    lastOpened,
    modified: e.modified,
    created: e.created,
    added: null,
    kind: e.kind,
    badges,
  };
}

export function rowFromRecent(r: RecentItem): FileRow {
  return {
    key: r.path,
    name: r.name,
    path: r.path,
    isDir: r.isDir,
    isPackage: r.isPackage,
    size: r.size,
    lastOpened: r.lastOpened,
    modified: r.modified,
    created: r.created,
    added: r.added,
    kind: r.kind,
    badges: [],
  };
}

const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });

function compareValues(a: FileRow, b: FileRow, key: SortKey): number {
  switch (key) {
    case "name":
      return collator.compare(a.name, b.name);
    case "kind":
      return collator.compare(KIND_LABELS[a.kind], KIND_LABELS[b.kind]);
    default: {
      const av = a[key];
      const bv = b[key];
      if (av === bv) return 0;
      // Unknown values always go last, whatever the direction (handled by caller).
      if (av === null) return 1;
      if (bv === null) return -1;
      return av - bv;
    }
  }
}

export interface SortOptions {
  key: SortKey;
  descending: boolean;
  /** Keep folders above files (Files view), like Finder's "Keep folders on top". */
  foldersFirst?: boolean;
}

export function sortRows(
  rows: readonly FileRow[],
  { key, descending, foldersFirst = false }: SortOptions,
): FileRow[] {
  return [...rows].sort((a, b) => {
    if (foldersFirst) {
      const fa = isBrowsable(a) ? 0 : 1;
      const fb = isBrowsable(b) ? 0 : 1;
      if (fa !== fb) return fa - fb;
    }
    const aNull = key !== "name" && key !== "kind" && a[key] === null;
    const bNull = key !== "name" && key !== "kind" && b[key] === null;
    if (aNull !== bNull) return aNull ? 1 : -1;
    const c = compareValues(a, b, key);
    if (c !== 0) return descending ? -c : c;
    return collator.compare(a.name, b.name);
  });
}

export interface RowGroup {
  label: string;
  rows: FileRow[];
}

export type GroupBy = "none" | "day" | "kind" | "folder";

/** Most recent date for a row; used for "day" grouping. */
export function latestDate(row: FileRow): number | null {
  const dates = [row.lastOpened, row.modified, row.created, row.added].filter(
    (d): d is number => d !== null,
  );
  return dates.length === 0 ? null : Math.max(...dates);
}

const dayFormatter = new Intl.DateTimeFormat("en-GB", {
  weekday: "long",
  day: "numeric",
  month: "long",
});

export function dayLabel(unixSeconds: number, nowMs: number = Date.now()): string {
  const date = new Date(unixSeconds * 1000);
  const today = new Date(nowMs);
  const startOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((startOf(today) - startOf(date)) / 86_400_000);
  if (diffDays === 0) return "Today";
  if (diffDays === 1) return "Yesterday";
  return dayFormatter.format(date);
}

/** Parent folder of a path for display ("~/Documents" style is left to the caller). */
export function parentFolder(path: string): string {
  const i = path.lastIndexOf("/");
  return i <= 0 ? "/" : path.slice(0, i);
}

/**
 * Group already-sorted rows, keeping row order inside groups and ordering groups by first appearance.
 */
export function groupRows(
  rows: readonly FileRow[],
  by: GroupBy,
  nowMs: number = Date.now(),
): RowGroup[] {
  if (by === "none") return [{ label: "", rows: [...rows] }];
  const groups = new Map<string, FileRow[]>();
  for (const row of rows) {
    let label: string;
    if (by === "kind") label = KIND_LABELS[row.kind];
    else if (by === "folder") label = parentFolder(row.path);
    else {
      const d = latestDate(row);
      label = d === null ? "Unknown date" : dayLabel(d, nowMs);
    }
    const list = groups.get(label);
    if (list) list.push(row);
    else groups.set(label, [row]);
  }
  return [...groups].map(([label, groupRowsList]) => ({ label, rows: groupRowsList }));
}
