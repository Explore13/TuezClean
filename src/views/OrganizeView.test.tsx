import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemExplanation, DeletePlan, MoveResult, OrganizePlan } from "../lib/ipc";
import { OrganizeView } from "./OrganizeView";

const PLAN: OrganizePlan = {
  tidy: [
    {
      root: "/Users/me/Downloads",
      label: "Downloads",
      moves: [
        {
          from: "/Users/me/Downloads/Setup.dmg",
          to: "/Users/me/Downloads/Installers/Setup.dmg",
          name: "Setup.dmg",
          folder: "Installers",
          size: 50_000_000,
        },
        {
          from: "/Users/me/Downloads/cv.pdf",
          to: "/Users/me/Downloads/Documents/cv.pdf",
          name: "cv.pdf",
          folder: "Documents",
          size: 100_000,
        },
      ],
    },
  ],
  emptyFolders: ["/Users/me/Documents/old"],
  outsideProjects: ["/Users/me/Desktop/old-site"],
  nested: [{ path: "/Users/me/Documents/a", depth: 5 }],
};

const ipcMock = vi.hoisted(() => ({
  getOrganizePlan: vi.fn<() => Promise<OrganizePlan>>(),
  applyMoves: vi.fn<(m: { from: string; to: string }[]) => Promise<MoveResult[]>>(),
  prepareDelete: vi.fn<(paths: string[], permanent: boolean) => Promise<DeletePlan>>(),
  revealPath: vi.fn<(p: string) => Promise<null>>(),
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

beforeEach(() => {
  vi.clearAllMocks();
  ipcMock.getOrganizePlan.mockResolvedValue(PLAN);
  ipcMock.prepareDelete.mockReturnValue(new Promise(() => undefined));
  ipcMock.revealPath.mockResolvedValue(null);
});

describe("OrganizeView", () => {
  it("previews each move with its target folder", async () => {
    render(<OrganizeView />);
    const card = await screen.findByRole("region", { name: "Tidy Downloads" });
    expect(card).toHaveTextContent("2 loose files");
    expect(card).toHaveTextContent("Into: Installers (1) · Documents (1)");
    expect(await within(card).findByText("→ Installers/")).toBeInTheDocument();
  });

  it("moves only the selected files after confirming, Cancel focused", async () => {
    ipcMock.applyMoves.mockResolvedValue([
      {
        from: "/Users/me/Downloads/Setup.dmg",
        to: "/Users/me/Downloads/Installers/Setup.dmg",
        outcome: "moved",
        message: null,
      },
    ]);
    render(<OrganizeView />);
    const card = await screen.findByRole("region", { name: "Tidy Downloads" });
    await userEvent.click(await within(card).findByRole("checkbox", { name: "Select Setup.dmg" }));
    await userEvent.click(within(card).getByRole("button", { name: "Move selected…" }));
    const dialog = await screen.findByRole("dialog", { name: "Move 1 file?" });
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.click(within(dialog).getByRole("button", { name: "Move" }));
    expect(ipcMock.applyMoves).toHaveBeenCalledWith([
      { from: "/Users/me/Downloads/Setup.dmg", to: "/Users/me/Downloads/Installers/Setup.dmg" },
    ]);
    expect(await screen.findByRole("dialog", { name: "Done" })).toHaveTextContent("Moved 1 file.");
    await waitFor(() => {
      expect(ipcMock.getOrganizePlan).toHaveBeenCalledTimes(2);
    });
  });

  it("cancel moves nothing", async () => {
    render(<OrganizeView />);
    const card = await screen.findByRole("region", { name: "Tidy Downloads" });
    await userEvent.click(within(card).getByRole("checkbox", { name: "Select all in Downloads" }));
    await userEvent.click(within(card).getByRole("button", { name: "Move selected…" }));
    await userEvent.keyboard("{Enter}"); // Enter activates the focused Cancel
    expect(ipcMock.applyMoves).not.toHaveBeenCalled();
  });

  it("reports moves that were refused", async () => {
    ipcMock.applyMoves.mockResolvedValue([
      {
        from: "/Users/me/Downloads/cv.pdf",
        to: "/Users/me/Downloads/Documents/cv.pdf",
        outcome: "skipped",
        message: "Something with that name is already there; nothing was overwritten.",
      },
    ]);
    render(<OrganizeView />);
    const card = await screen.findByRole("region", { name: "Tidy Downloads" });
    await userEvent.click(within(card).getByRole("checkbox", { name: "Select all in Downloads" }));
    await userEvent.click(within(card).getByRole("button", { name: "Move selected…" }));
    await userEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Move" }),
    );
    expect(await screen.findByRole("list", { name: "Not moved" })).toHaveTextContent(
      "nothing was overwritten",
    );
  });

  it("sends empty folders through the delete review", async () => {
    render(<OrganizeView />);
    const section = await screen.findByRole("region", { name: "Empty folders" });
    const trash = within(section).getByRole("button", { name: "Move to Trash…" });
    expect(trash).toBeDisabled();
    await userEvent.click(
      await within(section).findByRole("checkbox", { name: "Select /Users/me/Documents/old" }),
    );
    await userEvent.click(trash);
    await waitFor(() => {
      expect(ipcMock.prepareDelete).toHaveBeenCalledWith(["/Users/me/Documents/old"], false);
    });
  });

  it("only lists projects and nested folders, with Reveal", async () => {
    render(<OrganizeView />);
    const projects = await screen.findByRole("region", { name: "Code projects outside Workspace" });
    expect(projects).toHaveTextContent("never moves code projects");
    expect(within(projects).queryByRole("checkbox")).not.toBeInTheDocument();
    await userEvent.click(
      within(projects).getByRole("button", { name: "Reveal /Users/me/Desktop/old-site" }),
    );
    expect(ipcMock.revealPath).toHaveBeenCalledWith("/Users/me/Desktop/old-site");
    expect(screen.getByRole("region", { name: "Deeply nested folders" })).toHaveTextContent(
      "5 levels",
    );
  });

  it("says when everything is tidy", async () => {
    ipcMock.getOrganizePlan.mockResolvedValue({
      tidy: [],
      emptyFolders: [],
      outsideProjects: [],
      nested: [],
    });
    render(<OrganizeView />);
    expect(await screen.findByText("Everything looks tidy.")).toBeInTheDocument();
  });
});

describe("explain", () => {
  it("explains a file before moving it", async () => {
    ipcMock.explainItem.mockResolvedValue(EXPLANATION);
    render(<OrganizeView />);
    const card = await screen.findByRole("region", { name: "Tidy Downloads" });
    await userEvent.click(await within(card).findByRole("button", { name: "Explain Setup.dmg" }));
    expect(ipcMock.explainItem).toHaveBeenCalledWith("/Users/me/Downloads/Setup.dmg", 50_000_000);
    expect(await screen.findByRole("dialog", { name: "What is Setup.dmg?" })).toBeInTheDocument();
    expect(ipcMock.applyMoves).not.toHaveBeenCalled();
  });
});
