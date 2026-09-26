import Link from "next/link";

/* The original paralens.ai navbar (Paralens-frontend), linking the product. */
const ITEMS = [
  // Products lists the one product, so a phone shows only the product itself.
  { href: "/products", label: "Products", phone: false },
  { href: "/products/incentives", label: "Incentive efficiency", phone: true },
] as const;

/** Below `sm` only: a narrower button so it fits beside the logo on a phone. */
const COMPACT = "min-w-0 px-3 sm:min-w-[8.75rem] sm:px-6";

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

      <div className="flex items-center gap-2 sm:gap-3">
        {ITEMS.map((item) => (
          <Link
            key={item.href}
            href={item.href}
            className={`btn-ghost-outline ${COMPACT} ${item.phone ? "" : "hidden sm:inline-flex"}`}
          >
            {item.label}
          </Link>
        ))}
      </div>
    </nav>
  );
}
