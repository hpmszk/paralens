"use client";

import { FormEvent, ReactNode, useState } from "react";
import { Loader2, Lock, MailCheck } from "lucide-react";
import { Topbar } from "@/dashboard/components/shell/Topbar";
import { getBrowserSupabase } from "@/lib/supabase/client";
import { useAccess } from "@/dashboard/lib/use-access";

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/**
 * Wraps the transaction analyzer. Renders `children` only for signed-in,
 * waitlist-approved users; otherwise shows the sign-in / join-waitlist gate.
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

  if (access.signedIn) {
    return (
      <Shell>
        <SignedInGate
          email={access.email}
          status={access.status}
          onSignedOut={access.refresh}
        />
      </Shell>
    );
  }

  return (
    <Shell>
      <SignedOutGate />
    </Shell>
  );
}

function Shell({ children }: { children: ReactNode }) {
  return (
    <div className="pl-dashboard">
      <Topbar />
      <main className="mx-auto flex max-w-lg flex-col px-5 py-20">
        {children}
      </main>
    </div>
  );
}

function SignedOutGate() {
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState<"join" | "link" | null>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "err"; text: string } | null>(
    null,
  );
  const [linkSent, setLinkSent] = useState(false);

  async function join(event: FormEvent) {
    event.preventDefault();
    if (!EMAIL_RE.test(email.trim())) {
      setMessage({ kind: "err", text: "Enter a valid email address." });
      return;
    }
    setBusy("join");
    setMessage(null);
    try {
      const res = await fetch("/api/waitlist", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ email: email.trim() }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error ?? "Request failed");
      setMessage({
        kind: "ok",
        text:
          data.status === "approved"
            ? "You're approved! Use \"Email me a sign-in link\" to log in."
            : "You're on the waitlist. We'll email you when you're approved.",
      });
    } catch (err) {
      setMessage({ kind: "err", text: (err as Error).message });
    } finally {
      setBusy(null);
    }
  }

  async function sendLink() {
    if (!EMAIL_RE.test(email.trim())) {
      setMessage({ kind: "err", text: "Enter a valid email address." });
      return;
    }
    setBusy("link");
    setMessage(null);
    try {
      const supabase = getBrowserSupabase();
      const { error } = await supabase.auth.signInWithOtp({
        email: email.trim(),
        options: {
          emailRedirectTo: `${window.location.origin}/auth/callback?next=/txn`,
        },
      });
      if (error) throw error;
      setLinkSent(true);
    } catch (err) {
      setMessage({ kind: "err", text: (err as Error).message });
    } finally {
      setBusy(null);
    }
  }

  if (linkSent) {
    return (
      <div className="card p-8 text-center">
        <MailCheck className="mx-auto text-pl-lime" />
        <h1 className="mt-5 text-2xl font-semibold text-white">Check your email</h1>
        <p className="mt-3 text-sm leading-6 text-pl-muted">
          We sent a sign-in link to <span className="text-white">{email}</span>.
          Open it on this device to continue.
        </p>
      </div>
    );
  }

  return (
    <div className="card p-8">
      <div className="flex items-center gap-3">
        <Lock className="text-pl-lime" size={18} />
        <h1 className="text-xl font-semibold text-white">Beta access</h1>
      </div>
      <p className="mt-3 text-sm leading-6 text-pl-muted">
        ParaLens is in private beta. Join the waitlist, and once approved, sign in
        with a one-time email link to run the analyzer.
      </p>

      <form onSubmit={join} className="mt-6 flex flex-col gap-3">
        <input
          type="email"
          aria-label="Email address"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder="you@example.com"
          className="min-h-12 bg-white/[0.04] px-4 font-mono text-sm text-white outline-none ring-1 ring-transparent transition placeholder:text-white/25 focus:ring-pl-lime/50"
        />
        <div className="flex flex-col gap-2 sm:flex-row">
          <button
            type="submit"
            disabled={busy !== null}
            className="inline-flex min-h-12 flex-1 items-center justify-center gap-2 bg-white px-5 text-sm font-semibold text-black transition hover:bg-pl-lime disabled:opacity-50"
          >
            {busy === "join" && <Loader2 className="animate-spin" size={15} />}
            Join waitlist
          </button>
          <button
            type="button"
            onClick={sendLink}
            disabled={busy !== null}
            className="inline-flex min-h-12 flex-1 items-center justify-center gap-2 border border-white/20 px-5 text-sm font-semibold text-white transition hover:border-white/60 disabled:opacity-50"
          >
            {busy === "link" && <Loader2 className="animate-spin" size={15} />}
            Email me a sign-in link
          </button>
        </div>
      </form>

      {message && (
        <p
          className={`mt-4 text-sm ${
            message.kind === "ok" ? "text-pl-lime" : "text-pl-danger"
          }`}
        >
          {message.text}
        </p>
      )}
    </div>
  );
}

function SignedInGate({
  email,
  status,
  onSignedOut,
}: {
  email: string | null;
  status: string | null;
  onSignedOut: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const rejected = status === "rejected";

  async function signOut() {
    setBusy(true);
    try {
      await getBrowserSupabase().auth.signOut();
      onSignedOut();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="card p-8 text-center">
      <Lock className="mx-auto text-pl-lime" />
      <h1 className="mt-5 text-2xl font-semibold text-white">
        {rejected ? "Access not granted" : "You're on the waitlist"}
      </h1>
      <p className="mt-3 text-sm leading-6 text-pl-muted">
        {rejected
          ? "Your request wasn't approved for the current beta."
          : "We'll email you when your account is approved."}{" "}
        Signed in as <span className="text-white">{email}</span>.
      </p>
      <button
        onClick={signOut}
        disabled={busy}
        className="mt-6 inline-flex items-center gap-2 border border-white/20 px-5 py-3 text-sm font-semibold text-white transition hover:border-white/60 disabled:opacity-50"
      >
        {busy && <Loader2 className="animate-spin" size={15} />} Sign out
      </button>
    </div>
  );
}
