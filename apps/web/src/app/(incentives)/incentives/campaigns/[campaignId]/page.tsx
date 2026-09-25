import { notFound } from "next/navigation";
import { api, ApiUnavailable } from "@/features/incentives/lib/api";
import type { RunDetail, RunSummary } from "@/features/incentives/lib/types";
import { CampaignView } from "@/features/incentives/views/CampaignView";

export const dynamic = "force-dynamic";

export default async function CampaignAnalysis({
  params,
}: {
  params: Promise<{ campaignId: string }>;
}) {
  const { campaignId } = await params;
  const id = decodeURIComponent(campaignId);

  let runs: RunSummary[];
  let cohorts;
  try {
    [runs, cohorts] = await Promise.all([
      api.runs({ campaign: id }),
      api.cohorts(id),
    ]);
  } catch (error) {
    if (error instanceof ApiUnavailable) notFound();
    throw error;
  }
  if (!runs.length) notFound();

  let run: RunDetail;
  try {
    run = await api.run(runs[0].run_id);
  } catch {
    notFound();
  }

  return (
    <CampaignView
      runs={runs}
      run={run}
      cohorts={cohorts}
      crumbs={[{ label: "Campaigns", href: "/incentives/campaigns" }]}
      audience="operator"
    />
  );
}
