/**
 * A chart's frame.
 *
 * `question` is required rather than optional: a visualization that cannot name
 * the question it answers does not belong in this product, and forcing the
 * caller to supply one is the cheapest place to enforce that.
 */
export function ChartCard({
  title,
  question,
  action,
  footer,
  children,
}: {
  title: string;
  question: string;
  action?: React.ReactNode;
  footer?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="card">
      <div className="card-head">
        <div>
          <h3 className="card-title">{title}</h3>
          <p className="card-question">{question}</p>
        </div>
        {action}
      </div>
      <div className="card-body">{children}</div>
      {footer && <div className="card-foot">{footer}</div>}
    </section>
  );
}

export function EmptyState({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div className="empty">
      <p className="empty-title">{title}</p>
      {children}
    </div>
  );
}

export function Note({ children }: { children: React.ReactNode }) {
  return <p className="note">{children}</p>;
}

export function Chip({
  children,
  tone,
  title,
}: {
  children: React.ReactNode;
  tone?: "ok" | "warn" | "risk";
  title?: string;
}) {
  return (
    <span className="chip" data-tone={tone} title={title}>
      {tone && <span className="dot" aria-hidden />}
      {children}
    </span>
  );
}

export function PageHeader({
  eyebrow,
  title,
  sub,
  right,
}: {
  eyebrow?: string;
  title: string;
  sub?: React.ReactNode;
  right?: React.ReactNode;
}) {
  return (
    <div
      className="page-header"
      style={{ display: "flex", gap: 16, alignItems: "flex-start", flexWrap: "wrap" }}
    >
      <div style={{ minWidth: 0, flex: 1 }}>
        {eyebrow && <p className="eyebrow">{eyebrow}</p>}
        <h1 className="page-title">{title}</h1>
        {sub && <p className="page-sub">{sub}</p>}
      </div>
      {right}
    </div>
  );
}

export function Section({
  title,
  note,
  right,
  children,
}: {
  title: string;
  note?: React.ReactNode;
  right?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="section">
      <div className="section-head">
        <div>
          <h2 className="section-title">{title}</h2>
          {note && <p className="section-note">{note}</p>}
        </div>
        {right}
      </div>
      {children}
    </section>
  );
}
