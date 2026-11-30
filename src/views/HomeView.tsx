/** Shown once Full Disk Access is granted. Replaced by the Overview in Phase 1. */
export function HomeView() {
  return (
    <main className="flex h-full items-center justify-center p-8">
      <section className="max-w-md text-center">
        <h1 className="text-lg font-semibold">DiskPilot is ready</h1>
        <p className="mt-2 text-muted">
          Full Disk Access is on. DiskPilot keeps running in the menu bar when you close this
          window.
        </p>
      </section>
    </main>
  );
}
