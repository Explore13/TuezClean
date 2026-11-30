import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

/*
 * jsdom has no layout engine. Give elements a fixed size so size-dependent
 * components render: the treemap (ResizeObserver) and virtual lists (client size).
 */
const TEST_WIDTH = 600;
const TEST_HEIGHT = 240;

class FixedSizeResizeObserver implements ResizeObserver {
  constructor(private readonly callback: ResizeObserverCallback) {}
  observe(target: Element): void {
    const rect = { width: TEST_WIDTH, height: TEST_HEIGHT } as DOMRectReadOnly;
    this.callback([{ target, contentRect: rect } as ResizeObserverEntry], this);
  }
  unobserve(): void {}
  disconnect(): void {}
}
globalThis.ResizeObserver = FixedSizeResizeObserver;

Object.defineProperty(HTMLElement.prototype, "clientWidth", {
  configurable: true,
  get: () => TEST_WIDTH,
});
Object.defineProperty(HTMLElement.prototype, "clientHeight", {
  configurable: true,
  get: () => TEST_HEIGHT,
});

afterEach(() => {
  cleanup();
});
