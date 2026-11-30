import { describe, expect, it } from "vitest";
import { IpcError, toIpcError } from "./ipc";

function parts(error: IpcError) {
  return { kind: error.kind, message: error.message };
}

describe("toIpcError", () => {
  it("keeps typed errors from Rust", () => {
    const error = toIpcError({ kind: "io", message: "disk gone" });
    expect(error).toBeInstanceOf(IpcError);
    expect(parts(error)).toEqual({ kind: "io", message: "disk gone" });
  });

  it("returns existing IpcError instances unchanged", () => {
    const original = new IpcError("io", "x");
    expect(toIpcError(original)).toBe(original);
  });

  it("wraps Error objects and strings", () => {
    expect(parts(toIpcError(new Error("boom")))).toEqual({ kind: "unknown", message: "boom" });
    expect(parts(toIpcError("plain"))).toEqual({ kind: "unknown", message: "plain" });
  });

  it("falls back to a generic message for anything else", () => {
    expect(parts(toIpcError(42))).toEqual({ kind: "unknown", message: "Something went wrong." });
    expect(toIpcError({ kind: 1, message: "x" }).kind).toBe("unknown");
  });
});
