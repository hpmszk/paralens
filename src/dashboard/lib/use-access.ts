"use client";

import { useCallback, useEffect, useState } from "react";

export type AccessState = {
  signedIn: boolean;
  email: string | null;
  status: string | null; // "pending" | "approved" | "rejected" | null
  isLoading: boolean;
  approved: boolean;
  refresh: () => void;
};

/** Fetches the current user's auth + waitlist status from `/api/waitlist/status`. */
export function useAccess(): AccessState {
  const [state, setState] = useState<{
    signedIn: boolean;
    email: string | null;
    status: string | null;
    isLoading: boolean;
  }>({ signedIn: false, email: null, status: null, isLoading: true });

  const refresh = useCallback(() => {
    let cancelled = false;
    setState((s) => ({ ...s, isLoading: true }));
    fetch("/api/waitlist/status", { cache: "no-store" })
      .then((r) => r.json())
      .then((data) => {
        if (cancelled) return;
        setState({
          signedIn: Boolean(data.signedIn),
          email: data.email ?? null,
          status: data.status ?? null,
          isLoading: false,
        });
      })
      .catch(() => {
        if (cancelled) return;
        setState({
          signedIn: false,
          email: null,
          status: null,
          isLoading: false,
        });
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const cleanup = refresh();
    return cleanup;
  }, [refresh]);

  return {
    ...state,
    approved: state.signedIn && state.status === "approved",
    refresh,
  };
}
