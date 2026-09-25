import type { Metadata } from "next";
import { NavBar } from "@/features/site/components/NavBar";
import { ReportRequestForm } from "@/features/site/components/ReportRequestForm";
import { SiteFooter } from "@/features/site/components/SiteFooter";

export const metadata: Metadata = {
  title: "Incentive efficiency — Paralens",
  description:
    "What incentive spend actually bought: the equity under every rewarded position, the leverage on top of it, and the cost per dollar of real capital, measured from chain state.",
};

const STEPS = [
  {
    title: "Reconstruct every rewarded position",
    body: "From the reward distribution and chain state at pinned blocks: what each recipient held, what it borrowed, how close it sat to liquidation.",
  },
  {
    title: "Measure the equity underneath",
    body: "Separate the capital a program attracted from the leverage stacked on it. A position ten times its equity is a different purchase from one that is all equity.",
  },
  {
    title: "Price it against the field",
    body: "Annualized spend per dollar of measured equity, beside the same measurement for every other program — the comparison an advertised APR cannot make.",
  },
  {
    title: "Follow the capital after rewards stop",
    body: "Once a campaign ends, the same recipients are read again: what stayed, what left, and what the incentive rented rather than bought.",
  },
];

export default function IncentivesProductPage() {
  return (
    <main className="min-h-screen bg-background">
      <NavBar />
      <section className="max-w-5xl mx-auto px-6 pt-36 pb-24">
        <p className="text-label mb-4">Incentive efficiency</p>
        <h1 className="font-heading mb-6 max-w-4xl text-5xl leading-[1.05] md:text-6xl">
          What your incentive spend actually bought.
        </h1>
        <p className="text-lg text-muted-foreground max-w-3xl mb-16">
          An advertised APR says what a program pays. It does not say what it paid for. We
          reconstruct each completed incentive window from chain state and report the equity
          behind the rewarded positions, the leverage on top of it, and the cost per dollar of
          real capital — every figure with its bound, every withheld figure with its reason.
        </p>

        <ol className="mb-20 grid gap-4 md:grid-cols-2">
          {STEPS.map((step, index) => (
            <li key={step.title} className="rounded-xl border border-border bg-card p-8">
              <p className="text-label mb-3">0{index + 1}</p>
              <h2 className="font-heading mb-3 text-xl">{step.title}</h2>
              <p className="text-muted-foreground leading-relaxed">{step.body}</p>
            </li>
          ))}
        </ol>

        <h2 className="font-heading mb-3 text-2xl md:text-3xl">Get your program&rsquo;s report</h2>
        <p className="text-muted-foreground mb-6 max-w-3xl">
          Reports are private: each program gets its own link, readable only by the people it is
          sent to.
        </p>
        <ReportRequestForm />
      </section>
      <SiteFooter />
    </main>
  );
}
