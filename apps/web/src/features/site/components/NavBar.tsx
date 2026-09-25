import Link from "next/link";

export function NavBar() {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between px-8 py-5 text-foreground">
      <Link href="/" className="flex items-center" aria-label="Paralens home">
        <img
          src="/paralens-logo.jpg"
          alt="Paralens"
          className="h-9 w-auto max-w-[min(44vw,9rem)] object-contain object-left"
        />
      </Link>

      <div className="flex items-center gap-3">
        <Link href="/#products" className="btn-ghost-outline hidden sm:inline-flex">
          Products
        </Link>
        <a
          href="/txn"
          className="btn-ghost-outline"
          aria-label="Open ParaLens transaction dashboard"
        >
          Try It
        </a>
        <a
          href="/docs"
          className="btn-ghost-outline"
          aria-label="Open ParaLens API documentation"
        >
          API Docs
        </a>
      </div>
    </nav>
  );
}
