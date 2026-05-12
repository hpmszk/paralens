import { useState } from "react";
import { useJoinWaitlist } from "@workspace/api-client-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

interface WaitlistModalProps {
  open: boolean;
  onClose: () => void;
}

export function WaitlistModal({ open, onClose }: WaitlistModalProps) {
  const [email, setEmail] = useState("");
  const [done, setDone] = useState(false);
  const [serverError, setServerError] = useState("");

  const mutation = useJoinWaitlist({
    mutation: {
      onSuccess: () => {
        setDone(true);
        setServerError("");
      },
      onError: (err) => {
        const msg =
          (err as { data?: { error?: string } })?.data?.error ??
          "Something went wrong. Please try again.";
        setServerError(msg);
      },
    },
  });

  if (!open) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    setServerError("");
    mutation.mutate({ data: { email } });
  };

  const handleBackdrop = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.target === e.currentTarget) onClose();
  };

  return (
    <div
      className="fixed inset-0 z-[200] flex items-center justify-center bg-black/80 backdrop-blur-sm"
      onClick={handleBackdrop}
    >
      <div className="relative w-full max-w-md border border-border bg-background p-10">
        <button
          onClick={onClose}
          className="absolute top-5 right-6 text-muted-foreground hover:text-primary text-xl leading-none transition-colors"
          aria-label="Close"
        >
          ×
        </button>

        {done ? (
          <div className="text-center py-6">
            <p className="text-xs font-mono tracking-widest text-muted-foreground uppercase mb-4">
              You're on the list.
            </p>
            <h2 className="text-2xl font-extralight text-primary mb-4">
              We'll be in touch.
            </h2>
            <p className="text-sm text-muted-foreground">
              Early access to Paralens is limited. You'll hear from us when your spot opens.
            </p>
            <Button
              onClick={onClose}
              className="mt-8 rounded-none bg-primary text-primary-foreground hover:bg-primary/90 uppercase tracking-wider text-xs font-bold px-8"
            >
              Done
            </Button>
          </div>
        ) : (
          <>
            <p className="text-xs font-mono tracking-widest text-muted-foreground uppercase mb-6">
              Early access
            </p>
            <h2 className="text-2xl font-extralight text-primary mb-2">
              Join the waitlist.
            </h2>
            <p className="text-sm text-muted-foreground mb-8">
              Paralens is in private access. Leave your email and we'll reach out when your spot is ready.
            </p>

            <form onSubmit={handleSubmit} className="space-y-4">
              <Input
                type="email"
                required
                placeholder="your@email.com"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                className="rounded-none border-border bg-transparent text-primary placeholder:text-muted-foreground focus-visible:ring-0 focus-visible:border-primary h-11"
              />

              {serverError && (
                <p className="text-xs text-red-400 font-mono">{serverError}</p>
              )}

              <Button
                type="submit"
                disabled={mutation.isPending}
                className="w-full rounded-none bg-primary text-primary-foreground hover:bg-primary/90 uppercase tracking-wider text-xs font-bold h-11"
              >
                {mutation.isPending ? "Submitting..." : "Request Access"}
              </Button>
            </form>
          </>
        )}
      </div>
    </div>
  );
}
