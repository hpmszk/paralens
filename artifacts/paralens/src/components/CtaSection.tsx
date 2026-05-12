import { Button } from "@/components/ui/button";

interface CtaSectionProps {
  onOpenWaitlist: () => void;
}

export function CtaSection({ onOpenWaitlist }: CtaSectionProps) {
  return (
    <section className="w-full py-32 bg-background border-t border-border z-30 relative text-center">
      <div className="max-w-3xl mx-auto px-6">
        <h2 className="text-3xl md:text-5xl font-extralight mb-8 leading-tight">
          If your data is wrong, <br className="hidden md:block"/>
          everything built on top is wrong.
        </h2>
        <p className="text-xl text-muted-foreground mb-12">
          Paralens fixes that.
        </p>

        <div className="flex items-center justify-center gap-6">
          <Button
            size="lg"
            onClick={onOpenWaitlist}
            className="bg-primary text-primary-foreground hover:bg-primary/90 rounded-none font-bold uppercase tracking-wider text-sm px-8"
          >
            Join Waitlist
          </Button>
          <Button variant="outline" size="lg" className="border-border text-foreground hover:bg-white/5 rounded-none font-bold uppercase tracking-wider text-sm px-8">
            View Docs
          </Button>
        </div>
      </div>
    </section>
  );
}
