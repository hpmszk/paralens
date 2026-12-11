import "server-only";
import type {
  CampaignGroup,
  CohortResponse,
  Overview,
  PlatformResponse,
  ProgramView,
  RunDetail,
  RunSummary,
} from "./types";

const BASE = process.env.INCENTIVES_API_URL ?? "http://127.0.0.1:8090";
/** Service bearer the API requires on `/api/*` in production. Server-side only. */
const SERVICE_KEY = process.env.INCENTIVES_API_KEY;

/** Raised when the API is unreachable, so pages can say so instead of blanking. */
export class ApiUnavailable extends Error {
  constructor(
    readonly detail: string,
    /** The API answered 404: the thing does not exist *for this caller*. */
    readonly notFound = false,
  ) {
    super(detail);
    this.name = "ApiUnavailable";
  }
}

/**
 * A program's credentials. With them the API narrows every route to that
 * program's opportunities, so a page holding them cannot reach another
 * program's runs whatever it asks for.
 */
export interface ProgramCredentials {
  slug: string;
  key: string;
}

function headers(credentials?: ProgramCredentials): HeadersInit {
  const out: Record<string, string> = { accept: "application/json" };
  if (SERVICE_KEY) out.authorization = `Bearer ${SERVICE_KEY}`;
  if (credentials) {
    out["x-program"] = credentials.slug;
    out["x-share-key"] = credentials.key;
  }
  return out;
}

function client(credentials?: ProgramCredentials) {
  async function get<T>(path: string): Promise<T> {
    let response: Response;
    try {
      response = await fetch(`${BASE}${path}`, {
        // Runs are written by the CLI while this app is up, and the API already
        // caches its listing. Caching again here would only add a second layer
        // of staleness on top of that one.
        cache: "no-store",
        headers: headers(credentials),
      });
    } catch (error) {
      throw new ApiUnavailable(
        `cannot reach the incentives API at ${BASE} — ${(error as Error).message}`,
      );
    }
    if (response.status === 404) {
      throw new ApiUnavailable(`not found: ${path}`, true);
    }
    if (!response.ok) {
      throw new ApiUnavailable(`${path} returned ${response.status}`);
    }
    return (await response.json()) as T;
  }

  return {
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
      get<CohortResponse>(`/api/campaigns/${encodeURIComponent(campaignId)}/cohorts`),
    /** Every campaign's cohort availability in one request. */
    allCohorts: () => get<Record<string, CohortResponse>>("/api/cohorts"),
    program: (slug: string) => get<ProgramView>(`/api/programs/${encodeURIComponent(slug)}`),
    /** A platform program's view. 404 for a sponsor program, as for a wrong key. */
    platform: (slug: string) =>
      get<PlatformResponse>(`/api/programs/${encodeURIComponent(slug)}/platform`),
  };
}

/** The operator's client: every run. Only the gated explorer uses it. */
export const api = client();

/** A client narrowed, by the API, to one program. */
export const programApi = (credentials: ProgramCredentials) => client(credentials);

export { BASE as API_BASE };
