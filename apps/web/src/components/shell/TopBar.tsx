import Link from "next/link";

export interface Crumb {
  label: string;
  href?: string;
}

/**
 * Workspace context and global controls.
 *
 * Deliberately quiet: it states where you are and what the reading covers, and
 * otherwise stays out of the way of the analysis.
 */
export function TopBar({
  crumbs,
  right,
}: {
  crumbs: Crumb[];
  right?: React.ReactNode;
}) {
  return (
    <header className="topbar">
      <div className="topbar-context">
        {crumbs.map((crumb, index) => (
          <span key={`${crumb.label}-${index}`} style={{ display: "contents" }}>
            {index > 0 && (
              <span className="topbar-sep" aria-hidden>
                /
              </span>
            )}
            {crumb.href ? (
              <Link
                href={crumb.href}
                style={{
                  color: index === crumbs.length - 1 ? "var(--text)" : "var(--text-2)",
                }}
              >
                {crumb.label}
              </Link>
            ) : (
              <span
                style={{
                  color: index === crumbs.length - 1 ? "var(--text)" : "var(--text-2)",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                  whiteSpace: "nowrap",
                }}
              >
                {crumb.label}
              </span>
            )}
          </span>
        ))}
      </div>
      {right && <div className="topbar-right">{right}</div>}
    </header>
  );
}
