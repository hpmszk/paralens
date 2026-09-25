import { api, ApiUnavailable } from "@/features/incentives/lib/api";
import { METRIC_KEYS, type CampaignGroup } from "@/features/incentives/lib/types";
import { usd } from "@/features/incentives/lib/format";
import { TopBar } from "@/features/incentives/components/shell/TopBar";
import { PageHeader, EmptyState } from "@/features/incentives/components/ui/Card";
import { CampaignTable } from "@/features/incentives/components/tables/CampaignTable";

export const dynamic = "force-dynamic";

export default async function CampaignsPage() {
  let groups: CampaignGroup[];
  try {
    groups = await api.campaigns();
  } catch (error) {
    const detail = error instanceof ApiUnavailable ? error.detail : String(error);
    return (
      <>
        <TopBar crumbs={[{ label: "Campaigns" }]} />
        <div className="content stagger">
          <EmptyState title="The run store is not answering">
            <p className="empty-body">{detail}</p>
          </EmptyState>
        </div>
      </>
    );
  }

  const totalSpend = groups.reduce(
    (sum, group) =>
      sum + Number(group.latest.metrics[METRIC_KEYS.spend]?.value ?? 0),
    0,
  );

  return (
    <>
      <TopBar crumbs={[{ label: "Campaigns" }]} />
      <div className="content stagger">
        <PageHeader
          eyebrow={`${groups.length} programs · ${usd(String(totalSpend))} annualized`}
          title="Campaigns"
          sub="Every program with a sealed reading. Coverage gates what can be said about each: below 50% of rewards read, no cost or composition figure is published."
        />
        <CampaignTable groups={groups} />
      </div>
    </>
  );
}
