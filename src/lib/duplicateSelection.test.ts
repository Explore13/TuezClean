import { describe, expect, it } from "vitest";
import { canSelect, selectAllButOldest } from "./duplicateSelection";
import type { DuplicateGroup } from "./ipc";

const group: DuplicateGroup = {
  size: 100,
  reclaimable: 200,
  files: [
    { path: "/a", name: "a", modified: 300, protected: false, location: "local" },
    { path: "/b", name: "b", modified: 100, protected: false, location: "local" },
    { path: "/c", name: "c", modified: 200, protected: false, location: "local" },
  ],
};

describe("canSelect", () => {
  it("always leaves one copy", () => {
    expect(canSelect(group, "/a", new Set())).toBe(true);
    expect(canSelect(group, "/c", new Set(["/a"]))).toBe(true);
    expect(canSelect(group, "/c", new Set(["/a", "/b"]))).toBe(false);
    // Already-selected copies can be unselected.
    expect(canSelect(group, "/a", new Set(["/a", "/b"]))).toBe(true);
  });

  it("never allows protected copies, and allows all others when one is protected", () => {
    const g: DuplicateGroup = {
      ...group,
      files: [
        { path: "/p", name: "p", modified: 1, protected: true, location: "local" },
        { path: "/x", name: "x", modified: 2, protected: false, location: "local" },
      ],
    };
    expect(canSelect(g, "/p", new Set())).toBe(false);
    expect(canSelect(g, "/x", new Set())).toBe(true);
    expect(canSelect(g, "/missing", new Set())).toBe(false);
  });
});

describe("selectAllButOldest", () => {
  it("keeps the oldest copy", () => {
    expect(selectAllButOldest(group).sort()).toEqual(["/a", "/c"]);
  });

  it("selects every unprotected copy when a protected one stays", () => {
    const g: DuplicateGroup = {
      ...group,
      files: [
        { path: "/p", name: "p", modified: 9, protected: true, location: "local" },
        { path: "/x", name: "x", modified: 1, protected: false, location: "local" },
      ],
    };
    expect(selectAllButOldest(g)).toEqual(["/x"]);
  });
});
