"use client";

import { useEffect, useState } from "react";
import type { ProtocolIntelReport } from "@/dashboard/lib/types/protocol-intel";

export type ProtocolIntelState = {
  data?: ProtocolIntelReport;
  error?: string;
  status?: number;
  isLoading: boolean;
};

export async function fetchProtocolIntel(signal?: AbortSignal): Promise<ProtocolIntelReport> {
  const response = await fetch("/api/protocol/morpho", { signal });
  const payload = await response.json();
  if (!response.ok) {
    throw Object.assign(
      new Error(payload?.error ?? "Unable to load protocol intelligence"),
      { status: response.status },
    );
  }
  return payload as ProtocolIntelReport;
}

export function useProtocolIntel(): ProtocolIntelState {
  const [state, setState] = useState<ProtocolIntelState>({ isLoading: true });

  useEffect(() => {
    const controller = new AbortController();
    fetchProtocolIntel(controller.signal)
      .then((data) => setState({ data, isLoading: false }))
      .catch((error: Error & { status?: number }) => {
        if (controller.signal.aborted) return;
        setState({ error: error.message, status: error.status, isLoading: false });
      });
    return () => controller.abort();
  }, []);

  return state;
}
