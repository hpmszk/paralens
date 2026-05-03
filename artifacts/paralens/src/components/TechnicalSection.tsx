export function TechnicalSection() {
  return (
    <section id="technical" className="w-full py-32 bg-background border-t border-border z-30 relative">
      <div className="max-w-7xl mx-auto px-6">
        <div className="mb-24 max-w-3xl">
          <h2 className="text-4xl font-extralight mb-6 text-primary">Correctness is the product.</h2>
          <p className="text-xl text-muted-foreground">
            Most data pipelines are wrong. Not slightly wrong — structurally wrong.
          </p>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-12 border-t border-b border-border py-16">
          <div className="space-y-4">
            <h3 className="text-lg font-mono font-extralight text-primary">01 / Classification</h3>
            <p className="text-muted-foreground leading-relaxed">
              Deterministic, no ambiguity. We do not rely on probabilistic clustering.
            </p>
          </div>
          <div className="space-y-4">
            <h3 className="text-lg font-mono font-extralight text-primary">02 / Ordering</h3>
            <p className="text-muted-foreground leading-relaxed">
              Exact execution order. Nothing is reordered based on block timestamps or log indexes alone.
            </p>
          </div>
          <div className="space-y-4">
            <h3 className="text-lg font-mono font-extralight text-primary">03 / Models</h3>
            <p className="text-muted-foreground leading-relaxed">
              Execution-aware. Built on trace-level execution flow, not built on fragile log signatures.
            </p>
          </div>
        </div>

        <div className="mt-24">
          <h3 className="text-sm font-mono text-muted-foreground uppercase tracking-widest mb-8">Pipeline Concept</h3>
          <div className="flex flex-col md:flex-row items-center gap-6 font-mono text-sm">
            <div className="px-8 py-4 border border-border bg-card">EXECUTION</div>
            <div className="text-muted-foreground">→</div>
            <div className="px-8 py-4 border border-border bg-card">CLASSIFICATION</div>
            <div className="text-muted-foreground">→</div>
            <div className="px-8 py-4 border border-border bg-card">ORDERING</div>
          </div>
        </div>
      </div>
    </section>
  );
}
