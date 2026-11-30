import { describe, expect, it } from "vitest";
import {
  dayLabel,
  groupRows,
  isBrowsable,
  parentFolder,
  rowFromEntry,
  sortRows,
  type FileRow,
} from "./fileRows";

function row(partial: Partial<FileRow> & Pick<FileRow, "name">): FileRow {
  return {
    key: partial.name,
    path: `/Users/me/${partial.name}`,
    isDir: false,
    isPackage: false,
    size: null,
    lastOpened: null,
    modified: null,
    created: null,
    added: null,
    kind: "other",
    badges: [],
    ...partial,
  };
}

const rows = [
  row({ name: "b.pdf", size: 300, modified: 30, kind: "document" }),
  row({ name: "A folder", isDir: true, kind: "folder", modified: 10 }),
  row({ name: "c.mov", size: 900, modified: 20, kind: "video" }),
  row({ name: "file10.txt", size: 5, kind: "document" }),
  row({ name: "file2.txt", size: 5, kind: "document" }),
];

const names = (list: FileRow[]) => list.map((r) => r.name);

describe("sortRows", () => {
  it("sorts names naturally (file2 before file10)", () => {
    expect(names(sortRows(rows, { key: "name", descending: false }))).toEqual([
      "A folder",
      "b.pdf",
      "c.mov",
      "file2.txt",
      "file10.txt",
    ]);
  });

  it("sorts sizes descending with unknown sizes last", () => {
    expect(names(sortRows(rows, { key: "size", descending: true }))).toEqual([
      "c.mov",
      "b.pdf",
      "file2.txt",
      "file10.txt",
      "A folder",
    ]);
  });

  it("keeps unknown values last in ascending order too", () => {
    const sorted = sortRows(rows, { key: "modified", descending: false });
    expect(names(sorted).slice(0, 3)).toEqual(["A folder", "c.mov", "b.pdf"]);
    expect(sorted.slice(3).every((r) => r.modified === null)).toBe(true);
  });

  it("can keep folders on top", () => {
    const sorted = sortRows(rows, { key: "size", descending: true, foldersFirst: true });
    expect(sorted[0]?.name).toBe("A folder");
  });

  it("does not mutate the input", () => {
    const copy = [...rows];
    sortRows(rows, { key: "name", descending: true });
    expect(rows).toEqual(copy);
  });
});

describe("groupRows", () => {
  const now = new Date(2026, 10, 30, 12, 0, 0).getTime();
  const today = now / 1000;
  const dayRows = [
    row({ name: "now.txt", lastOpened: today - 60 }),
    row({ name: "yday.txt", modified: today - 86_400 }),
    row({ name: "old.txt", added: today - 5 * 86_400 }),
    row({ name: "never.txt" }),
  ];

  it("groups by day with friendly labels", () => {
    const groups = groupRows(dayRows, "day", now);
    expect(groups.map((g) => g.label)).toEqual([
      "Today",
      "Yesterday",
      "Wednesday 25 November",
      "Unknown date",
    ]);
  });

  it("groups by kind and folder, preserving order", () => {
    const byKind = groupRows(rows, "kind");
    expect(byKind.map((g) => g.label)).toEqual(["Document", "Folder", "Video"]);
    expect(names(byKind[0]?.rows ?? [])).toEqual(["b.pdf", "file10.txt", "file2.txt"]);
    const byFolder = groupRows(
      [
        row({ name: "a", path: "/x/a" }),
        row({ name: "b", path: "/y/b" }),
        row({ name: "c", path: "/x/c" }),
      ],
      "folder",
    );
    expect(byFolder.map((g) => [g.label, g.rows.length])).toEqual([
      ["/x", 2],
      ["/y", 1],
    ]);
  });

  it("returns one unlabeled group when not grouping", () => {
    expect(groupRows(rows, "none")).toEqual([{ label: "", rows }]);
  });
});

describe("helpers", () => {
  it("parentFolder", () => {
    expect(parentFolder("/Users/me/a.txt")).toBe("/Users/me");
    expect(parentFolder("/a")).toBe("/");
  });

  it("dayLabel", () => {
    const now = new Date(2026, 10, 30, 0, 30).getTime();
    expect(dayLabel(now / 1000 - 3600, now)).toBe("Yesterday");
  });

  it("packages are not browsable; folders are", () => {
    expect(isBrowsable({ isDir: true, isPackage: false })).toBe(true);
    expect(isBrowsable({ isDir: true, isPackage: true })).toBe(false);
    expect(isBrowsable({ isDir: false, isPackage: false })).toBe(false);
  });

  it("rowFromEntry adds badges", () => {
    const r = rowFromEntry({
      name: "node_modules",
      path: "/p/node_modules",
      isDir: true,
      isSymlink: false,
      isHidden: false,
      isPackage: false,
      size: 10,
      fileCount: 3,
      modified: 1,
      created: 1,
      accessed: 1,
      dataless: false,
      summarized: true,
      kind: "folder",
    });
    expect(r.badges).toEqual(["Cache"]);
  });
});
