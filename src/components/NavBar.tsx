interface NavBarProps {
  onOpenWaitlist: () => void;
}

export function NavBar({ onOpenWaitlist }: NavBarProps) {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between px-8 py-5 text-foreground">
      <div className="flex items-center">
        <img
          src="/paralens-logo.jpg"
          alt="Paralens"
          className="h-9 w-auto max-w-[min(44vw,9rem)] object-contain object-left"
        />
      </div>

      <div className="flex items-center gap-3">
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
        <button
          type="button"
          onClick={onOpenWaitlist}
          className="btn-ghost-outline"
        >
          Join Waitlist
        </button>
      </div>
    </nav>
  );
}
