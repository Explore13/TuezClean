import { FullDiskAccessView } from "../views/FullDiskAccessView";
import { HomeView } from "../views/HomeView";
import { useFullDiskAccess } from "./useFullDiskAccess";

export function App() {
  const { state, recheck } = useFullDiskAccess();

  return (
    <div className="flex h-full flex-col">
      {/* Window drag area under the macOS traffic lights (title bar is overlaid). */}
      <div data-tauri-drag-region className="h-7 shrink-0" />
      <div className="min-h-0 flex-1">
        {state.phase === "loading" ? (
          <p className="p-8 text-muted" role="status">
            Checking permissions…
          </p>
        ) : state.status === "granted" ? (
          <HomeView />
        ) : (
          <FullDiskAccessView status={state.status} onRecheck={recheck} />
        )}
      </div>
    </div>
  );
}
