import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemExplanation } from "../lib/ipc";
import { ExplainButton, useExplain } from "./ExplainDialog";

const ipcMock = vi.hoisted(() => ({
  explainItem: vi.fn<(path: string, size: number | null) => Promise<ItemExplanation>>(),
}));

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return { ...actual, ipc: ipcMock };
});

function Harness() {
  const explain = useExplain();
  return (
    <>
      <ExplainButton
        name="Setup.dmg"
        onClick={() => {
          explain.open({ path: "/Users/me/Downloads/Setup.dmg", name: "Setup.dmg", size: 5 });
        }}
      />
      {explain.dialog}
    </>
  );
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe("Explain dialog", () => {
  it("shows rule, protection and AI sections for any item", async () => {
    ipcMock.explainItem.mockResolvedValue({
      protected: null,
      rule: {
        title: "Installers in Downloads",
        level: "review",
        reason: "Usually not needed.",
        restore: "Download again.",
      },
      ai: {
        level: "review",
        what: "A disk image installer.",
        risk: "You cannot reinstall from it.",
        breaks: "Nothing; the app is already installed.",
        unaffected: "The installed app.",
        restore: "Download it again.",
        model: "qwen3.5:latest",
        provider: "ollama",
      },
      aiNote: null,
    });
    render(<Harness />);
    await userEvent.click(screen.getByRole("button", { name: "Explain Setup.dmg" }));
    expect(ipcMock.explainItem).toHaveBeenCalledWith("/Users/me/Downloads/Setup.dmg", 5);
    const dialog = await screen.findByRole("dialog", { name: "What is Setup.dmg?" });
    expect(dialog).toHaveTextContent("/Users/me/Downloads/Setup.dmg");
    expect(await within(dialog).findByText("Installers in Downloads.")).toBeInTheDocument();
    expect(dialog).toHaveTextContent("Nothing; the app is already installed.");
    expect(within(dialog).getByRole("button", { name: "Close" })).toHaveFocus();
    await userEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("explains why protected items are kept", async () => {
    ipcMock.explainItem.mockResolvedValue({
      protected: "It holds keys, passwords, or tokens.",
      rule: null,
      ai: null,
      aiNote: "Turn on Ask AI in Settings for a detailed explanation from your local model.",
    });
    render(<Harness />);
    await userEvent.click(screen.getByRole("button", { name: "Explain Setup.dmg" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText(/It holds keys/)).toBeInTheDocument();
    expect(dialog).toHaveTextContent("Turn on Ask AI");
  });

  it("shows errors", async () => {
    ipcMock.explainItem.mockRejectedValue({
      kind: "path_missing",
      message: "It no longer exists.",
    });
    render(<Harness />);
    await userEvent.click(screen.getByRole("button", { name: "Explain Setup.dmg" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("It no longer exists.");
  });
});
