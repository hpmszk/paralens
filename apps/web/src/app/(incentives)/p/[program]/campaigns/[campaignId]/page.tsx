import { notFound } from "next/navigation";
import { ApiUnavailable } from "@/features/incentives/lib/api";
import { programAccess } from "@/features/incentives/lib/program-access";
import type { CohortResponse, RunDetail, RunSummary } from "@/features/incentives/lib/types";
import { CampaignView } from "@/features/incentives/views/CampaignView";

export const dynamic = "force-dynamic";

/** One of a program's campaigns, read through the program's own scope. */
export default async function ProgramCampaign({
  params,
}: {
  params: Promise<{ program: string; campaignId: string }>;
}) {
  const { program: slug, campaignId } = await params;
  const id = decodeURIComponent(campaignId);
  const { client, base } = await programAccess(slug);

  let runs: RunSummary[];
  let cohorts: CohortResponse;
  let run: RunDetail;
  try {
    [runs, cohorts] = await Promise.all([client.runs({ campaign: id }), client.cohorts(id)]);
    if (!runs.length) notFound();
    run = await client.run(runs[0].run_id);
  } catch (error) {
    if (error instanceof ApiUnavailable && error.notFound) notFound();
    throw error;
  }

  return (
    <CampaignView
      runs={runs}
      run={run}
      cohorts={cohorts}
      crumbs={[{ label: "Overview", href: base || "/" }]}
      audience="sponsor"
    />
  );
}
