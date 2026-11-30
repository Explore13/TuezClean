import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS } from "../test/fixtures";
import type { ItemExplanation, Category, DeletePlan, Settings } from "../lib/ipc";
import { CleanupView } from "./CleanupView";

const CATEGORIES: Category[] = [
  {
    ruleId: "build-cache",
    level: "safe",
    title: "Build caches",
    reason: "Rebuilt automatically.",
    restore: "Build again.",
    total: 150_000_000_000,
    items: [
      {
        path: "/Users/me/a/.turbo",
        name: ".turbo",
        isDir: true,
        size: 88_000_000_000,
        modified: 1_800_000_000,
        lastActivity: null,
      },
      {
        path: "/Users/me/b/.turbo",
        name: ".turbo",
        isDir: true,
        size: 62_000_000_000,
        modified: 1_800_000_000,
        lastActivity: null,
      },
    ],
  },
  {
    ruleId: "node-modules-inactive",
    level: "review",
    title: "node_modules of inactive projects",
    reason: "Project inactive.",
    restore: "npm install.",
    total: 2_000_000_000,
    items: [
      {
        path: "/Users/me/old/node_modules",
        name: "node_modules",
        isDir: true,
        size: 2_000_000_000,
        modified: null,
        lastActivity: 1_700_000_000,
      },
    ],
  },
];

const ipcMock = vi.hoisted(() => ({
  getSuggestions: vi.fn<() => Promise<Category[] | null>>(),
  prepareDelete: vi.fn<(paths: string[], permanent: boolean) => Promise<DeletePlan>>(),
  resolvePath: vi.fn<(input: string) => Promise<string>>(),
  explainItem: vi.fn<(path: string, size: number | null) => Promise<ItemExplanation>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

const EXPLANATION: ItemExplanation = {
  protected: null,
  rule: { title: "Rule", level: "safe" as const, reason: "Why.", restore: "How." },
  ai: null,
  aiNote: null,
};

const SETTINGS: Settings = DEFAULT_SETTINGS;

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getSuggestions.mockResolvedValue(CATEGORIES);
  ipcMock.prepareDelete.mockReturnValue(new Promise(() => undefined));
});

function renderView(settings: Settings = SETTINGS) {
  const update = vi.fn<(change: (s: Settings) => Settings) => Promise<void>>().mockResolvedValue();
  render(<CleanupView settings={settings} updateSettings={update} />);
  return update;
}

describe("CleanupView", () => {
  it("shows safe categories with totals, reasons and how to restore", async () => {
    renderView();
    const card = await screen.findByRole("region", { name: "Build caches" });
    expect(card).toHaveTextContent("2 · 150 GB");
    expect(card).toHaveTextContent("Rebuilt automatically.");
    expect(card).toHaveTextContent("To get it back: Build again.");
    expect(
      screen.queryByRole("region", { name: "node_modules of inactive projects" }),
    ).not.toBeInTheDocument();
  });

  it("review tab lists project caches with project activity", async () => {
    renderView();
    await userEvent.click(await screen.findByRole("tab", { name: /Review/ }));
    const card = await screen.findByRole("region", { name: "node_modules of inactive projects" });
    await userEvent.click(within(card).getByRole("button", { name: "Show items" }));
    expect(await within(card).findByText("/Users/me/old/node_modules")).toBeInTheDocument();
    expect(card).toHaveTextContent("Project changed");
  });

  it("select all, running total, and the delete flow gets exactly the selection", async () => {
    renderView();
    const card = await screen.findByRole("region", { name: "Build caches" });
    await userEvent.click(within(card).getByRole("checkbox", { name: "Select all Build caches" }));
    const bar = screen.getByRole("region", { name: "Selection" });
    expect(bar).toHaveTextContent("Selected 2 · 150 GB");
    await userEvent.click(within(bar).getByRole("button", { name: "Remove selected…" }));
    await waitFor(() => {
      expect(ipcMock.prepareDelete).toHaveBeenCalledWith(
        ["/Users/me/a/.turbo", "/Users/me/b/.turbo"],
        false,
      );
    });
  });

  it("individual selection updates the total", async () => {
    renderView();
    const card = await screen.findByRole("region", { name: "Build caches" });
    await userEvent.click(within(card).getByRole("button", { name: "Show items" }));
    await userEvent.click(
      await within(card).findByRole("checkbox", { name: "Select /Users/me/b/.turbo" }),
    );
    expect(screen.getByRole("region", { name: "Selection" })).toHaveTextContent(
      "Selected 1 · 62.0 GB",
    );
  });

  it("asks for a scan when there is none", async () => {
    ipcMock.getSuggestions.mockResolvedValue(null);
    renderView();
    expect(await screen.findByText(/Run a scan in Overview first/)).toBeInTheDocument();
  });

  it("keep tab explains protections and adds a protected folder", async () => {
    ipcMock.resolvePath.mockResolvedValue("/Users/me/Workspace/Office");
    const update = renderView();
    await userEvent.click(await screen.findByRole("tab", { name: /Keep/ }));
    expect(screen.getByText(/Keys and secrets/)).toBeInTheDocument();
    await userEvent.type(
      screen.getByRole("textbox", { name: "Folder to protect" }),
      "~/Workspace/Office",
    );
    await userEvent.click(screen.getByRole("button", { name: "Protect" }));
    await waitFor(() => {
      expect(update).toHaveBeenCalled();
    });
    expect(update.mock.calls[0]?.[0](SETTINGS).protectedPaths).toEqual([
      "/Users/me/Workspace/Office",
    ]);
  });

  it("removes a protected folder", async () => {
    const update = renderView({ ...SETTINGS, protectedPaths: ["/Users/me/Secret"] });
    await userEvent.click(await screen.findByRole("tab", { name: /Keep/ }));
    await userEvent.click(screen.getByRole("button", { name: "Stop protecting /Users/me/Secret" }));
    expect(
      update.mock.calls[0]?.[0]({ ...SETTINGS, protectedPaths: ["/Users/me/Secret"] })
        .protectedPaths,
    ).toEqual([]);
  });

  it("ignores an item so it is not suggested again", async () => {
    const update = renderView();
    const card = await screen.findByRole("region", { name: "Build caches" });
    await userEvent.click(within(card).getByRole("button", { name: "Show items" }));
    await userEvent.click(
      await within(card).findByRole("button", { name: "Ignore /Users/me/a/.turbo" }),
    );
    expect(update.mock.calls[0]?.[0](SETTINGS).ignoredPaths).toEqual(["/Users/me/a/.turbo"]);
    await waitFor(() => {
      expect(ipcMock.getSuggestions).toHaveBeenCalledTimes(2);
    });
  });
});

describe("explain", () => {
  it("explains a suggestion", async () => {
    ipcMock.explainItem.mockResolvedValue(EXPLANATION);
    renderView();
    const card = await screen.findByRole("region", { name: "Build caches" });
    await userEvent.click(within(card).getByRole("button", { name: "Show items" }));
    const buttons = await within(card).findAllByRole("button", { name: "Explain .turbo" });
    await userEvent.click(buttons[0] as HTMLElement);
    expect(ipcMock.explainItem).toHaveBeenCalledWith("/Users/me/a/.turbo", 88_000_000_000);
    expect(await screen.findByRole("dialog", { name: "What is .turbo?" })).toBeInTheDocument();
  });
});
