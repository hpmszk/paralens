import type {
  Bound,
  OpportunityRow,
  PlatformResponse,
  VerificationRow,
} from "@/features/incentives/lib/types";
import {
  aprPercent,
  boundPrefix,
  chainName,
  multiple,
  percent,
  refusalCopy,
  shortAddress,
  usd,
  utcDate,
  venueLabel,
} from "@/features/incentives/lib/format";
import { Metric, MetricFromRow, MetricGroup } from "@/features/incentives/components/ui/Metric";
import { Note, PageHeader, Section } from "@/features/incentives/components/ui/Card";

/**
 * A distributor's report: what a book of campaigns shows about the engine that
 * paid them, and what the distributor could ship on the same measurements.
 *
 * Written for Merkl. Every figure is a field of the platform projection
 * (`economics/platform.rs`), so this view formats and never computes; the only
 * arithmetic here is the sign of a divergence, to choose a word.
 *
 * Sponsors are never named. The projection carries no campaign id, opportunity
 * id or name, so rows are labelled by venue and chain and numbered.
 */

/** Merkl's own statements the report answers, cited rather than paraphrased. */
const SOURCES = {
  disputes: "https://docs.merkl.xyz/merkl-mechanisms/technical-overview",
  studio: "https://merkl.xyz/blog/manage-in-merkl-studio-your-new-hub-to-track-and-analyze-campaigns",
  retention:
    "https://merkl.xyz/blog/merkl-insights-three-learnings-for-building-high-impact-incentive-campaigns",
  distributions: "https://docs.merkl.xyz/merkl-mechanisms/distributions",
};

function label(row: OpportunityRow | undefined, index: number | null) {
  if (!row || index == null) return "Opportunity outside this book";
  return `${venueLabel(row.kind)} · ${chainName(row.compute_chain_id)}`;
}

function Tag({ index }: { index: number | null }) {
  if (index == null) return null;
  return (
    <span className="mono" style={{ color: "var(--text-3)", marginRight: 8 }}>
      #{index + 1}
    </span>
  );
}

function Bounded({ value, bound }: { value: string; bound: Bound | null | undefined }) {
  const prefix = bound ? boundPrefix(bound) : "";
  return (
    <>
      {prefix && <span className="bound-mark">{prefix}</span>}
      {value}
    </>
  );
}

/** What Merkl could build on the measurement just shown. */
function Ship({ items }: { items: React.ReactNode[] }) {
  return (
    <div className="ship">
      <div className="ship-label">What Merkl could ship on this</div>
      <ul className="ship-list">
        {items.map((item, index) => (
          <li key={index}>{item}</li>
        ))}
      </ul>
    </div>
  );
}

function Cite({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a href={href} className="cite" target="_blank" rel="noreferrer noopener">
      {children}
    </a>
  );
}

