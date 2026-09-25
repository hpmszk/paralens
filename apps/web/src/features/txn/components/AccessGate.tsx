"use client";

import { FormEvent, ReactNode, useState } from "react";
import { Loader2, Lock } from "lucide-react";
import { Topbar } from "@/features/txn/components/shell/Topbar";
import { useAccess } from "@/features/txn/lib/use-access";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/**
 * Simple beta gate: join with email → admin approves in Supabase → same email unlocks access.
 */
export function AccessGate({ children }: { children: ReactNode }) {
  const access = useAccess();

  if (access.isLoading) {
    return (
      <Shell>
        <div className="card flex items-center justify-center gap-3 p-10 text-sm text-pl-muted">
          <Loader2 className="animate-spin" size={16} /> Checking access…
        </div>
      </Shell>
    );
  }

  if (access.approved) return <>{children}</>;

  return (
    <Shell>
      <BetaGate
        initialEmail={access.email ?? ""}
        status={access.status}
        onComplete={access.refresh}
      />
    </Shell>
  );
}

function Shell({ children }: { children: ReactNode }) {
  return (
    <div className="pl-dashboard">
      <Topbar />
      <main className="mx-auto flex max-w-lg flex-col px-5 py-20">{children}</main>
    </div>
  );
}

function BetaGate({
  initialEmail,
  status,
  onComplete,
}: {
  initialEmail: string;
  status: string | null;
  onComplete: () => void;
}) {
  const [email, setEmail] = useState(initialEmail);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "err"; text: string } | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const value = email.trim().toLowerCase();
    if (!EMAIL_RE.test(value)) {
      setMessage({ kind: "err", text: "Enter a valid email address." });
      return;
    }
    setBusy(true);
    setMessage(null);
    try {
      const res = await fetch("/api/waitlist", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: value }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(data.error ?? "Request failed");

      if (data.status === "approved") {
        // Refresh cookie-backed status so AccessGate unlocks the dashboard.
        onComplete();
        return;
      }

      if (data.status === "rejected") {
        setMessage({ kind: "err", text: "This email is not approved for the beta." });
        return;
      }

      setMessage({
        kind: "ok",
        text: "Waitlist requested. We'll email you when access is approved — then Continue with the same address.",
      });
    } catch (err) {
      setMessage({ kind: "err", text: (err as Error).message });
    } finally {
      setBusy(false);
    }
  }

  async function signOut() {
    await fetch("/api/waitlist/signout", { method: "POST" });
    setEmail("");
    setMessage(null);
    onComplete();
  }

  const pending = status === "pending";

  return (
    <div className="card p-8">
      <div className="flex items-center gap-3">
        <Lock className="text-pl-lime" size={18} />
        <h1 className="text-xl font-semibold text-white">Beta access</h1>
      </div>
      <p className="mt-3 text-sm leading-6 text-pl-muted">
        Enter your email to join the waitlist. After we approve you, use the same email
        and click Continue — no password or sign-in link needed.
      </p>

      <form onSubmit={submit} className="mt-6 flex flex-col gap-3">
        <input
          type="email"
          aria-label="Email address"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder="you@example.com"
          className="min-h-12 bg-white/[0.04] px-4 font-mono text-sm text-white outline-none ring-1 ring-transparent transition placeholder:text-white/25 focus:ring-pl-lime/50"
        />
        <button
          type="submit"
          disabled={busy}
          className="inline-flex min-h-12 items-center justify-center gap-2 bg-white px-5 text-sm font-semibold text-black transition hover:bg-pl-lime disabled:opacity-50"
        >
          {busy && <Loader2 className="animate-spin" size={15} />}
          Continue
        </button>
      </form>

      {pending && !message && (
        <p className="mt-4 text-sm text-pl-muted">
          Waitlist requested for <span className="text-white">{initialEmail}</span>.
          Access opens here once that email is approved.
        </p>
      )}

      {message && (
        <p
          className={`mt-4 text-sm ${message.kind === "ok" ? "text-pl-lime" : "text-pl-danger"}`}
        >
          {message.text}
        </p>
      )}

      {initialEmail && (
        <button
          type="button"
          onClick={signOut}
          className="mt-6 text-xs text-pl-muted underline decoration-white/15 underline-offset-4 transition hover:text-white"
        >
          Use a different email
        </button>
      )}
    </div>
  );
}
