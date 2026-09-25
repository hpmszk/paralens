import Link from "next/link";
import { Logo } from "@/components/Logo";

const LINKS = [
  { href: "/#products", label: "Products" },
  { href: "/products/incentives", label: "Incentive efficiency" },
  { href: "/txn", label: "Transaction explorer" },
  { href: "/docs", label: "Docs" },
] as const;

const NAV_LINK =
  "rounded-md px-3 py-2 text-sm text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground";

export function NavBar() {
  return (
    <header className="fixed inset-x-0 top-0 z-50 border-b border-border bg-background/80 backdrop-blur-md backdrop-saturate-150">
      <nav className="mx-auto flex h-16 max-w-6xl items-center gap-8 px-6">
        <Link href="/" aria-label="Paralens home" className="shrink-0">
          <Logo size={24} />
        </Link>

        <div className="hidden items-center gap-1 md:flex">
          {LINKS.map((link) =>
            // /docs is Mintlify behind a rewrite, not a Next page: a plain
            // anchor, so the router does not prefetch another site's bundle.
            link.href.startsWith("/docs") ? (
              <a key={link.href} href={link.href} className={NAV_LINK}>
                {link.label}
              </a>
            ) : (
              <Link key={link.href} href={link.href} className={NAV_LINK}>
                {link.label}
              </Link>
            ),
          )}
        </div>

        <div className="ml-auto flex items-center gap-2">
          <a href="/docs" className="btn btn-secondary btn-sm md:hidden">
            Docs
          </a>
          <Link href="/txn" className="btn btn-primary btn-sm">
            Try it
          </Link>
        </div>
      </nav>
    </header>
  );
}
