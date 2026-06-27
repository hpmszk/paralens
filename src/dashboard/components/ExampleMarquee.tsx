"use client";

import { useRouter } from "next/navigation";
import { exampleRows, examples, type ExampleTx } from "@/dashboard/lib/examples";
import { txHashPath } from "@/dashboard/lib/format";
import { accentClass } from "@/dashboard/lib/view-profile";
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
  const accent = example.accent;

  return (
    <button
      type="button"
      aria-hidden={duplicate || undefined}
      tabIndex={duplicate ? -1 : undefined}
      onClick={() => onSelect(example.hash)}
      className={cn(
        "example-marquee-card w-[13.75rem] shrink-0 border p-3.5 text-left transition hover:-translate-y-0.5",
        duplicate && "example-marquee-card-duplicate",
        accent
          ? cn(accentClass(accent, "border"), accentClass(accent, "bg"), "hover:brightness-110")
          : "border-white/10 bg-white/[0.04] hover:border-pl-purple/45 hover:bg-white/[0.07]",
      )}
    >
      <div className={cn("text-sm font-medium", accent ? accentClass(accent, "text") : "text-white")}>
        {example.label}
      </div>
      <div className="mt-1 text-xs leading-5 text-pl-muted">{example.description}</div>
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
    <div data-hero className="example-marquee relative mx-auto mt-6 w-full max-w-3xl">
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
