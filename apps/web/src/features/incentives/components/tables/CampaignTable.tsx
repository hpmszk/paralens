"use client";

import Link from "next/link";
import { useMemo, useState } from "react";
import type { CampaignGroup } from "@/features/incentives/lib/types";
import { METRIC_KEYS } from "@/features/incentives/lib/types";
import {
  chainName,
  percent,
  refusalCopy,
  usd,
  utcDate,
  venueLabel,
} from "@/features/incentives/lib/format";
import { DataTable, ExpandField, type Column } from "./DataTable";

export function CampaignTable({
  groups,
  base = "/incentives",
}: {
  groups: CampaignGroup[];
  /** Path prefix campaign links resolve under ("" on a program subdomain). */
  base?: string;
}) {
  const [chain, setChain] = useState<string>("all");
  const [venue, setVenue] = useState<string>("all");
  const [pricedOnly, setPricedOnly] = useState(false);

  const chains = useMemo(
    () => [...new Set(groups.map((g) => g.compute_chain_id))].sort(),
    [groups],
  );
  const venues = useMemo(
    () => [...new Set(groups.map((g) => venueLabel(g.kind)))].sort(),
    [groups],
  );

  const rows = useMemo(
    () =>
      groups.filter((group) => {
        if (chain !== "all" && String(group.compute_chain_id) !== chain)
          return false;
        if (venue !== "all" && venueLabel(group.kind) !== venue) return false;
        if (pricedOnly && !group.latest.metrics[METRIC_KEYS.cost]) return false;
        return true;
      }),
    [groups, chain, venue, pricedOnly],
  );

  const columns: Column<CampaignGroup>[] = [
    {
      key: "name",
      label: "Campaign",
      align: "left",
      render: (group) => (
        <span>
          <Link href={`${base}/campaigns/${encodeURIComponent(group.campaign_id)}`}>
            {group.name}
          </Link>
          <span
            style={{
              display: "block",
              color: "var(--text-4)",
              fontSize: 11,
              marginTop: 1,
            }}
          >
            {venueLabel(group.kind)} · {chainName(group.compute_chain_id)} ·{" "}
            {group.run_count} reading{group.run_count === 1 ? "" : "s"}
          </span>
        </span>
      ),
    },
    {
      key: "spend",
      label: "Spend / yr",
      sortValue: (group) =>
        Number(group.latest.metrics[METRIC_KEYS.spend]?.value ?? 0),
      render: (group) =>
        usd(group.latest.metrics[METRIC_KEYS.spend]?.value ?? null),
    },
    {
      key: "cost",
      label: "Measured cost",
      help: "Annualized spend per dollar of independent capital",
      sortValue: (group) => {
        const cost = group.latest.metrics[METRIC_KEYS.cost];
        return cost ? Number(cost.value) : null;
      },
      render: (group) => {
        const cost = group.latest.metrics[METRIC_KEYS.cost];
        if (!cost) {
          const reason = group.latest.refusal_reasons[0];
          return (
            <span
              className="cell-null"
              title={reason ? refusalCopy(reason).plain : undefined}
            >
              withheld
            </span>
          );
        }
        return (
          <>
            <span className="bound-mark">~</span>
            {percent(cost.value, 1)}
          </>
        );
      },
    },
    {
      key: "advertised",
      label: "Advertised",
      sortValue: (group) =>
        group.latest.campaign.advertised_apr
          ? Number(group.latest.campaign.advertised_apr)
          : null,
      render: (group) =>
        group.latest.campaign.advertised_apr ? (
          `${Number(group.latest.campaign.advertised_apr).toFixed(2)}%`
        ) : (
          <span className="cell-null">—</span>
        ),
    },
    {
      key: "coverage",
      label: "Coverage",
      help: "Share of rewards held by recipients whose positions could be read",
      sortValue: (group) => Number(group.latest.coverage.reward_share_measured),
      render: (group) => percent(group.latest.coverage.reward_share_measured, 1),
    },
    {
      key: "hhi",
      label: "HHI",
      help: "Reward concentration. Above 0.25 is concentrated.",
      sortValue: (group) =>
        group.latest.concentration ? Number(group.latest.concentration.hhi) : null,
      render: (group) =>
        group.latest.concentration ? (
          <span
            className={
              Number(group.latest.concentration.hhi) > 0.25 ? "cell-em" : undefined
            }
          >
            {Number(group.latest.concentration.hhi).toFixed(3)}
          </span>
        ) : (
          <span className="cell-null">—</span>
        ),
    },
    {
      key: "recipients",
      label: "Recipients",
      sortValue: (group) => group.latest.recipient_count,
      render: (group) => group.latest.recipient_count.toLocaleString("en-US"),
    },
  ];

  return (
    <>
      <div className="filter-bar">
        <select
          className="input"
          value={chain}
          onChange={(event) => setChain(event.target.value)}
          aria-label="Filter by chain"
          style={{ minWidth: 130 }}
        >
          <option value="all">All chains</option>
          {chains.map((id) => (
            <option key={id} value={String(id)}>
              {chainName(id)}
            </option>
          ))}
        </select>

        <select
          className="input"
          value={venue}
          onChange={(event) => setVenue(event.target.value)}
          aria-label="Filter by venue"
          style={{ minWidth: 130 }}
        >
          <option value="all">All venues</option>
          {venues.map((name) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
        </select>

        <button
          type="button"
          className="control"
          aria-pressed={pricedOnly}
          onClick={() => setPricedOnly((value) => !value)}
        >
          Cost published only
        </button>

        <span className="filter-spacer">
          {rows.length} of {groups.length}
        </span>
      </div>

      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(group) => group.campaign_id}
        initialSort="spend"
        pageSize={25}
        expand={(group) => (
          <>
            <ExpandField label="Campaign id">
              <span className="mono" style={{ fontSize: 11 }}>
                {group.campaign_id}
              </span>
            </ExpandField>
            <ExpandField label="Window">
              {utcDate(group.latest.window.start)} →{" "}
              {utcDate(group.latest.window.end)}
            </ExpandField>
            <ExpandField label="Reward token">
              {group.latest.campaign.reward_token ?? "—"}
            </ExpandField>
            <ExpandField label="Positions read">
              {group.latest.coverage.recipients_measured} of{" "}
              {group.latest.coverage.recipients_total}
            </ExpandField>
            {group.latest.risk && (
              <ExpandField label="Near liquidation">
                {group.latest.risk.thin} of {group.latest.risk.measured} measured,
                holding {percent(group.latest.risk.thin_reward_share, 1)} of
                reward weight
              </ExpandField>
            )}
            <ExpandField label="Withheld">
              {group.latest.refusal_reasons.length
                ? group.latest.refusal_reasons
                    .map((reason) => refusalCopy(reason).title)
                    .join("; ")
                : "nothing"}
            </ExpandField>
          </>
        )}
      />
    </>
  );
}
