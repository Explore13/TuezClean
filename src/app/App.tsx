import { useEffect, useState } from "react";
import { formatBytes } from "../lib/format";
import { ipc, type BuildInfo, type Settings, type VolumeStatus } from "../lib/ipc";
import { CleanupView } from "../views/CleanupView";
import { DuplicatesView } from "../views/DuplicatesView";
import { FilesView } from "../views/FilesView";
import { FullDiskAccessView } from "../views/FullDiskAccessView";
import { HistoryView } from "../views/HistoryView";
import { OrganizeView } from "../views/OrganizeView";
import { OverviewView } from "../views/OverviewView";
import { RecentsView } from "../views/RecentsView";
import { SearchView } from "../views/SearchView";
import { SettingsView } from "../views/SettingsView";
import { Sidebar, type NavItem } from "./Sidebar";
import { useFullDiskAccess } from "./useFullDiskAccess";
import { useSettings } from "./useSettings";

type Section =
  | "recents"
  | "files"
  | "overview"
  | "cleanup"
  | "duplicates"
  | "search"
  | "organize"
  | "history"
  | "settings";

const SECTIONS: readonly NavItem<Section>[] = [
  { key: "recents", label: "Recents" },
  { key: "files", label: "Files" },
  { key: "overview", label: "Overview" },
  { key: "cleanup", label: "Clean up" },
  { key: "duplicates", label: "Duplicates" },
  { key: "search", label: "Search" },
  { key: "organize", label: "Organize" },
  { key: "history", label: "History" },
  { key: "settings", label: "Settings" },
];

interface ViewProps {
  settings: Settings;
  updateSettings: (change: (s: Settings) => Settings) => Promise<void>;
  replaceSettings: (s: Settings) => void;
}

const VIEWS: Record<Section, (props: ViewProps) => React.JSX.Element> = {
  recents: RecentsView,
  files: FilesView,
  overview: OverviewView,
  cleanup: CleanupView,
  duplicates: DuplicatesView,
  search: SearchView,
  organize: OrganizeView,
  history: HistoryView,
  settings: SettingsView,
};

export function App() {
  const { state, recheck } = useFullDiskAccess();
  const { settings, update, replace, error: settingsError } = useSettings();
  const [volume, setVolume] = useState<VolumeStatus | null>(null);
  const [section, setSection] = useState<Section>("recents");
  const [build, setBuild] = useState<BuildInfo | null>(null);

  useEffect(() => {
    ipc
      .getBuildInfo()
      .then(setBuild)
      .catch(() => undefined);
  }, [settings?.allowRealDeleteInDebug]);

  // Low-space banner: refresh on start, on window focus, and when thresholds change.
  const lowPercent = settings?.alerts.lowPercent;
  const criticalPercent = settings?.alerts.criticalPercent;
  useEffect(() => {
    const refresh = () => {
      ipc
        .getVolumeStatus()
        .then(setVolume)
        .catch(() => undefined);
    };
    refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
    };
  }, [lowPercent, criticalPercent]);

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
        {volume && volume.level !== "ok" && section !== "cleanup" && (
          <div
            role="alert"
            className={`mx-3 mb-2 flex items-center gap-3 rounded-md border px-3 py-1.5 ${
              volume.level === "critical"
                ? "border-keep/60 text-keep"
                : "border-review/60 text-review"
            }`}
          >
            <span>
              {volume.level === "critical" ? "Your disk is almost full" : "Disk space is low"}:{" "}
              {formatBytes(volume.usage.availableBytes)} free ({Math.round(volume.freePercent)}%).
            </span>
            <button
              type="button"
              className="ml-auto rounded px-2 py-0.5 font-medium hover:bg-border"
              onClick={() => {
                setSection("cleanup");
              }}
            >
              Free up space
            </button>
          </div>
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
            <View settings={settings} updateSettings={update} replaceSettings={replace} />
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
