"use client";

import { useCallback, useEffect, useState } from "react";

export type AccessState = {
  email: string | null;
  status: string | null;
  isLoading: boolean;
  approved: boolean;
  refresh: () => void;
};

/** Reads beta access from `/api/waitlist/status` (email cookie + DB status). */
export function useAccess(): AccessState {
  const [state, setState] = useState<{
    email: string | null;
    status: string | null;
    isLoading: boolean;
    approved: boolean;
  }>({ email: null, status: null, isLoading: true, approved: false });

  const refresh = useCallback(() => {
    let cancelled = false;
    setState((s) => ({ ...s, isLoading: true }));
    fetch("/api/waitlist/status", { cache: "no-store" })
      .then((r) => r.json())
      .then((data) => {
        if (cancelled) return;
        setState({
          email: data.email ?? null,
          status: data.status ?? null,
          approved: Boolean(data.approved),
          isLoading: false,
        });
      })
      .catch(() => {
        if (cancelled) return;
        setState({ email: null, status: null, approved: false, isLoading: false });
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    const cleanup = refresh();
    return cleanup;
  }, [refresh]);

  return { ...state, refresh };
}
