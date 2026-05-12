import { Button } from "@/components/ui/button";
import logoUrl from "@assets/paralens-dark_1776140618742.jpg";

interface NavBarProps {
  onOpenWaitlist: () => void;
}

export function NavBar({ onOpenWaitlist }: NavBarProps) {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between px-8 py-6 text-white">
      <div className="flex items-center gap-3">
        <img src={logoUrl} alt="Paralens Logo" className="h-6 w-6 grayscale" />
        <span className="font-semibold text-sm tracking-wide">paralens.ai</span>
      </div>

      <div className="hidden md:flex items-center gap-12 text-xs font-medium tracking-widest text-muted-foreground">
        <a href="#capabilities" className="hover:text-primary transition-colors">CAPABILITIES</a>
        <a href="#technical" className="hover:text-primary transition-colors">TECHNICAL</a>
        <a href="#api" className="hover:text-primary transition-colors">API</a>
      </div>

      <div>
        <Button
          onClick={onOpenWaitlist}
          variant="outline"
          className="bg-primary text-primary-foreground border-transparent hover:bg-primary/90 h-9 px-6 text-xs font-bold uppercase tracking-wider rounded-none"
        >
          Join Waitlist
        </Button>
      </div>
    </nav>
  );
}
