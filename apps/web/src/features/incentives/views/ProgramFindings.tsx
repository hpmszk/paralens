import Link from "next/link";
import type { RetentionSummary, RunSummary } from "@/features/incentives/lib/types";
import {
  boundPrefix,
  multiple,
  percent,
  positionLabel,
  usd,
  utcDate,
} from "@/features/incentives/lib/format";
import { postWindow, RETENTION_HORIZON_SECONDS } from "@/features/incentives/lib/retention";

/**
 * The questions a sponsor's incentive manager asks, answered per opportunity.
 *
 *   1. Are we paying for new demand, or subsidizing recursive leverage?
 *   2. Who is consuming the budget?
 *   3. How fragile is what we bought?
 *   4. What remains after incentives stop?
 *
 * Every figure is a field the run already carries — composition, concentration,
 * risk, coverage — so this view formats and never computes. A reading that
 * withheld a field says so in the row rather than dropping out of the card.
 */
export function ProgramFindings({
  readings,
  base,
  retention,
}: {
  readings: RunSummary[];
  base: string;
  /** Citable retention per campaign id, from the API. */
  retention: Record<string, RetentionSummary>;
}) {
  const subject = (run: RunSummary) => (
    <div className="finding-subject">
      <Link href={`${base}/campaigns/${encodeURIComponent(run.campaign.campaign_id)}`}>
        {run.campaign.name}
      </Link>
      <div style={{ fontSize: 13, color: "var(--text-3)", marginTop: 2 }}>
        {run.coverage.recipients_measured} of {run.coverage.recipients_total} recipients read,
        holding {percent(run.coverage.reward_share_measured, 1)} of rewards
      </div>
    </div>
  );

  return (
    <div className="findings">
      <Question
        title="Are we paying for new demand, or subsidizing recursive leverage?"
        foot="Equity is each rewarded position's share of its account's equity. Unread recipients are not assumed to be unlevered."
      >
        {readings.map((run) => {
          const c = run.composition;
          return (
            <Row key={run.run_id} subject={subject(run)}>
              {c && c.expansion_multiple ? (
                <>
                  <span className="n">
                    {boundPrefix(c.borrowed_bound)}
                    {percent(c.borrowed_share, 1)}
                  </span>{" "}
                  of the <span className="n">{usd(c.gross)}</span> measured position is financed
                  by debt. Each dollar of equity presents as{" "}
                  <span className="n">
                    {boundPrefix(c.borrowed_bound)}
                    {multiple(c.expansion_multiple, 2)}
                  </span>{" "}
                  of position.
                  {c.cost_per_position && (
                    <>
                      {" "}
                      The spend cost{" "}
                      <span className="n">
                        {boundPrefix(c.cost_per_position_bound ?? "unknown")}
                        {percent(c.cost_per_position, 1)}
                      </span>{" "}
                      a year per dollar of position; the cost of capital divides the same spend
                      by equity alone.
                    </>
                  )}
                </>
              ) : (
                <span className="quiet">
                  Withheld: too little of the reward set was read to separate equity from debt.
                </span>
              )}
            </Row>
          );
        })}
      </Question>

      <Question
        title="Who is consuming the budget?"
        foot="Next measurement: mapping each address to a contract or an EOA, and addresses that share an operator. Until then, the recipient ledger on each campaign lists them by address."
      >
        {readings.map((run) => {
          const c = run.concentration;
          return (
            <Row key={run.run_id} subject={subject(run)}>
              {c ? (
                <>
                  <span className="n">{c.recipients_to_half}</span> of{" "}
                  <span className="n">{c.recipients}</span> addresses take half of the rewards;
                  the top <span className="n">{c.top_n}</span> take{" "}
                  <span className="n">{percent(c.top_n_share, 1)}</span>.
                </>
              ) : (
                <span className="quiet">Not available for this campaign.</span>
              )}
            </Row>
          );
        })}
      </Question>

      <Question
        title="How fragile is what we bought?"
        foot="Health factor is the protocol's own liquidation measure; below 1.0 a position can be liquidated."
      >
        {readings.map((run) => {
          const r = run.risk;
          return (
            <Row key={run.run_id} subject={subject(run)}>
              {r && r.measured > 0 ? (
                <>
                  <span className="n">{r.thin}</span> of <span className="n">{r.measured}</span>{" "}
                  readable positions sit below health factor{" "}
                  <span className="n">{r.threshold}</span>, carrying{" "}
                  <span className="n">{percent(r.thin_reward_share, 1)}</span> of the measured
                  reward weight
                  {r.median_health_factor && (
                    <>
                      {" "}
                      (median <span className="n">{r.median_health_factor}</span>)
                    </>
                  )}
                  .
                </>
              ) : (
                <span className="quiet">
                  No health factor applies: this venue&rsquo;s positions carry no debt to be
                  liquidated, or none could be read.
                </span>
              )}
            </Row>
          );
        })}
      </Question>

      <Question
        title="What remains after incentives stop?"
        foot={`Retention compares each recipient's position during a campaign with their position over the ${RETENTION_HORIZON_SECONDS / 3600} hours after it ends, read on chain in the position's own units. It separates capital a campaign bought from capital it rented — but only once incentives have actually stopped.`}
      >
        {readings.map((run) => {
          const cited = retention[run.campaign.campaign_id];
          if (cited?.weighted_retention) {
            const next = cited.concurrent_incentives.find((entry) => entry.window === "post");
            return (
              <Row key={run.run_id} subject={subject(run)}>
                <span className="n">
                  {boundPrefix(cited.bound)}
                  {percent(cited.weighted_retention, 1)}
                </span>{" "}
                of the {positionLabel(cited.position)} held during the campaign was still there{" "}
                {Math.round(cited.retention_horizon_seconds / 3600)} hours after it ended
                (reward-weighted across the {cited.recipients_measured} largest recipients
                {cited.reward_share_measured
                  ? `, ${percent(cited.reward_share_measured, 1)} of rewards`
                  : ""}
                ).{" "}
                {next ? (
                  <span className="quiet">
                    Incentives had not stopped: the next campaign on this opportunity was already
                    paying from {utcDate(next.start)}, so this is capital that stayed while
                    incentives continued.
                  </span>
                ) : (
                  <span className="quiet">No other campaign was paying during those hours.</span>
                )}
              </Row>
            );
          }
          const post = postWindow(run.window.end);
          return (
            <Row key={run.run_id} subject={subject(run)}>
              <span className="n">Not measured yet.</span>{" "}
              <span className="quiet">
                {post.phase === "closed"
                  ? `The post-campaign window closed on ${utcDate(post.closes)}; retention for this campaign has not been produced.`
                  : post.phase === "open"
                    ? `The post-campaign window closes on ${utcDate(post.closes)}.`
                    : "The campaign has not ended."}
              </span>
            </Row>
          );
        })}
      </Question>
    </div>
  );
}

function Question({
  title,
  foot,
  children,
}: {
  title: string;
  foot?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="card">
      <div className="card-head">
        <h3 className="card-title">{title}</h3>
      </div>
      <div>{children}</div>
      {foot && <div className="card-foot">{foot}</div>}
    </section>
  );
}

function Row({ subject, children }: { subject: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="finding-row">
      {subject}
      <div className="finding-answer">{children}</div>
    </div>
  );
}
