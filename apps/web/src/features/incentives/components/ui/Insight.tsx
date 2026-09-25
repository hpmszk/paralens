import Link from "next/link";

/**
 * One finding, stated as a claim with the evidence under it.
 *
 * The structure is deliberate and matches how the product argues: a named
 * dimension, a claim carrying its own number, the measurement it rests on, and
 * a way into the underlying rows. It is not a recommendation engine — nothing
 * here tells a sponsor what to do, only what was observed.
 */
export function Insight({
  kind,
  claim,
  evidence,
  href,
  linkLabel = "Inspect the data",
}: {
  kind: string;
  claim: React.ReactNode;
  evidence?: React.ReactNode;
  href?: string;
  linkLabel?: string;
}) {
  return (
    <div className="insight">
      <div className="insight-kind">{kind}</div>
      <div>
        <p className="insight-claim">{claim}</p>
        {evidence && <p className="insight-evidence">{evidence}</p>}
        {href && (
          <Link href={href} className="insight-link">
            {linkLabel} →
          </Link>
        )}
      </div>
    </div>
  );
}

export function InsightList({ children }: { children: React.ReactNode }) {
  return <div>{children}</div>;
}

/** A number inside an insight sentence. Tabular so claims align down the list. */
export function N({ children }: { children: React.ReactNode }) {
  return <span className="n">{children}</span>;
}
