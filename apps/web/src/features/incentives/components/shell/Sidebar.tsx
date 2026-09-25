"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { Logo } from "@/components/Logo";

/**
 * Primary navigation.
 *
 * Ordered by the question a sponsor asks, not by data model: where did the
 * money go, which campaigns, what kind of capital, who held it, did it stay.
 */
const NAV = [
  { href: "/incentives", label: "Overview", icon: "grid" },
  { href: "/incentives/campaigns", label: "Campaigns", icon: "list" },
  { href: "/incentives/capital", label: "Capital", icon: "layers" },
  { href: "/incentives/recipients", label: "Recipients", icon: "users" },
  { href: "/incentives/cohorts", label: "Persistence", icon: "trend" },
] as const;

function Icon({ name }: { name: string }) {
  const common = {
    width: 14,
    height: 14,
    viewBox: "0 0 16 16",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.4,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
    "aria-hidden": true,
  };
  switch (name) {
    case "grid":
      return (
        <svg {...common}>
          <rect x="2" y="2" width="5" height="5" rx="1" />
          <rect x="9" y="2" width="5" height="5" rx="1" />
          <rect x="2" y="9" width="5" height="5" rx="1" />
          <rect x="9" y="9" width="5" height="5" rx="1" />
        </svg>
      );
    case "list":
      return (
        <svg {...common}>
          <path d="M5.5 4h8M5.5 8h8M5.5 12h8M2.5 4h.01M2.5 8h.01M2.5 12h.01" />
        </svg>
      );
    case "layers":
      return (
        <svg {...common}>
          <path d="M8 2 2 5l6 3 6-3-6-3Z" />
          <path d="M2 11l6 3 6-3" />
          <path d="M2 8l6 3 6-3" />
        </svg>
      );
    case "users":
      return (
        <svg {...common}>
          <circle cx="6" cy="6" r="2.4" />
          <path d="M2 13.2c0-2.1 1.8-3.4 4-3.4s4 1.3 4 3.4" />
          <path d="M11 4.2a2.2 2.2 0 0 1 0 4.1M12.2 13.2c0-1.5-.7-2.5-1.7-3" />
        </svg>
      );
    case "trend":
      return (
        <svg {...common}>
          <path d="M2 11.5 6 7l3 2.6L14 4" />
          <path d="M10.5 4H14v3.5" />
        </svg>
      );
    default:
      return null;
  }
}

export function Sidebar() {
  const pathname = usePathname();

  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <span className="brand">
          <Link href="/" aria-label="paralens.ai">
            <Logo />
          </Link>
          <span className="brand-slash" aria-hidden>
            /
          </span>
          <Link href="/incentives" className="brand-place">
            Incentives
          </Link>
        </span>
      </div>

      <nav className="sidebar-nav" aria-label="Primary">
        <div className="nav-section">Analysis</div>
        {NAV.map((item) => {
          const active =
            item.href === "/incentives"
              ? pathname === "/incentives"
              : pathname.startsWith(item.href);
          return (
            <Link
              key={item.href}
              href={item.href}
              className="nav-item"
              aria-current={active ? "page" : undefined}
            >
              <Icon name={item.icon} />
              {item.label}
            </Link>
          );
        })}
      </nav>

      <div className="sidebar-foot">
        Measured from chain state at pinned blocks. Every figure re-derives from
        its inputs.
      </div>
    </aside>
  );
}
