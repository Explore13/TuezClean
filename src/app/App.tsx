import { useState } from "react";
import { FullDiskAccessView } from "../views/FullDiskAccessView";
import { OverviewView } from "../views/OverviewView";
import { Sidebar, type NavItem } from "./Sidebar";
import { useFullDiskAccess } from "./useFullDiskAccess";

type Section = "overview";

const SECTIONS: readonly NavItem<Section>[] = [{ key: "overview", label: "Overview" }];

const VIEWS: Record<Section, () => React.JSX.Element> = {
  overview: OverviewView,
};

export function App() {
  const { state, recheck } = useFullDiskAccess();
  const [section, setSection] = useState<Section>("overview");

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

  return (
    <div className="flex h-full">
      <div className="flex flex-col bg-sidebar">
        {/* Space for the macOS traffic lights; also drags the window. */}
        <div data-tauri-drag-region className="h-10 shrink-0" />
        <Sidebar items={SECTIONS} active={section} onSelect={setSection} />
      </div>
      <div className="flex min-w-0 flex-1 flex-col">
        <div data-tauri-drag-region className="h-7 shrink-0" />
        <div className="min-h-0 flex-1">
          <ActiveView section={section} />
        </div>
      </div>
    </div>
  );
}

function ActiveView({ section }: { section: Section }) {
  const View = VIEWS[section];
  return <View />;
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
