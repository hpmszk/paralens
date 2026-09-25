"use client";

import { useMemo, useState } from "react";
import type { RecipientRow } from "@/features/incentives/lib/types";
import {
  boundPrefix,
  healthFactor,
  multiple,
  percent,
  refusalCopy,
  shortAddress,
  usd,
  usdExact,
} from "@/features/incentives/lib/format";
import { BANDS, classify, type BehaviorKind } from "@/features/incentives/lib/behavior";
import { DataTable, ExpandField, type Column } from "./DataTable";

/**
 * The recipient ledger, organised by what the addresses did rather than by who
 * they are.
 *
 * The filters are the behavioral bands: a sponsor looking at a program does not
 * want a list of 220 addresses, they want the ones running the loop and the
 * ones sitting against the liquidation boundary.
 */
export function RecipientTable({
  recipients,
  thinThreshold,
}: {
  recipients: RecipientRow[];
  thinThreshold: number;
}) {
  const [query, setQuery] = useState("");
  const [band, setBand] = useState<BehaviorKind | "all">("all");
  const [thinOnly, setThinOnly] = useState(false);

  const isThin = (row: RecipientRow) => {
    if (row.health_factor == null) return false;
    const hf = Number(row.health_factor);
    return Number.isFinite(hf) && hf < thinThreshold;
  };

  const rows = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return recipients.filter((row) => {
      if (needle && !row.address.toLowerCase().includes(needle)) return false;
      if (band !== "all" && classify(row) !== band) return false;
      if (thinOnly && !isThin(row)) return false;
      return true;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recipients, query, band, thinOnly, thinThreshold]);

  const thinCount = recipients.filter(isThin).length;

  const columns: Column<RecipientRow>[] = [
    {
      key: "address",
      label: "Recipient",
      align: "left",
      render: (row) => (
        <span className="mono" title={row.address}>
          {shortAddress(row.address)}
        </span>
      ),
    },
    {
      key: "reward_share",
      label: "Reward share",
      help: "Share of the campaign's rewards",
      sortValue: (row) => Number(row.reward_share) || 0,
      render: (row) => percent(row.reward_share, 3),
    },
    {
      key: "band",
      label: "Behavior",
      help: "Read from leverage at the sampled blocks",
      render: (row) => {
        const kind = classify(row);
        return (
          <span
            title={BANDS[kind].meaning}
            className={kind === "unread" ? "cell-null" : undefined}
          >
            {BANDS[kind].label}
          </span>
        );
      },
    },
    {
      key: "campaign_gross",
      label: "Position",
      help: "Campaign-scoped gross position",
      sortValue: (row) =>
        row.campaign_gross ? Number(row.campaign_gross.value) : null,
      render: (row) =>
        row.campaign_gross ? (
          <>
            <span className="bound-mark">
              {boundPrefix(row.campaign_gross.bound)}
            </span>
            {usd(row.campaign_gross.value)}
          </>
        ) : (
          <span className="cell-null">—</span>
        ),
    },
    {
      key: "independent_capital",
      label: "Equity",
      help: "Independent capital attributed to the campaign position",
      sortValue: (row) =>
        row.independent_capital ? Number(row.independent_capital.value) : null,
      render: (row) =>
        row.independent_capital ? (
          <>
            <span className="bound-mark">
              {boundPrefix(row.independent_capital.bound)}
            </span>
            {usd(row.independent_capital.value)}
          </>
        ) : (
          <span className="cell-null">—</span>
        ),
    },
    {
      key: "leverage",
      label: "Leverage",
      help: "Gross divided by equity, account-wide",
      sortValue: (row) => (row.leverage ? Number(row.leverage) : null),
      render: (row) =>
        row.leverage ? (
          <span
            className={Number(row.leverage) >= 5 ? "cell-em" : undefined}
          >
            {multiple(row.leverage)}
          </span>
        ) : (
          <span className="cell-null">—</span>
        ),
    },
    {
      key: "health_factor",
      label: "Health factor",
      help: "1.0 is the liquidation boundary",
      sortValue: (row) =>
        row.health_factor ? Number(row.health_factor) : null,
      render: (row) =>
        row.health_factor ? (
          <span className={isThin(row) ? "cell-em" : undefined}>
            {healthFactor(row.health_factor)}
          </span>
        ) : (
          <span className="cell-null">—</span>
        ),
    },
  ];

  return (
    <>
      <div className="filter-bar">
        <input
          className="input"
          type="search"
          placeholder="Search address"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          aria-label="Search recipient address"
        />

        <select
          className="input"
          value={band}
          onChange={(event) => setBand(event.target.value as BehaviorKind | "all")}
          aria-label="Filter by behavior"
          style={{ minWidth: 150 }}
        >
          <option value="all">All behavior</option>
          {(Object.keys(BANDS) as BehaviorKind[]).map((kind) => (
            <option key={kind} value={kind}>
              {BANDS[kind].label}
            </option>
          ))}
        </select>

        {thinCount > 0 && (
          <button
            type="button"
            className="control"
            aria-pressed={thinOnly}
            onClick={() => setThinOnly((value) => !value)}
          >
            Near liquidation ({thinCount})
          </button>
        )}

        <span className="filter-spacer">
          {rows.length.toLocaleString("en-US")} of{" "}
          {recipients.length.toLocaleString("en-US")}
        </span>
      </div>

      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.address}
        initialSort="reward_share"
        emphasize={isThin}
        expand={(row) => (
          <>
            <ExpandField label="Address">
              <a
                href={`https://etherscan.io/address/${row.address}`}
                target="_blank"
                rel="noreferrer noopener"
                className="mono"
                style={{ color: "var(--data)" }}
              >
                {row.address}
              </a>
            </ExpandField>
            <ExpandField label="Account collateral">
              {row.account_gross ? (
                usdExact(row.account_gross)
              ) : (
                <span className="cell-null">unread</span>
              )}
            </ExpandField>
            <ExpandField label="Account debt">
              {row.account_debt ? (
                usdExact(row.account_debt)
              ) : (
                <span className="cell-null">unread</span>
              )}
            </ExpandField>
            <ExpandField label="Campaign position">
              {row.campaign_gross ? (
                <>
                  {boundPrefix(row.campaign_gross.bound)}{" "}
                  {usdExact(row.campaign_gross.value)}
                </>
              ) : (
                <span className="cell-null">unread</span>
              )}
            </ExpandField>
            <ExpandField label="Behavior">
              {BANDS[classify(row)].meaning}
            </ExpandField>
            {row.refusals.length > 0 && (
              <ExpandField label="Withheld">
                {row.refusals
                  .map((refusal) => refusalCopy(refusal.reason).title)
                  .join("; ")}
              </ExpandField>
            )}
          </>
        )}
        empty={
          <div className="empty">
            <p className="empty-title">No recipient matches these filters</p>
            <p className="empty-body">
              Clear the address search or switch the behavior filter back to all.
            </p>
          </div>
        }
      />

      <p
        style={{
          fontSize: 11.5,
          color: "var(--text-3)",
          marginTop: 10,
          lineHeight: 1.6,
          maxWidth: "76ch",
        }}
      >
        A dash is an unread position, never a zero. Sorting keeps unread rows at
        the bottom in both directions, so a leverage column never presents the
        unmeasured as unlevered.
      </p>
    </>
  );
}