export function PlatformReport({ data }: { data: PlatformResponse }) {
  const { name, view } = data;
  const { book, fees, rows, verification_totals: vt, retention_totals: rt } = view;
  const rowAt = (index: number | null) => (index == null ? undefined : rows[index]);

  return (
    <div className="content">
      <PageHeader
        eyebrow={
          book.window
            ? `Prepared for ${name} · completed windows ${utcDate(book.window.start)} → ${utcDate(
                book.window.end,
              )}`
            : `Prepared for ${name}`
        }
        title="What your book shows — and what Merkl could ship on it"
        sub={
          <>
            We reconstructed {book.readings} of the {view.opportunities_total} Merkl
            opportunities we track from chain state and Merkl&rsquo;s own reward data, one
            completed window each. Every section below is a capability Merkl does not offer
            today, shown already running on those campaigns. Sponsors are not named:
            opportunities are identified by venue and chain.
          </>
        }
      />

      <MetricGroup>
        <MetricFromRow
          label="Incentives measured"
          row={book.annualized_spend_usd ?? undefined}
          format={usd}
          lead
          context={`a year, across ${book.spend_readings} opportunities`}
          withheldNote="No opportunity published a spend figure."
        />
        <Metric
          label="Merkl's fee on this book"
          value={
            fees.annual_fee_low_usd && fees.annual_fee_high_usd
              ? `${usd(fees.annual_fee_low_usd)}–${usd(fees.annual_fee_high_usd)}`
              : "—"
          }
          context={
            <>
              a year, on your{" "}
              <Cite href={fees.source}>published schedule</Cite>: {percent(fees.base_rate, 1)}{" "}
              base, {percent(fees.floor_rate, 1)} floor, less{" "}
              {percent(fees.commitment_discount, 0)} on commitment
            </>
          }
        />
        <MetricFromRow
          label="Equity under the headline"
          row={book.independent_capital_usd ?? undefined}
          format={usd}
          context={
            book.gross_usd ? (
              <>
                beneath {usd(book.gross_usd)} of rewarded position
                {book.expansion_multiple && (
                  <>
                    {" "}
                    ·{" "}
                    <Bounded
                      value={multiple(book.expansion_multiple.value, 2)}
                      bound={book.expansion_multiple.bound}
                    />{" "}
                    expansion
                  </>
                )}
              </>
            ) : undefined
          }
          withheldNote="Too little of the reward set was read to separate equity from debt."
        />
        <Metric
          label="Shares independently verified"
          value={`${vt.recipients_measured} of ${vt.recipients_claimed}`}
          context={
            vt.runs > 0 ? (
              <>
                across {vt.runs} root{vt.runs === 1 ? "" : "s"}: {vt.agreed} agree,{" "}
                {vt.explained} explained, <strong>{vt.findings} flagged</strong>
              </>
            ) : (
              "no verify run stored for this book yet"
            )
          }
        />
      </MetricGroup>

      {/* 1 ─ verification */}
      <Section
        title="1 · Independent verification of every root"
        note={
          <>
            Merkl&rsquo;s dispute bots are{" "}
            <Cite href={SOURCES.disputes}>operated by the Merkl team</Cite>. That checks the
            engine against itself; a sponsor asking whether its distribution was right needs a
            check that shares nothing with it. This one rebuilds every recipient&rsquo;s share
            from the event log, anchored to chain state, and only then compares it with the
            claim under the pinned root.
          </>
        }
      >
        {view.verification.length === 0 ? (
          <Note>No verify run is stored for these opportunities yet.</Note>
        ) : (
          <div className="card">
            <div className="table-scroll">
              <table className="dt">
                <thead>
                  <tr>
                    <th scope="col" style={{ textAlign: "left" }}>
                      Opportunity
                    </th>
                    <th scope="col">Window</th>
                    <th scope="col">Root</th>
                    <th scope="col">Rebuilt</th>
                    <th scope="col">Agree</th>
                    <th scope="col">Explained</th>
                    <th scope="col">Flagged</th>
                    <th scope="col">Runtime</th>
                  </tr>
                </thead>
                <tbody>
                  {view.verification.map((run) => (
                    <VerifyRow key={run.output_hash} run={run} row={rowAt(run.row)} />
                  ))}
                </tbody>
              </table>
            </div>
            {view.verification.some((run) => run.unexplained.length > 0) && (
              <div className="card-body">
                <p className="card-question" style={{ marginBottom: 8 }}>
                  Flagged for review — divergences no named cause explains:
                </p>
                <ul className="flag-list">
                  {view.verification.flatMap((run) =>
                    run.unexplained.map((flag) => {
                      const relative = flag.relative != null ? Number(flag.relative) : null;
                      const more = relative != null && relative > 0;
                      return (
                        <li key={`${run.output_hash}-${flag.address}`}>
                          <Tag index={run.row} />
                          <span className="mono">{shortAddress(flag.address)}</span> was paid{" "}
                          <strong>
                            {relative != null
                              ? percent(String(Math.abs(relative)), 1)
                              : "an unmeasured share"}{" "}
                            {more ? "more" : "less"}
                          </strong>{" "}
                          than its reconstructed share
                          {flag.window_usd != null && (
                            <>
                              {" "}— <Bounded value={usd(String(Math.abs(Number(flag.window_usd))))} bound="unknown" />{" "}
                              over the window
                            </>
                          )}
                          .
                        </li>
                      );
                    }),
                  )}
                </ul>
              </div>
            )}
            <div className="card-foot">
              A flag is a question, not a verdict — the reconstruction can be the side that is
              wrong. &ldquo;Explained&rdquo; names the cause: Merkl&rsquo;s ~2-hour recompute
              cadence for a holder whose balance moved, or a forwarder holding the position.
              Each run is sealed; rerunning it against the same root reproduces the same hash.
            </div>
          </div>
        )}
        <Ship
          items={[
            <>
              An <strong>independently verified</strong> mark on each root, published inside the
              1–2 hour dispute window
              {vt.slowest_seconds != null && (
                <> — the slowest run here took {vt.slowest_seconds} seconds for a full week</>
              )}
              .
            </>,
            <>A third-party disputer for sponsors who will not accept &ldquo;we checked ourselves&rdquo;.</>,
            <>Per-recipient evidence — claimed against rebuilt share, pinned to the root — for every support ticket that starts with &ldquo;my rewards look wrong&rdquo;.</>,
          ]}
        />
      </Section>

      {/* 2 ─ outcomes */}
      <Section
        title="2 · The outcome layer Studio does not have"
        note={
          <>
            Studio&rsquo;s campaign view reports{" "}
            <Cite href={SOURCES.studio}>active campaigns, rewards distributed, participants and TVL</Cite>.
            TVL does not separate a position from the equity under it, so a sponsor&rsquo;s only
            price is the advertised APR. Here is each opportunity priced both ways.
          </>
        }
      >
        {view.book_cost_per_position && book.effective_cost_of_capital && (
          <div className="callout">
            Across the priced opportunities, the spend costs{" "}
            <strong>
              <Bounded
                value={percent(view.book_cost_per_position, 1)}
                bound={view.book_cost_per_position_bound}
              />
            </strong>{" "}
            a year per dollar of position and{" "}
            <strong>
              <Bounded
                value={percent(book.effective_cost_of_capital.value, 1)}
                bound={book.effective_cost_of_capital.bound}
              />
            </strong>{" "}
            per dollar of equity, over the {view.book_cost_per_position_readings} and{" "}
            {book.cost_readings} opportunities priced each way. The difference is the debt-financed part of the position: capital
            the rewarded holders borrowed rather than brought, which an advertised APR does not
            show.
          </div>
        )}
        <div className="card">
          <div className="table-scroll">
            <table className="dt">
              <thead>
                <tr>
                  <th scope="col" style={{ textAlign: "left" }}>
                    Opportunity
                  </th>
                  <th scope="col">Spend / yr</th>
                  <th scope="col">Position</th>
                  <th scope="col">Equity</th>
                  <th scope="col">Expansion</th>
                  <th scope="col">Cost / $ position</th>
                  <th scope="col">Cost / $ equity</th>
                  <th scope="col">Advertised APR</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row, index) => (
                  <tr key={index}>
                    <td style={{ textAlign: "left" }} title={row.kind}>
                      <Tag index={index} />
                      {label(row, index)}
                    </td>
                    <td>
                      {row.annualized_spend_usd ? (
                        <Bounded
                          value={usd(row.annualized_spend_usd.value)}
                          bound={row.annualized_spend_usd.bound}
                        />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>
                      {row.gross_usd ? (
                        <Bounded value={usd(row.gross_usd)} bound={row.gross_bound} />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>
                      {row.equity_usd ? (
                        <Bounded value={usd(row.equity_usd.value)} bound={row.equity_usd.bound} />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>
                      {row.expansion_multiple ? (
                        <Bounded
                          value={multiple(row.expansion_multiple, 2)}
                          bound={row.expansion_bound}
                        />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>
                      {row.cost_per_position ? (
                        <Bounded
                          value={percent(row.cost_per_position, 1)}
                          bound={row.cost_per_position_bound}
                        />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>
                      {row.cost_per_equity ? (
                        <Bounded
                          value={percent(row.cost_per_equity.value, 1)}
                          bound={row.cost_per_equity.bound}
                        />
                      ) : (
                        <span className="cell-null">—</span>
                      )}
                    </td>
                    <td>{row.advertised_apr ? aprPercent(row.advertised_apr, 1) : "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="card-foot">
            A dash is a figure withheld, never a zero: the position was unreadable on that venue,
            too little of the reward set was read, or fewer than three recipients could be
            measured. Cost is annualized spend on the measured recipients over their position or
            their equity; equity is an upper bound on what they funded themselves.
          </div>
        </div>
        <Ship
          items={[
            <>Cost per dollar of position and per dollar of equity beside every campaign in Studio, so a &ldquo;looping required&rdquo; campaign is priced as what it buys.</>,
            <>The equity / debt-financed split of each campaign&rsquo;s TVL, the figure a sponsor&rsquo;s treasury asks for at renewal.</>,
            <>A rate guide at campaign creation: what comparable opportunities on the book actually cost, not what they advertised.</>,
          ]}
        />
      </Section>

      {/* 3 ─ retention */}
      <Section
        title="3 · The spike and the crash, measured"
        note={
          <>
            Merkl names the{" "}
            <Cite href={SOURCES.retention}>&ldquo;TVL spike and crash&rdquo;</Cite> as the
            struggle protocols bring to it. This measures it per campaign: the rewarded
            cohort&rsquo;s own position the week before, during the campaign, and in the 48
            hours after — read on chain in the position&rsquo;s units.
          </>
        }
      >
        {rt.measured === 0 ? (
          <Note>No completed before/during/after measurement exists for these opportunities yet.</Note>
        ) : (
          <>
            {rt.post_incentivized > 0 && (
              <div className="callout">
                {rt.post_incentivized === rt.measured ? (
                  <>
                    On <strong>every one</strong> of the {rt.measured} measured opportunities
                  </>
                ) : (
                  <>
                    On <strong>{rt.post_incentivized}</strong> of the {rt.measured} measured
                    opportunities
                  </>
                )}
                , the next weekly campaign was already paying during the &ldquo;after&rdquo;
                window. Where campaigns re-up without a gap, what stays once
                incentives stop is never observed — by anyone, including the sponsor.
              </div>
            )}
            <div className="card">
              <div className="table-scroll">
                <table className="dt">
                  <thead>
                    <tr>
                      <th scope="col" style={{ textAlign: "left" }}>
                        Opportunity
                      </th>
                      <th scope="col">During, of before</th>
                      <th scope="col">After, of before</th>
                      <th scope="col">Reward-weighted retention</th>
                      <th scope="col">Paid for holding still</th>
                      <th scope="col">New entrants</th>
                      <th scope="col" style={{ textAlign: "left" }}>
                        Incentives around it
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((row, index) => {
                      const r = row.retention;
                      if (!r) return null;
                      return (
                        <tr key={index}>
                          <td style={{ textAlign: "left" }} title={row.kind}>
                            <Tag index={index} />
                            {label(row, index)}
                          </td>
                          <td>
                            {r.during_vs_baseline ? (
                              <Bounded value={percent(r.during_vs_baseline, 1)} bound={r.bound} />
                            ) : (
                              "—"
                            )}
                          </td>
                          <td>
                            {r.post_vs_baseline ? (
                              <Bounded value={percent(r.post_vs_baseline, 1)} bound={r.bound} />
                            ) : (
                              "—"
                            )}
                          </td>
                          <td>
                            {r.weighted_retention ? (
                              <Bounded value={percent(r.weighted_retention, 1)} bound={r.bound} />
                            ) : (
                              "—"
                            )}
                          </td>
                          <td>{r.steady_reward_share ? percent(r.steady_reward_share, 0) : "—"}</td>
                          <td>
                            {r.absent_in_baseline} of {r.recipients_measured}
                          </td>
                          <td style={{ textAlign: "left" }}>
                            {r.baseline_incentivized && r.post_incentivized
                              ? "Paid before and after"
                              : r.post_incentivized
                                ? "Next campaign paying after"
                                : r.baseline_incentivized
                                  ? "Previous campaign paying before"
                                  : "No other campaign found before or after"}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
              <div className="card-foot">
                The cohort is the recipients holding the largest reward shares. &ldquo;Of
                before&rdquo; sums the whole cohort, entrants included, so a campaign that pulled
                in new holders shows it. &ldquo;Paid for holding still&rdquo; is the share of the
                cohort&rsquo;s rewards that went to holders already present whose position moved
                less than {percent(view.steady_band, 0)}. Lending positions are read at eight
                points per window (~); token balances are rebuilt exactly from transfers.
              </div>
            </div>
          </>
        )}
        <Ship
          items={[
            <>Before / during / after for every campaign by default — the retention number sponsors are asking for and cannot compute.</>,
            <>&ldquo;Paid for holding still&rdquo; per campaign, so a renewal can be sized to the holders it actually moved.</>,
            <>A planned quiet window as a campaign option, so a sponsor can see what stays without ending the program.</>,
          ]}
        />
      </Section>

      {/* 4 ─ lint */}
      <Section
        title="4 · Campaign checks before launch"
        note="Configurations that make a campaign's headline numbers mean something other than what a sponsor reads into them. None is an error in Merkl; each is a question a sponsor should see answered before the budget is committed."
      >
        <div className="card">
          {view.config.map((finding) => {
            const copy = refusalCopy(finding.reason);
            return (
              <div className="finding-row" key={finding.reason}>
                <div className="finding-subject">
                  <strong style={{ color: "var(--text)" }}>{copy.title}</strong>
                  <div style={{ fontSize: 13, color: "var(--text-3)", marginTop: 2 }}>
                    {finding.readings} of {finding.of} opportunities
                  </div>
                </div>
                <div className="finding-answer">
                  {copy.plain}
                  {finding.details.length > 0 && (
                    <ul className="detail-list">
                      {[...new Set(finding.details)].map((detail) => (
                        <li key={detail} className="mono">
                          {detail}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </div>
            );
          })}
        </div>
        <Ship
          items={[
            <>These checks in Studio&rsquo;s campaign form, before the deposit: an eligibility list against the pool it is quoted on, a scoring hook that breaks proportionality, a budget that will not match emission.</>,
            <>The advertised APR restated on the scored set when an eligibility list narrows it, so the quoted rate describes the holders who can actually earn it.</>,
          ]}
        />
      </Section>

      {/* 5 ─ who is paid */}
      <Section
        title="5 · Who the book pays"
        note="Concentration from Merkl's published rewards, and the addresses that collect materially from more than one opportunity."
      >
        <div className="callout">
          On <strong>{view.concentration.half_by_three_or_fewer}</strong> of{" "}
          {view.concentration.readings} opportunities, three addresses or fewer take half of the
          rewards.
          {view.shared_recipients.length > 0 && view.shared_annual_usd && (
            <>
              {" "}
              <strong>{view.shared_recipients.length}</strong> addresses hold at least{" "}
              {percent(view.shared_min_share, 0)} of the rewards of two or more opportunities —{" "}
              <strong>{usd(view.shared_annual_usd)}</strong> a year
              {view.shared_share_of_book && <>, {percent(view.shared_share_of_book, 1)} of the book</>}
              .
            </>
          )}
        </div>
        <div className="grid-2">
          <div className="card">
            <div className="card-head">
              <h3 className="card-title">Concentration by opportunity</h3>
            </div>
            <div className="table-scroll">
              <table className="dt">
                <thead>
                  <tr>
                    <th scope="col" style={{ textAlign: "left" }}>
                      Opportunity
                    </th>
                    <th scope="col">Recipients</th>
                    <th scope="col">Take half</th>
                    <th scope="col">Top 10 take</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row, index) => (
                    <tr key={index}>
                      <td style={{ textAlign: "left" }} title={row.kind}>
                        <Tag index={index} />
                        {label(row, index)}
                      </td>
                      <td>{row.recipients.toLocaleString("en-US")}</td>
                      <td>{row.recipients_to_half ?? "—"}</td>
                      <td>{row.top_n_share ? percent(row.top_n_share, 1) : "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
          <div className="card">
            <div className="card-head">
              <h3 className="card-title">Paid by more than one opportunity</h3>
            </div>
            {view.shared_recipients.length === 0 ? (
              <div className="card-body">
                <p className="card-question">No address holds a material share of two opportunities.</p>
              </div>
            ) : (
              <div className="table-scroll">
                <table className="dt">
                  <thead>
                    <tr>
                      <th scope="col" style={{ textAlign: "left" }}>
                        Address
                      </th>
                      <th scope="col" style={{ textAlign: "left" }}>
                        Share of each
                      </th>
                      <th scope="col">Paid / yr</th>
                    </tr>
                  </thead>
                  <tbody>
                    {view.shared_recipients.map((shared) => (
                      <tr key={shared.address}>
                        <td style={{ textAlign: "left" }} className="mono">
                          {shortAddress(shared.address)}
                          {shared.chains.length > 1 && (
                            <div style={{ fontSize: 12, color: "var(--text-3)" }}>
                              {shared.chains.map(chainName).join(" + ")}
                            </div>
                          )}
                        </td>
                        <td style={{ textAlign: "left" }}>
                          {shared.holdings.map(([index, share]) => (
                            <div key={index}>
                              <Tag index={index} />
                              {percent(share, 1)}
                            </div>
                          ))}
                        </td>
                        <td>{usd(shared.annual_usd)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </div>
        <Ship
          items={[
            <>An operator view across campaigns and chains: the same address, and next the same controller behind several, so caps and boosts can key on who is being paid rather than on one wallet.</>,
            <>For sponsors, the overlap with other programs on the book — anonymized — which no single sponsor can see from its own campaign.</>,
          ]}
        />
      </Section>

      {/* 6 ─ business */}
      <Section
        title="6 · What it does to Merkl's business"
        note="Merkl is paid on the incentives it distributes. Everything above is what a sponsor needs to renew or commit; this is what that is worth to Merkl."
      >
        <MetricGroup>
          <Metric
            label="Fee on this book"
            value={
              fees.annual_fee_low_usd && fees.annual_fee_high_usd
                ? `${usd(fees.annual_fee_low_usd)}–${usd(fees.annual_fee_high_usd)}`
                : "—"
            }
            context={`a year, on ${book.spend_readings} of the opportunities Merkl runs`}
          />
          <Metric
            label="Fee on every $10M renewed"
            value={`${usd(fees.fee_per_10m_low_usd)}–${usd(fees.fee_per_10m_high_usd)}`}
            context="the value of one sponsor budget that renews rather than lapses"
          />
          <Metric
            label="Commitment tier"
            value={usd(fees.commitment_threshold_usd)}
            context={`upfront, for ${percent(fees.commitment_discount, 0)} off — the deal a sponsor signs only when it can defend the last one`}
          />
        </MetricGroup>
        <Note>
          The same measurements will show some sponsors that part of their spend paid holders who
          were already there. That is the case for Merkl owning them: sponsors can already get
          these figures from outside the platform, and the distributor that shows them first,
          with a way to reprice, is the one that keeps the budget. The fee range is a model from
          the published schedule; which tier a sponsor sits in is not in the data.
        </Note>
      </Section>

      {/* 7 ─ integration */}
      <Section
        title="7 · How it plugs in"
        note="Read-only. It needs Merkl's public API and chain access — no keys, no write path to the Distributor, nothing in the engine's critical path."
      >
        <div className="flow">
          <FlowLane
            trigger="Root pushed"
            step="Rebuild every share from the event log, compare under the pinned root"
            output="Verified mark or a flagged recipient, inside the dispute window"
          />
          <FlowLane
            trigger="Campaign window closes"
            step="Read positions and equity; before / during / after for the rewarded cohort"
            output="Outcome API for Studio's campaign page and the sponsor's report"
          />
          <FlowLane
            trigger="Campaign drafted"
            step="Check eligibility, scoring and budget against the opportunity"
            output="Warnings in the Studio form, before the deposit"
          />
        </div>
      </Section>

      {/* 8 ─ proposal */}
      <Section title="8 · Proposal" note="Indicative, and anchored to one thing: Merkl's own take on the campaigns measured.">
        <div className="grid-3">
          <ProposalCard
            title="Verify"
            body="Independent verification of every root on the chains you choose: an attestation feed, per-recipient evidence, and a disputer that runs inside the window."
          />
          <ProposalCard
            title="Outcomes"
            body="Cost per dollar of position and of equity, capital composition, before / during / after and concentration for every campaign, as an API Studio renders."
          />
          <ProposalCard
            title="Checks"
            body="The pre-launch configuration checks, called from the campaign form."
          />
        </div>
        {fees.indicative_annual_low_usd && fees.indicative_annual_high_usd && (
          <div className="callout" style={{ marginTop: 16 }}>
            Priced as a share of the fee it protects: {percent(fees.indicative_share, 0)} of
            Merkl&rsquo;s fee on the campaigns measured — {usd(fees.indicative_annual_low_usd)}–
            {usd(fees.indicative_annual_high_usd)} a year on this book. It scales with the book and
            can never cost more than the campaigns earn Merkl.
          </div>
        )}
      </Section>

      <Section title="How to read this report">
        <Note>
          A figure prefixed <strong>≥</strong> is a floor, <strong>≤</strong> a ceiling, and{" "}
          <strong>~</strong> means the direction of error is not established; unprefixed figures
          are exact. A dash is a figure withheld with a reason, never a zero. Each opportunity is
          measured on its most recent completed window, and figures are summed only across
          opportunities that published them. This is a sample of the opportunities ParaLens
          tracks, not Merkl&rsquo;s whole book. Merkl&rsquo;s own statements are linked where they
          are cited; the fee schedule is from its{" "}
          <Cite href={fees.source}>fee model</Cite> and campaign types from its{" "}
          <Cite href={SOURCES.distributions}>distribution docs</Cite>.
        </Note>
      </Section>
    </div>
  );
}

function VerifyRow({ run, row }: { run: VerificationRow; row: OpportunityRow | undefined }) {
  return (
    <tr>
      <td style={{ textAlign: "left" }} title={run.kind ?? undefined}>
        <Tag index={run.row} />
        {row ? label(row, run.row) : `${run.kind ? venueLabel(run.kind) : "Campaign"} · ${chainName(run.chain_id)}`}
      </td>
      <td>
        {utcDate(run.window_start)} → {utcDate(run.window_end)}
      </td>
      <td className="mono" title={run.merkl_root}>
        {shortAddress(run.merkl_root)}
      </td>
      <td>
        {run.recipients_measured} of {run.recipients_claimed}
      </td>
      <td>{run.agreed}</td>
      <td>{run.explained}</td>
      <td>
        <strong>{run.findings}</strong>
      </td>
      <td>{run.wall_seconds != null ? `${run.wall_seconds} s` : "—"}</td>
    </tr>
  );
}

function FlowLane({ trigger, step, output }: { trigger: string; step: string; output: string }) {
  return (
    <div className="flow-lane">
      <div className="flow-node flow-trigger">{trigger}</div>
      <div className="flow-arrow" aria-hidden>
        →
      </div>
      <div className="flow-node">{step}</div>
      <div className="flow-arrow" aria-hidden>
        →
      </div>
      <div className="flow-node flow-output">{output}</div>
    </div>
  );
}

function ProposalCard({ title, body }: { title: string; body: string }) {
  return (
    <div className="card">
      <div className="card-head">
        <h3 className="card-title">{title}</h3>
      </div>
      <div className="card-body">
        <p style={{ margin: 0, color: "var(--text-2)", lineHeight: 1.6 }}>{body}</p>
      </div>
    </div>
  );
}
