# DASHBOARD_NOTES.md
### ParaLens × Morpho Blue — PMF Validation Dashboard

**Deliverable:** `morpho_blue_pmf_dashboard.html` (single self-contained file, no external assets)
**Sample:** 1,000 txs to the Morpho Blue pool contract `0xbbbb…ffcb`, 6.5 days (2026-06-26 → 07-02), blocks 25,398,829 → 25,445,596.
**Design intent:** built for *honesty over hype*, per your brief. Every headline number carries an inline caveat chip, and Tab 05 is a dedicated limitations tab.

---

## The 6 tabs
1. **Overview** — what this is, four headline KPIs, the three-column pitch (usage / behavior / risk), and a skeptic's framing.
2. **Usage & Flow** — daily throughput columns, 6-class intent mix, token inflows, and net-flow-by-intent (with a "don't sum this column" warning).
3. **User Behavior** — 247-user population split (126 one-and-done vs. a whale core), value-concentration ladder, top wallets, 3-tx intent sequences, episodes.
4. **Risk Signals** — MEV/exploit motif baseline (all zero, honestly), concentration-risk ledger, revert-rate flag.
5. **Engine Honesty** — the four things that are wrong or thin (see below).
6. **PMF Verdict** — "Maybe → not yet," what lands, what blocks a yes, and the two fixes to run before pitching Morpho.

---

## Two data findings that shaped the build

**1. `wallet_intel.json` is the engine pointed at a *protocol contract* as if it were a wallet.**
The archetype classifier returns "Retail 45% / MEV searcher 35%" for the Morpho Blue *pool*. That's meaningless — the 35% MEV score comes from generic heuristics (one-tx-per-block cadence, burst clusters) that describe any busy contract. This is surfaced prominently in Tab 05 as a **must-gate-before-shipping** limitation rather than hidden. It's the single most important honesty point in the sample.

**2. Registry coverage is thin (~14% median).** Every one of the 1,000 txs touched at least one unknown contract, so intent still resolves but token labeling falls back to hex addresses — that's why Usage shows a long ERC-20 tail. Reported alongside the FIFO-window PnL artifact ($10.3M realized is inflated because pre-window lots read as full proceeds; per-row realized PnL is null across all 1,000 rows).

---

## Figures — all recomputed from `wallet_report.csv`, not copied from the JSON summaries
- **Users:** 247 unique signers; **126 (51%)** appear once; busiest = 64 tx; top-10 = 32.4% of txs.
- **Value concentration (net flow):** top-1 **27.3%** ($8.03M), top-5 57.3%, top-10 72.2%, top-25 91.1%.
- **Intents:** withdraw 47.2% / batch 30.0% / no-value 10.2% / borrow 6.0% / reverted 4.0% / repay 2.6%.
- **Risk:** 40 reverted (4.0%), 144 unpriced (14.4%), 184 flagged total (18.4%); actor≠signer = 0%; all MEV motifs = 0%.
- **Net flow by intent** intentionally shown *without a total* — it's direction-signed transaction-local movement (batch nets −$7.0M purely from flow direction), not profit.

---

## Honest read on PMF (from Tab 06)
The engine **works** and the self-disclosed caveats are a genuine differentiator for a risk buyer. But this artifact validates **capability, not willingness to pay**. Before taking it to Morpho:
1. **Gate the archetype model** away from protocol-scoped runs — it would embarrass you live.
2. **Narrow to the risk wedge** (withdrawal-concentration + revert forensics for curators). Usage/flow largely duplicates Morpho's own dashboards + DefiLlama; behavior and risk are where you're not commoditized.
3. **Re-run over a 30–90 day window spanning a stress event.** A risk product proves itself the day something breaks; a calm 6.5-day slice can't close a risk-team budget.

---

## Notes
- **Not in the upload set:** `wallet_intel_brief.md` and `ai_analyst_prompt.md` were referenced (in the pitch context and inside `wallet_analytics.html`) but weren't provided, and `registry_candidates.yaml` was uploaded but not needed for this dashboard. Nothing here depends on them.
- **Tech:** vanilla HTML/CSS/JS, no libraries or network calls. Bars/columns are hand-built so it renders offline and prints cleanly. Keyboard-accessible tabs (arrow keys), visible focus, reduced-motion respected, responsive to mobile.
- To change figures, edit the data arrays at the bottom of the `<script>` block — everything else derives from them.
