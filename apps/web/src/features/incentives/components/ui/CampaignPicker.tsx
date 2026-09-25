"use client";

import { useRouter } from "next/navigation";
import type { CampaignGroup } from "@/features/incentives/lib/types";

/** Switch which campaign a page is reading, from the top bar. */
export function CampaignPicker({
  groups,
  selected,
  basePath,
}: {
  groups: CampaignGroup[];
  selected: string;
  basePath: string;
}) {
  const router = useRouter();
  return (
    <select
      className="input"
      value={selected}
      onChange={(event) =>
        router.push(`${basePath}?campaign=${encodeURIComponent(event.target.value)}`)
      }
      aria-label="Select campaign"
      style={{ minWidth: 220, maxWidth: 320 }}
    >
      {groups.map((group) => (
        <option key={group.campaign_id} value={group.campaign_id}>
          {group.name}
        </option>
      ))}
    </select>
  );
}
