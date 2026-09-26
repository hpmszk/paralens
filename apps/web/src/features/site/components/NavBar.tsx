import Link from "next/link";

/*
 * The original paralens.ai navbar (Paralens-frontend), with the product links.
 * `/docs` is Mintlify behind a rewrite, so it stays a plain anchor: a
 * `next/link` would make the router prefetch another site's bundle.
 */
const ITEMS = [
  { href: "/products", label: "Products", wide: true },
  { href: "/products/incentives", label: "Incentive efficiency", wide: true },
  { href: "/txn", label: "Transaction explorer", wide: false },
] as const;

/** Below `sm` only: narrower buttons so two fit beside the logo on a phone. */
const COMPACT = "min-w-0 px-4 sm:min-w-[8.75rem] sm:px-6";

export function NavBar() {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between gap-3 px-5 py-5 text-foreground sm:px-8">
      <Link href="/" className="flex items-center" aria-label="Paralens home">
        <img
          src="/paralens-logo.jpg"
          alt="Paralens"
          className="h-9 w-auto max-w-[min(44vw,9rem)] object-contain object-left"
        />
      </Link>

      <div className="flex items-center gap-3">
        {ITEMS.map((item) => (
          <Link
            key={item.href}
            href={item.href}
            // Four buttons do not fit a phone; the two product pages are
            // still reachable from Products.
            className={item.wide ? "btn-ghost-outline hidden md:inline-flex" : `btn-ghost-outline ${COMPACT}`}
          >
            {item.label}
          </Link>
        ))}
        <a
          href="/docs"
          className={`btn-ghost-outline ${COMPACT}`}
          aria-label="Open ParaLens API documentation"
        >
          Docs
        </a>
      </div>
    </nav>
  );
}
