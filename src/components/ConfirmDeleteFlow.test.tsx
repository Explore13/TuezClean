import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DeletePlan, DeleteResult, ItemExplanation } from "../lib/ipc";
import { ConfirmDeleteFlow } from "./ConfirmDeleteFlow";

const ipcMock = vi.hoisted(() => ({
  prepareDelete: vi.fn<(paths: string[], permanent: boolean) => Promise<DeletePlan>>(),
  executeDelete: vi.fn<(planId: number, confirmation: string | null) => Promise<DeleteResult>>(),
  explainItem: vi.fn<(path: string, size: number | null) => Promise<ItemExplanation>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

function plan(partial: Partial<DeletePlan> = {}): DeletePlan {
  return {
    id: 7,
    permanent: false,
    totalSize: 3_000_000_000,
    allowedCount: 1,
    requiresTypedConfirmation: false,
    dryRun: false,
    items: [
      {
        path: "/Users/me/Code/app/.next",
        name: ".next",
        isDir: true,
        size: 3_000_000_000,
        blocked: null,
      },
    ],
    ...partial,
  };
}

const DONE: DeleteResult = {
  freed: 3_000_000_000,
  dryRun: false,
  results: [
    {
      path: "/Users/me/Code/app/.next",
      outcome: "trashed",
      size: 3_000_000_000,
      message: null,
      actionId: 1,
    },
  ],
};

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.prepareDelete.mockResolvedValue(plan());
  ipcMock.executeDelete.mockResolvedValue(DONE);
});

function renderFlow(paths = ["/Users/me/Code/app/.next"]) {
  const onClose = vi.fn<(r: DeleteResult | null) => void>();
  render(<ConfirmDeleteFlow paths={paths} onClose={onClose} />);
  return onClose;
}

async function toConfirm() {
  await userEvent.click(await screen.findByRole("button", { name: "Continue" }));
  return screen.findByRole("dialog", { name: "Move to Trash?" });
}

describe("ConfirmDeleteFlow", () => {
  it("first shows a review of every item with its path and size, Cancel focused", async () => {
    renderFlow();
    const dialog = await screen.findByRole("dialog", { name: "Review before deleting" });
    const list = within(dialog).getByRole("list", { name: "Items to delete" });
    expect(list).toHaveTextContent("/Users/me/Code/app/.next");
    expect(list).toHaveTextContent("3.0 GB");
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    expect(ipcMock.prepareDelete).toHaveBeenCalledWith(["/Users/me/Code/app/.next"], false);
  });

  it("cancel at review changes nothing", async () => {
    const onClose = renderFlow();
    const review = await screen.findByRole("dialog", { name: "Review before deleting" });
    await userEvent.click(within(review).getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledWith(null);
    expect(ipcMock.executeDelete).not.toHaveBeenCalled();
  });

  it("needs a second confirmation, then runs and reports what was freed", async () => {
    const onClose = renderFlow();
    const confirm = await toConfirm();
    expect(confirm).toHaveTextContent("Move to Trash 1 item (3.0 GB)?");
    expect(within(confirm).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.click(within(confirm).getByRole("button", { name: "Move to Trash" }));
    expect(ipcMock.executeDelete).toHaveBeenCalledWith(7, null);
    const done = await screen.findByRole("dialog", { name: "Done" });
    expect(done).toHaveTextContent("Freed 3.0 GB");
    await userEvent.click(within(done).getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledWith(DONE);
  });

  it("Enter never confirms: it activates the focused Cancel", async () => {
    const onClose = renderFlow();
    await toConfirm();
    await userEvent.keyboard("{Enter}");
    expect(ipcMock.executeDelete).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledWith(null);
  });

  it("Escape closes without deleting", async () => {
    const onClose = renderFlow();
    await toConfirm();
    await userEvent.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledWith(null);
    expect(ipcMock.executeDelete).not.toHaveBeenCalled();
  });

  it("requires typing DELETE for permanent deletes", async () => {
    ipcMock.prepareDelete.mockImplementation((_paths, permanent) =>
      Promise.resolve(plan({ permanent, requiresTypedConfirmation: permanent })),
    );
    renderFlow();
    await userEvent.click(await screen.findByRole("checkbox", { name: /Delete permanently/ }));
    await waitFor(() => {
      expect(ipcMock.prepareDelete).toHaveBeenLastCalledWith(["/Users/me/Code/app/.next"], true);
    });
    await userEvent.click(await screen.findByRole("button", { name: "Continue" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete permanently?" });
    const go = within(dialog).getByRole("button", { name: "Delete permanently" });
    expect(go).toBeDisabled();
    const input = within(dialog).getByRole("textbox", { name: "Type DELETE to confirm" });
    await userEvent.type(input, "delete{Enter}");
    expect(go).toBeDisabled();
    expect(ipcMock.executeDelete).not.toHaveBeenCalled();
    await userEvent.clear(input);
    await userEvent.type(input, "DELETE{Enter}");
    expect(ipcMock.executeDelete).not.toHaveBeenCalled(); // Enter still does nothing
    expect(go).toBeEnabled();
    await userEvent.click(go);
    expect(ipcMock.executeDelete).toHaveBeenCalledWith(7, "DELETE");
  });

  it("shows the protection alert when everything selected is protected", async () => {
    ipcMock.prepareDelete.mockResolvedValue(
      plan({
        allowedCount: 0,
        totalSize: 0,
        items: [
          {
            path: "/Users/me/.ssh",
            name: ".ssh",
            isDir: true,
            size: 0,
            blocked: {
              protection: "secrets",
              path: "/Users/me/.ssh",
              reason: "It holds keys, passwords, or tokens.",
            },
          },
        ],
      }),
    );
    const onClose = renderFlow(["/Users/me/.ssh"]);
    const alert = await screen.findByRole("dialog", { name: "Protected — not deleted" });
    expect(alert).toHaveTextContent("It holds keys, passwords, or tokens.");
    expect(
      within(alert).queryByRole("button", { name: /Trash|Delete|Continue/ }),
    ).not.toBeInTheDocument();
    await userEvent.click(within(alert).getByRole("button", { name: "OK" }));
    expect(onClose).toHaveBeenCalledWith(null);
  });

  it("lists protected items that will be kept alongside removable ones", async () => {
    ipcMock.prepareDelete.mockResolvedValue(
      plan({
        allowedCount: 1,
        items: [
          ...plan().items,
          {
            path: "/Users/me/Code/app",
            name: "app",
            isDir: true,
            size: 0,
            blocked: {
              protection: "source_code",
              path: "/Users/me/Code/app",
              reason: "It is part of a code project.",
            },
          },
        ],
      }),
    );
    renderFlow();
    const kept = await screen.findByRole("list", { name: "Protected items" });
    expect(kept).toHaveTextContent("It is part of a code project.");
    expect(screen.getByText("1 protected item will be kept:")).toBeInTheDocument();
  });

  it("explains simulated deletes in test builds", async () => {
    ipcMock.prepareDelete.mockResolvedValue(plan({ dryRun: true }));
    ipcMock.executeDelete.mockResolvedValue({
      freed: 0,
      dryRun: true,
      results: [
        {
          path: "/Users/me/Code/app/.next",
          outcome: "simulated",
          size: 1,
          message: null,
          actionId: null,
        },
      ],
    });
    renderFlow();
    expect(await screen.findByRole("note")).toHaveTextContent("deletes are simulated");
    const confirm = await toConfirm();
    await userEvent.click(within(confirm).getByRole("button", { name: "Move to Trash" }));
    expect(await screen.findByRole("dialog", { name: "Done" })).toHaveTextContent(
      "Nothing was removed",
    );
  });

  it("reports skipped items with reasons", async () => {
    ipcMock.executeDelete.mockResolvedValue({
      freed: 0,
      dryRun: false,
      results: [
        {
          path: "/Users/me/Code/app/.next",
          outcome: "skipped",
          size: 0,
          message: "It changed after you reviewed it, so it was not touched.",
          actionId: null,
        },
      ],
    });
    renderFlow();
    const confirm = await toConfirm();
    await userEvent.click(within(confirm).getByRole("button", { name: "Move to Trash" }));
    const list = await screen.findByRole("list", { name: "Not removed" });
    expect(list).toHaveTextContent("It changed after you reviewed it");
  });

  it("shows errors from the core in plain language", async () => {
    ipcMock.prepareDelete.mockRejectedValue({
      kind: "delete",
      message: "Delete failed: nothing selected",
    });
    renderFlow([]);
    expect(await screen.findByRole("alert")).toHaveTextContent("Delete failed: nothing selected");
  });

  it("explains an item with TuezClean's rule even when Ask AI is off", async () => {
    ipcMock.explainItem.mockResolvedValue({
      protected: null,
      rule: {
        title: "Build caches",
        level: "safe",
        reason: "Rebuilt automatically.",
        restore: "Build again.",
      },
      ai: null,
      aiNote: "Turn on Ask AI in Settings for a detailed explanation from your local model.",
    });
    renderFlow();
    const dialog = await screen.findByRole("dialog", { name: "Review before deleting" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Explain .next" }));
    expect(ipcMock.explainItem).toHaveBeenCalledWith("/Users/me/Code/app/.next", 3_000_000_000);
    const panel = await within(dialog).findByLabelText("Explanation");
    expect(panel).toHaveTextContent("Build caches.");
    expect(panel).toHaveTextContent("Rebuilt automatically.");
    expect(panel).toHaveTextContent("Turn on Ask AI");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Hide explanation for .next" }),
    );
    await userEvent.click(within(dialog).getByRole("button", { name: "Explain .next" }));
    expect(ipcMock.explainItem).toHaveBeenCalledTimes(1);
    expect(ipcMock.executeDelete).not.toHaveBeenCalled();
  });

  it("shows the AI's risks and what could break", async () => {
    ipcMock.explainItem.mockResolvedValue({
      protected: null,
      rule: null,
      ai: {
        level: "review",
        what: "Xcode archives.",
        risk: "Old builds are gone.",
        breaks: "You cannot re-upload those versions.",
        unaffected: "Your projects and Xcode.",
        restore: "Archive the project again.",
        model: "qwen3.5:latest",
        provider: "ollama",
      },
      aiNote: null,
    });
    renderFlow();
    const dialog = await screen.findByRole("dialog", { name: "Review before deleting" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Explain .next" }));
    const panel = await within(dialog).findByLabelText("Explanation");
    for (const text of [
      "What it is",
      "If you delete it",
      "Could stop working",
      "Not affected",
      "To get it back",
      "You cannot re-upload those versions.",
    ]) {
      expect(panel).toHaveTextContent(text);
    }
  });
});
