"use client";

import { useEffect, useState } from "react";
import { getClientParalensApiBaseUrl } from "@/lib/paralens-api";
import type { ApiError, TxReport } from "@/dashboard/lib/types/tx-report";

export type AnalyzeState = {
  data?: TxReport;
  error?: string;
  status?: number;
  isLoading: boolean;
};

type InternalAnalyzeState = AnalyzeState & {
  key: string;
};

export async function analyzeTransaction(txHash: string, chain = "ethereum", signal?: AbortSignal): Promise<TxReport> {
  const response = await fetch(`${getClientParalensApiBaseUrl()}/analyze`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ chain, tx_hash: txHash }),
    signal,
  });
  const payload = (await response.json()) as TxReport | ApiError;
  if (!response.ok) {
    throw Object.assign(new Error("error" in payload ? payload.error : "Unable to analyze transaction"), {
      status: response.status,
    });
  }
  return payload as TxReport;
}

export function useAnalyze(txHash: string): AnalyzeState {
  const key = txHash;
  const [state, setState] = useState<InternalAnalyzeState>({ key, isLoading: true });

  useEffect(() => {
    const controller = new AbortController();

    async function run() {
      try {
        const data = await analyzeTransaction(txHash, "ethereum", controller.signal);
        setState({ key, data, isLoading: false });
      } catch (error) {
        if (controller.signal.aborted) return;
        const err = error as Error & { status?: number };
        setState({ key, error: err.message, status: err.status, isLoading: false });
      }
    }

    run();
    return () => controller.abort();
  }, [txHash, key]);

  return state.key === key ? state : { isLoading: true };
}

