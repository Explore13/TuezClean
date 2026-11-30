import { describe, expect, it } from "vitest";
import { squarify, type Rect } from "./treemap";

const bounds: Rect = { x: 0, y: 0, width: 600, height: 400 };

function overlaps(a: Rect, b: Rect): boolean {
  const eps = 1e-6;
  return (
    a.x + eps < b.x + b.width &&
    b.x + eps < a.x + a.width &&
    a.y + eps < b.y + b.height &&
    b.y + eps < a.y + a.height
  );
}

describe("squarify", () => {
  const items = [500, 300, 120, 80, 50, 30, 10, 5].map((value, i) => ({ value, data: `item${i}` }));

  it("fills the bounds exactly", () => {
    const cells = squarify(items, bounds);
    const area = cells.reduce((s, c) => s + c.width * c.height, 0);
    expect(area).toBeCloseTo(bounds.width * bounds.height, 3);
  });

  it("gives each item area proportional to its value", () => {
    const cells = squarify(items, bounds);
    const total = items.reduce((s, i) => s + i.value, 0);
    for (const cell of cells) {
      const item = items.find((i) => i.data === cell.data);
      expect(item).toBeDefined();
      const expected = ((item?.value ?? 0) / total) * bounds.width * bounds.height;
      expect(cell.width * cell.height).toBeCloseTo(expected, 3);
    }
  });

  it("keeps cells inside the bounds without overlap", () => {
    const cells = squarify(items, bounds);
    for (const c of cells) {
      expect(c.x).toBeGreaterThanOrEqual(-1e-6);
      expect(c.y).toBeGreaterThanOrEqual(-1e-6);
      expect(c.x + c.width).toBeLessThanOrEqual(bounds.width + 1e-6);
      expect(c.y + c.height).toBeLessThanOrEqual(bounds.height + 1e-6);
    }
    for (let i = 0; i < cells.length; i++) {
      for (let j = i + 1; j < cells.length; j++) {
        const a = cells[i];
        const b = cells[j];
        if (a && b) expect(overlaps(a, b)).toBe(false);
      }
    }
  });

  it("produces reasonably square cells for the largest items", () => {
    const [first] = squarify(items, bounds);
    expect(first).toBeDefined();
    if (first) {
      const ratio = Math.max(first.width / first.height, first.height / first.width);
      expect(ratio).toBeLessThan(3);
    }
  });

  it("ignores zero, negative and non-finite values", () => {
    const cells = squarify(
      [
        { value: 10, data: "a" },
        { value: 0, data: "zero" },
        { value: -5, data: "neg" },
        { value: Number.NaN, data: "nan" },
      ],
      bounds,
    );
    expect(cells.map((c) => c.data)).toEqual(["a"]);
  });

  it("returns nothing for empty input or empty bounds", () => {
    expect(squarify([], bounds)).toEqual([]);
    expect(squarify(items, { x: 0, y: 0, width: 0, height: 100 })).toEqual([]);
  });

  it("respects a non-zero origin", () => {
    const cells = squarify(items, { x: 50, y: 20, width: 100, height: 100 });
    for (const c of cells) {
      expect(c.x).toBeGreaterThanOrEqual(50 - 1e-6);
      expect(c.y).toBeGreaterThanOrEqual(20 - 1e-6);
    }
  });
});
