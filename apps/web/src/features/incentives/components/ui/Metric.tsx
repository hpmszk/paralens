import type { Bound, MetricRow } from "@/features/incentives/lib/types";
import { boundLabel, boundPrefix } from "@/features/incentives/lib/format";

/**
 * A headline number with its interpretation attached.
 *
 * `context` is not a caption — it is the sentence that turns a quantity into a
 * finding. "$25.2M" is a fact; "$1 of spend sits on $2.58 of equity" is what a
 * sponsor acts on, so the component makes room for the second and never shows
 * the first alone when the second is known.
 */
export function Metric({
  label,
  value,
  bound,
  context,
  lead = false,
  muted = false,
  hint,
}: {
  label: string;
  value: React.ReactNode;
  bound?: Bound;
  context?: React.ReactNode;
  lead?: boolean;
  muted?: boolean;
  hint?: string;
}) {
  const prefix = bound ? boundPrefix(bound) : "";
  return (
    <div className="metric">
      <div className="metric-label" title={hint}>
        {label}
      </div>
      <div
        className="metric-value"
        data-lead={lead}
        data-muted={muted}
        title={bound ? boundLabel(bound) : undefined}
      >
        {prefix && <span className="bound-mark">{prefix}</span>}
        {value}
      </div>
      {context && <div className="metric-context">{context}</div>}
    </div>
  );
}

/** A metric rendered straight from a `MetricRow`, bound included by construction. */
export function MetricFromRow({
  label,
  row,
  format,
  context,
  lead,
  withheldNote,
}: {
  label: string;
  row: MetricRow | undefined;
  format: (value: string) => string;
  context?: React.ReactNode;
  lead?: boolean;
  withheldNote: string;
}) {
  if (!row) {
    return (
      <Metric
        label={label}
        value="Withheld"
        muted
        context={withheldNote}
        hint="No figure was published for this campaign."
      />
    );
  }
  return (
    <Metric
      label={label}
      value={format(row.value)}
      bound={row.bound}
      context={context}
      lead={lead}
    />
  );
}

export function MetricGroup({ children }: { children: React.ReactNode }) {
  return <div className="metric-group">{children}</div>;
}
