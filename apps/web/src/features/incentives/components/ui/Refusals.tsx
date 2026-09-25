import type { Refusal } from "@/features/incentives/lib/types";
import { refusalCopy, shortAddress } from "@/features/incentives/lib/format";

function subjectLabel(refusal: Refusal): string | null {
  const subject = refusal.subject;
  if (!subject) return null;
  switch (subject.kind) {
    case "campaign":
      return "Whole campaign";
    case "recipient":
      return `Recipient ${shortAddress(subject.address)}`;
    case "asset":
      return `Asset ${shortAddress(subject.address)}`;
    case "chain":
      return `Chain ${subject.chain_id}`;
    default:
      return null;
  }
}

/**
 * Withheld figures, rendered as findings rather than as errors.
 *
 * A refusal is a coexisting output, not a failure: it says this particular
 * number has no sound basis and why. Each one gives the plain reading and then
 * the engine's own detail verbatim, so nothing is lost in the translation.
 */
export function Refusals({
  refusals,
  showDetails = true,
}: {
  refusals: Refusal[];
  /** The engine's own detail strings. Operator-facing; off in sponsor reports. */
  showDetails?: boolean;
}) {
  if (!refusals.length) {
    return (
      <p style={{ fontSize: 12.5, color: "var(--text-3)", margin: 0 }}>
        Nothing was withheld.
      </p>
    );
  }
  return (
    <div style={{ display: "grid", gap: 14 }}>
      {refusals.map((refusal, index) => {
        const copy = refusalCopy(refusal.reason);
        const subject = subjectLabel(refusal);
        return (
          <div
            key={`${refusal.reason}-${index}`}
            style={{
              borderLeft: "2px solid var(--border-strong)",
              paddingLeft: 12,
            }}
          >
            <p style={{ fontSize: 12.5, fontWeight: 600, margin: "0 0 3px" }}>
              {copy.title}
            </p>
            <p
              style={{
                fontSize: 12,
                color: "var(--text-2)",
                margin: "0 0 4px",
                lineHeight: 1.55,
                maxWidth: "76ch",
              }}
            >
              {copy.plain}
            </p>
            {showDetails && refusal.details && (
              <p
                style={{
                  fontSize: 11.5,
                  color: "var(--text-3)",
                  margin: 0,
                  lineHeight: 1.55,
                  maxWidth: "76ch",
                  fontFamily: "var(--font-mono)",
                }}
              >
                {subject ? `${subject} · ` : ""}
                {refusal.details}
              </p>
            )}
          </div>
        );
      })}
    </div>
  );
}
