interface NavBarProps {
  onOpenWaitlist: () => void;
}

export function NavBar({ onOpenWaitlist }: NavBarProps) {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between px-8 py-5 text-white">
      <div className="flex items-center">
        <img
          src="/paralens-logo.jpg"
          alt="Paralens"
          className="h-9 w-auto max-w-[min(44vw,9rem)] object-contain object-left"
        />
      </div>

      <div>
        <button
          type="button"
          onClick={onOpenWaitlist}
          className="h-9 px-6 text-[10px] font-light uppercase tracking-[0.2em] rounded-none border border-white/30 text-white/70 hover:border-white/70 hover:text-white transition-colors duration-200 font-sans"
        >
          Join Waitlist
        </button>
      </div>
    </nav>
  );
}
