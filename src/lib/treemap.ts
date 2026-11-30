/**
 * Squarified treemap layout (Bruls, Huizing, van Wijk 2000).
 * Pure function: items in, rectangles out. Areas are proportional to `value`.
 */

export interface TreemapItem<T> {
  value: number;
  data: T;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TreemapCell<T> extends Rect {
  data: T;
}

/** Worst aspect ratio of a row of areas laid along a side of length `side`. */
function worstRatio(row: number[], side: number): number {
  let sum = 0;
  let max = 0;
  let min = Number.POSITIVE_INFINITY;
  for (const area of row) {
    sum += area;
    if (area > max) max = area;
    if (area < min) min = area;
  }
  if (sum === 0 || side === 0) return Number.POSITIVE_INFINITY;
  const s2 = side * side;
  const sum2 = sum * sum;
  return Math.max((s2 * max) / sum2, sum2 / (s2 * min));
}

export function squarify<T>(items: TreemapItem<T>[], bounds: Rect): TreemapCell<T>[] {
  const valid = items.filter((i) => Number.isFinite(i.value) && i.value > 0);
  const total = valid.reduce((s, i) => s + i.value, 0);
  if (total <= 0 || bounds.width <= 0 || bounds.height <= 0) return [];

  const sorted = [...valid].sort((a, b) => b.value - a.value);
  const scale = (bounds.width * bounds.height) / total;
  const areas = sorted.map((i) => i.value * scale);

  const cells: TreemapCell<T>[] = [];
  let free: Rect = { ...bounds };
  let start = 0;

  while (start < sorted.length) {
    const side = Math.min(free.width, free.height);
    let end = start + 1;
    let row = areas.slice(start, end);
    // Grow the row while it improves (or keeps) the worst aspect ratio.
    while (end < sorted.length) {
      const next = areas.slice(start, end + 1);
      if (worstRatio(next, side) > worstRatio(row, side)) break;
      row = next;
      end += 1;
    }

    const rowSum = row.reduce((s, a) => s + a, 0);
    const horizontal = free.width >= free.height; // lay the row as a column on the left
    const thickness = rowSum / side;
    let offset = 0;
    for (let k = 0; k < row.length; k++) {
      const item = sorted[start + k];
      const area = row[k];
      if (item === undefined || area === undefined) continue;
      const length = area / thickness;
      cells.push(
        horizontal
          ? { x: free.x, y: free.y + offset, width: thickness, height: length, data: item.data }
          : { x: free.x + offset, y: free.y, width: length, height: thickness, data: item.data },
      );
      offset += length;
    }
    free = horizontal
      ? { x: free.x + thickness, y: free.y, width: free.width - thickness, height: free.height }
      : { x: free.x, y: free.y + thickness, width: free.width, height: free.height - thickness };
    start = end;
  }
  return cells;
}
