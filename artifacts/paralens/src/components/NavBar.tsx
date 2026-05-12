import { Button } from "@/components/ui/button";
import logoUrl from "@assets/paralens-dark_1776140618742.jpg";

interface NavBarProps {
  onOpenWaitlist: () => void;
}

export function NavBar({ onOpenWaitlist }: NavBarProps) {
  return (
    <nav className="fixed top-0 left-0 right-0 z-50 flex items-center justify-between px-8 py-5 text-white">
      <div className="flex items-center">
        <img src={logoUrl} alt="Paralens" className="h-9 w-9 grayscale" />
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
