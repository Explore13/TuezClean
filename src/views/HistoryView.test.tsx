import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HistoryEntry } from "../lib/ipc";
import { HistoryView } from "./HistoryView";

function entry(partial: Partial<HistoryEntry> & Pick<HistoryEntry, "id">): HistoryEntry {
  return {
    time: 1_800_000_000,
    method: "trash",
    originalPath: `/Users/me/item${partial.id}`,
    trashPath: `/Users/me/.Trash/item${partial.id}`,
    size: 1_000_000,
    undone: false,
    detail: null,
    canUndo: true,
    ...partial,
  };
}

const ipcMock = vi.hoisted(() => ({
  getHistory: vi.fn<() => Promise<HistoryEntry[]>>(),
  undoAction: vi.fn<(id: number) => Promise<HistoryEntry>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getHistory.mockResolvedValue([
    entry({ id: 2 }),
    entry({ id: 1, method: "permanent", trashPath: null, canUndo: false }),
  ]);
});

describe("HistoryView", () => {
  it("lists removed items with method and size", async () => {
    render(<HistoryView />);
    expect(await screen.findByText("/Users/me/item2")).toBeInTheDocument();
    expect(screen.getByText(/Moved to Trash/)).toBeInTheDocument();
    expect(screen.getByText(/Deleted permanently/)).toBeInTheDocument();
    // Only Trash moves can be put back.
    expect(screen.getAllByRole("button", { name: /Put back/ })).toHaveLength(1);
  });

  it("puts an item back and reloads", async () => {
    ipcMock.undoAction.mockResolvedValue(entry({ id: 2, undone: true, canUndo: false }));
    render(<HistoryView />);
    await userEvent.click(await screen.findByRole("button", { name: "Put back /Users/me/item2" }));
    expect(ipcMock.undoAction).toHaveBeenCalledWith(2);
    expect(await screen.findByRole("status")).toHaveTextContent("Put back /Users/me/item2");
    await waitFor(() => {
      expect(ipcMock.getHistory).toHaveBeenCalledTimes(2);
    });
  });

  it("explains why an undo failed", async () => {
    ipcMock.undoAction.mockRejectedValue({
      kind: "undo",
      message:
        "Could not put it back: it is no longer in the Trash (the Trash may have been emptied)",
    });
    render(<HistoryView />);
    await userEvent.click(await screen.findByRole("button", { name: "Put back /Users/me/item2" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("the Trash may have been emptied");
  });

  it("says when nothing was removed", async () => {
    ipcMock.getHistory.mockResolvedValue([]);
    render(<HistoryView />);
    expect(await screen.findByText("Nothing removed yet.")).toBeInTheDocument();
  });
});
