"use client";

import { useState } from "react";

type State = "idle" | "sending" | "sent" | "error";

/**
 * Ask for a program's report. Recorded on the existing waitlist with a note, so
 * requests land where access requests already do.
 */
export function ReportRequestForm() {
  const [state, setState] = useState<State>("idle");
  const [message, setMessage] = useState("");

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const email = String(form.get("email") ?? "").trim();
    const program = String(form.get("program") ?? "").trim();
    setState("sending");
    try {
      const response = await fetch("/api/waitlist", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          email,
          note: `incentive report request: ${program || "(unspecified)"}`,
        }),
      });
      const body = (await response.json().catch(() => ({}))) as { error?: string };
      if (!response.ok) throw new Error(body.error ?? "Could not send the request.");
      setState("sent");
    } catch (error) {
      setMessage((error as Error).message);
      setState("error");
    }
  }

  if (state === "sent") {
    return (
      <p className="text-muted-foreground">
        Received. We will reply from a paralens.ai address with your program&rsquo;s report link.
      </p>
    );
  }

  return (
    <form onSubmit={submit} className="flex flex-col sm:flex-row gap-3 w-full max-w-2xl">
      <label className="sr-only" htmlFor="request-email">
        Work email
      </label>
      <input
        id="request-email"
        name="email"
        type="email"
        required
        placeholder="Work email"
        className="input-brand border px-4 flex-1"
      />
      <label className="sr-only" htmlFor="request-program">
        Protocol or program
      </label>
      <input
        id="request-program"
        name="program"
        placeholder="Protocol or program"
        className="input-brand border px-4 flex-1"
      />
      <button
        type="submit"
        className="btn-ghost-outline h-11"
        disabled={state === "sending"}
      >
        {state === "sending" ? "Sending…" : "Request a report"}
      </button>
      {state === "error" && (
        <p role="alert" className="text-sm text-muted-foreground sm:basis-full">
          {message}
        </p>
      )}
    </form>
  );
}
