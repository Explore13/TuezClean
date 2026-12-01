import { CLOUD_AI, type ItemExplanation } from "../lib/ipc";
import { SafetyDot } from "./SafetyDot";

export type ExplainState =
  | { status: "loading" }
  | { status: "error"; message: string }
  | { status: "done"; data: ItemExplanation };

const AI_ROWS = [
  ["what", "What it is"],
  ["risk", "If you delete it"],
  ["breaks", "Could stop working"],
  ["unaffected", "Not affected"],
  ["restore", "To get it back"],
] as const;

/**
 * What an item is and what deleting it means: TuezClean's own knowledge first,
 * then the local AI's explanation when Ask AI is on.
 */
export function ExplanationPanel({ state }: { state: ExplainState }) {
  if (state.status === "loading") {
    return (
      <p role="status" className="text-[12px] text-muted">
        Explaining… (the local AI can take a few seconds)
      </p>
    );
  }
  if (state.status === "error") {
    return (
      <p role="alert" className="text-[12px] text-keep">
        {state.message}
      </p>
    );
  }
  const { protected: protectedReason, rule, ai, aiNote } = state.data;
  return (
    <div className="space-y-2 text-[12px]" aria-label="Explanation">
      {protectedReason !== null && (
        <p className="flex items-start gap-2 text-keep">
          <SafetyDot level="keep" />
          <span>
            <strong>Protected.</strong> {protectedReason}
          </span>
        </p>
      )}
      {rule && (
        <div className="flex items-start gap-2">
          <SafetyDot level={rule.level} />
          <span>
            <strong>{rule.title}.</strong> {rule.reason}{" "}
            <span className="text-muted">To get it back: {rule.restore}</span>
          </span>
        </div>
      )}
      {ai && (
        <div className="rounded-md border border-border bg-bg p-2">
          <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
            {AI_ROWS.filter(([key]) => ai[key] !== "").map(([key, label]) => (
              <div key={key} className="contents">
                <dt className="text-muted">{label}</dt>
                <dd className="m-0">{ai[key]}</dd>
              </div>
            ))}
          </dl>
          <p className="mt-1.5 flex items-center gap-1.5 text-[11px] text-muted">
            {ai.level !== null && <SafetyDot level={ai.level} />}
            {ai.provider === "ollama"
              ? `Suggestion from ${ai.model} on this Mac`
              : `Suggestion from ${CLOUD_AI.find((c) => c.id === ai.provider)?.label ?? ai.provider} (${ai.model})`}{" "}
            (only names and sizes were shared). TuezClean’s safety rules still decide what can be
            removed.
          </p>
        </div>
      )}
      {aiNote !== null && <p className="text-muted">{aiNote}</p>}
      {protectedReason === null && rule === null && ai === null && aiNote === null && (
        <p className="text-muted">TuezClean has no specific information about this item.</p>
      )}
    </div>
  );
}
