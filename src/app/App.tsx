import { useEffect, useState } from "react";
import { ipc, type BuildInfo, type Settings } from "../lib/ipc";
import { CleanupView } from "../views/CleanupView";
import { FilesView } from "../views/FilesView";
import { FullDiskAccessView } from "../views/FullDiskAccessView";
import { HistoryView } from "../views/HistoryView";
import { OverviewView } from "../views/OverviewView";
import { RecentsView } from "../views/RecentsView";
import { Sidebar, type NavItem } from "./Sidebar";
import { useFullDiskAccess } from "./useFullDiskAccess";
import { useSettings } from "./useSettings";

type Section = "recents" | "files" | "overview" | "cleanup" | "history";

const SECTIONS: readonly NavItem<Section>[] = [
  { key: "recents", label: "Recents" },
  { key: "files", label: "Files" },
  { key: "overview", label: "Overview" },
  { key: "cleanup", label: "Clean up" },
  { key: "history", label: "History" },
];

interface ViewProps {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
}

const VIEWS: Record<Section, (props: ViewProps) => React.JSX.Element> = {
  recents: RecentsView,
  files: FilesView,
  overview: OverviewView,
  cleanup: CleanupView,
  history: HistoryView,
};

export function App() {
  const { state, recheck } = useFullDiskAccess();
  const { settings, update, error: settingsError } = useSettings();
  const [section, setSection] = useState<Section>("recents");
  const [build, setBuild] = useState<BuildInfo | null>(null);

  useEffect(() => {
    ipc
      .getBuildInfo()
      .then(setBuild)
      .catch(() => undefined);
  }, [settings?.allowRealDeleteInDebug]);

  if (state.phase === "loading") {
    return (
      <Frame>
        <p className="p-8 text-muted" role="status">
          Checking permissions…
        </p>
      </Frame>
    );
  }

  if (state.status !== "granted") {
    return (
      <Frame>
        <FullDiskAccessView status={state.status} onRecheck={recheck} />
      </Frame>
    );
  }

  const View = VIEWS[section];
  return (
    <div className="flex h-full">
      <div className="flex flex-col bg-sidebar">
        {/* Space for the macOS traffic lights; also drags the window. */}
        <div data-tauri-drag-region className="h-10 shrink-0" />
        <Sidebar items={SECTIONS} active={section} onSelect={setSection} />
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div data-tauri-drag-region className="h-7 shrink-0" />
        {build?.dryRun && (
          <p
            role="note"
            className="mx-3 mb-2 rounded-md border border-review/50 px-3 py-1 text-[12px] text-review"
          >
            Test build: deletes are simulated. Nothing is removed.
          </p>
        )}
        {settingsError !== null && (
          <p role="alert" className="mx-3 mb-2 text-keep">
            {settingsError}
          </p>
        )}
        <div className="min-h-0 flex-1">
          {settings === null ? (
            <p className="p-8 text-muted" role="status">
              Loading…
            </p>
          ) : (
            <View settings={settings} updateSettings={update} />
          )}
        </div>
      </div>
    </div>
  );
}

/** Full-width layout used before the main app is available. */
function Frame({ children }: { children: React.ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <div data-tauri-drag-region className="h-7 shrink-0" />
      <div className="min-h-0 flex-1">{children}</div>
    </div>
  );
}
