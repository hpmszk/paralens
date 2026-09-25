import Link from "next/link";
import { Logo } from "@/components/Logo";

const COLUMNS = [
  {
    title: "Products",
    links: [
      { href: "/txn", label: "Transaction explorer" },
      { href: "/products/incentives", label: "Incentive efficiency" },
    ],
  },
  {
    title: "Developers",
    links: [
      { href: "/docs", label: "Documentation" },
      { href: "/docs/api-reference", label: "API reference" },
    ],
  },
  {
    title: "Community",
    links: [
      { href: "https://x.com/paralensdotai", label: "X" },
      { href: "https://discord.gg/4gNRf8CqVK", label: "Discord" },
    ],
  },
] as const;

export function SiteFooter() {
  return (
    <footer className="border-t border-border">
      <div className="mx-auto grid max-w-6xl gap-10 px-6 py-16 md:grid-cols-[1.5fr_repeat(3,1fr)]">
        <div className="flex flex-col gap-4">
          <Link href="/" aria-label="Paralens home">
            <Logo size={24} />
          </Link>
          <p className="max-w-xs text-sm text-muted-foreground">
            Transaction classification and incentive measurement for EVM chains.
          </p>
        </div>
        {COLUMNS.map((column) => (
          <div key={column.title} className="flex flex-col gap-3">
            <p className="text-sm font-medium text-foreground">{column.title}</p>
            {column.links.map((link) => {
              const external = link.href.startsWith("http");
              return (
                <a
                  key={link.href}
                  href={link.href}
                  className="text-sm text-muted-foreground transition-colors hover:text-foreground"
                  {...(external ? { target: "_blank", rel: "noopener noreferrer" } : {})}
                >
                  {link.label}
                </a>
              );
            })}
          </div>
        ))}
      </div>
      <div className="mx-auto max-w-6xl border-t border-border px-6 py-6 text-sm text-text-tertiary">
        © {new Date().getFullYear()} Paralens
      </div>
    </footer>
  );
}
