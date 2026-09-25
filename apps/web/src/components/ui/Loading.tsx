/**
 * Route-level placeholder.
 *
 * Mirrors the real page's geometry — a header, a metric band, then cards — so
 * arriving content settles into the space already held for it rather than
 * shifting the page. Pure CSS; nothing here hydrates.
 */
export function PageSkeleton({
  metrics = 4,
  cards = 2,
}: {
  metrics?: number;
  cards?: number;
}) {
  return (
    <div className="content" aria-busy="true" aria-live="polite">
      <span className="sr-only">Loading</span>
      <div className="page-header">
        <div className="skeleton" style={{ height: 11, width: 150, marginBottom: 12 }} />
        <div className="skeleton" style={{ height: 30, width: 380, marginBottom: 10 }} />
        <div className="skeleton" style={{ height: 13, width: 560 }} />
      </div>

      <div className="metric-group">
        {Array.from({ length: metrics }, (_, index) => (
          <div className="metric" key={index}>
            <div className="skeleton" style={{ height: 9, width: 84 }} />
            <div className="skeleton" style={{ height: 26, width: 118, margin: "6px 0 5px" }} />
            <div className="skeleton" style={{ height: 10, width: 148 }} />
          </div>
        ))}
      </div>

      <div className="section">
        <div className="section-head">
          <div className="skeleton" style={{ height: 18, width: 190 }} />
        </div>
        <div className="grid-2">
          {Array.from({ length: cards }, (_, index) => (
            <div className="card" key={index}>
              <div className="card-head">
                <div style={{ width: "100%" }}>
                  <div className="skeleton" style={{ height: 15, width: 200, marginBottom: 7 }} />
                  <div className="skeleton" style={{ height: 10, width: 260 }} />
                </div>
              </div>
              <div className="card-body">
                <div className="skeleton" style={{ height: 150, width: "100%" }} />
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
