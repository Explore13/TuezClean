import { describe, expect, it } from "vitest";
import { formatBytes, formatCount, formatDate, formatPercent, formatRelative } from "./format";

describe("formatBytes", () => {
  it("uses decimal units like Finder", () => {
    expect(formatBytes(0)).toBe("0 bytes");
    expect(formatBytes(1)).toBe("1 byte");
    expect(formatBytes(999)).toBe("999 bytes");
    expect(formatBytes(1000)).toBe("1.0 KB");
    expect(formatBytes(1_500_000)).toBe("1.5 MB");
    expect(formatBytes(286_000_000_000)).toBe("286 GB");
    expect(formatBytes(994_610_155_520)).toBe("995 GB");
    expect(formatBytes(2_000_000_000_000)).toBe("2.0 TB");
  });

  it("handles invalid input", () => {
    expect(formatBytes(-1)).toBe("—");
    expect(formatBytes(Number.NaN)).toBe("—");
  });
});

describe("formatPercent", () => {
  it("rounds and marks tiny shares", () => {
    expect(formatPercent(50, 200)).toBe("25%");
    expect(formatPercent(1, 1000)).toBe("<1%");
    expect(formatPercent(0, 100)).toBe("0%");
    expect(formatPercent(5, 0)).toBe("0%");
  });
});

describe("formatCount", () => {
  it("groups thousands", () => {
    expect(formatCount(4_215_009)).toBe("4,215,009");
  });
});

describe("formatRelative", () => {
  const now = 1_800_000_000_000;
  const s = now / 1000;
  it("describes elapsed time", () => {
    expect(formatRelative(s - 10, now)).toBe("just now");
    expect(formatRelative(s - 300, now)).toBe("5 min ago");
    expect(formatRelative(s - 3 * 3600, now)).toBe("3 h ago");
    expect(formatRelative(s - 86_400, now)).toBe("1 day ago");
    expect(formatRelative(s - 5 * 86_400, now)).toBe("5 days ago");
  });
  it("never goes negative for future times", () => {
    expect(formatRelative(s + 100, now)).toBe("just now");
  });
});

describe("formatDate", () => {
  it("returns a dash for missing dates", () => {
    expect(formatDate(null)).toBe("—");
    expect(formatDate(0)).toBe("—");
  });
  it("formats real dates", () => {
    expect(formatDate(1_800_000_000)).toMatch(/2027/);
  });
});
