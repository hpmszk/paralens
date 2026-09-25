import type {
  CampaignGroup,
  CohortResponse,
  Overview,
  RunDetail,
  RunSummary,
} from "./types";

const BASE = process.env.INCENTIVES_API_URL ?? "http://127.0.0.1:8090";

/** Raised when the API is unreachable, so pages can say so instead of blanking. */
export class ApiUnavailable extends Error {
  constructor(readonly detail: string) {
    super(detail);
    this.name = "ApiUnavailable";
  }
}

async function get<T>(path: string): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      // Runs are written by the CLI while this app is up, and the API already
      // caches its listing. Caching again here would only add a second layer
      // of staleness on top of that one.
      cache: "no-store",
      headers: { accept: "application/json" },
    });
  } catch (error) {
    throw new ApiUnavailable(
      `cannot reach the incentives API at ${BASE} — ${(error as Error).message}`,
    );
  }
  if (response.status === 404) {
    throw new ApiUnavailable(`not found: ${path}`);
  }
  if (!response.ok) {
    throw new ApiUnavailable(`${path} returned ${response.status}`);
  }
  return (await response.json()) as T;
}

export const api = {
  overview: () => get<Overview>("/api/overview"),
  campaigns: () => get<CampaignGroup[]>("/api/campaigns"),
  runs: (params?: { campaign?: string; chain?: number; kind?: string }) => {
    const query = new URLSearchParams();
    if (params?.campaign) query.set("campaign", params.campaign);
    if (params?.chain !== undefined) query.set("chain", String(params.chain));
    if (params?.kind) query.set("kind", params.kind);
    const suffix = query.toString() ? `?${query}` : "";
    return get<RunSummary[]>(`/api/runs${suffix}`);
  },
  run: (runId: string) => get<RunDetail>(`/api/runs/${encodeURIComponent(runId)}`),
  cohorts: (campaignId: string) =>
    get<CohortResponse>(
      `/api/campaigns/${encodeURIComponent(campaignId)}/cohorts`,
    ),
  /** Every campaign's cohort availability in one request. */
  allCohorts: () => get<Record<string, CohortResponse>>("/api/cohorts"),
};

export { BASE as API_BASE };
