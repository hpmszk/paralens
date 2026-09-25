"use client";

import { useRouter } from "next/navigation";
import { exampleCategoryLabel, exampleRows, examples, type ExampleTx } from "@/features/txn/lib/examples";
import { shortAddress, txHashPath } from "@/features/txn/lib/format";
import { cn } from "@/lib/utils";

const ROW_DURATIONS = ["82s", "96s", "74s"] as const;

function ExampleCard({
  example,
  duplicate,
  onSelect,
}: {
  example: ExampleTx;
  duplicate?: boolean;
  onSelect: (hash: string) => void;
}) {
  return (
    <button
      type="button"
      aria-hidden={duplicate || undefined}
      tabIndex={duplicate ? -1 : undefined}
      onClick={() => onSelect(example.hash)}
      className={cn(
        "example-marquee-card group w-[14.25rem] shrink-0 border border-white/10 bg-black/25 p-3.5 text-left transition",
        "hover:border-white/20 hover:bg-white/[0.035]",
        example.featured && "border-white/15 bg-white/[0.03]",
        duplicate && "example-marquee-card-duplicate",
      )}
    >
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="text-[11px] uppercase font-mono tracking-[0.04em] text-pl-muted">
          {exampleCategoryLabel(example.category)}
        </span>
        <span className="font-mono text-[11px] text-white/25 transition group-hover:text-white/40">
          {shortAddress(example.hash, 8, 6)}
        </span>
      </div>
      <div className="text-sm font-medium leading-5 text-white/90">{example.label}</div>
      <div className="mt-1.5 text-xs leading-5 text-pl-muted">{example.description}</div>
    </button>
  );
}

function ExampleRow({
  row,
  reverse,
  duration,
  onSelect,
}: {
  row: ExampleTx[];
  reverse?: boolean;
  duration: string;
  onSelect: (hash: string) => void;
}) {
  const track = [...row, ...row];

  return (
    <div className="example-marquee-viewport overflow-hidden py-0.5">
      <div
        className={cn("example-marquee-track flex w-max gap-2.5", reverse && "example-marquee-track-reverse")}
        style={{ animationDuration: duration }}
      >
        {track.map((example, index) => (
          <ExampleCard
            key={`${example.hash}-${index}`}
            example={example}
            duplicate={index >= row.length}
            onSelect={onSelect}
          />
        ))}
      </div>
    </div>
  );
}

export function ExampleMarquee() {
  const router = useRouter();
  const rows = exampleRows(examples);

  function onSelect(hash: string) {
    router.push(txHashPath(hash));
  }

  return (
    <div data-hero className="example-marquee relative mx-auto mt-8 w-full max-w-3xl text-left">
      <p className="mb-3 text-center text-[11px] uppercase font-mono tracking-[0.04em] text-pl-muted">
        Corpus fixtures · Ethereum mainnet
      </p>

      <div
        aria-hidden
        className="example-marquee-edge example-marquee-edge-left pointer-events-none absolute inset-y-0 left-0 z-10"
      />
      <div
        aria-hidden
        className="example-marquee-edge example-marquee-edge-right pointer-events-none absolute inset-y-0 right-0 z-10"
      />

      <div className="flex flex-col gap-2.5">
        {rows.map((row, index) => (
          <ExampleRow
            key={index}
            row={row}
            reverse={index % 2 === 1}
            duration={ROW_DURATIONS[index] ?? "85s"}
            onSelect={onSelect}
          />
        ))}
      </div>
    </div>
  );
}
