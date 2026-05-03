export function ApiSection() {
  return (
    <section id="api" className="w-full py-32 bg-background z-30 relative">
      <div className="max-w-7xl mx-auto px-6">
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-16 items-center">
          <div>
            <h2 className="text-4xl font-extralight mb-6 text-primary">Built for systems,<br/>not dashboards.</h2>
            <p className="text-lg text-muted-foreground mb-8">
              Paralens guarantees determinism, completeness, and execution-consistency. We deliver raw truth through a strictly typed API.
            </p>
            <ul className="space-y-4 font-mono text-sm text-muted-foreground">
              <li className="flex items-center gap-3"><span className="text-primary">✓</span> Deterministic</li>
              <li className="flex items-center gap-3"><span className="text-primary">✓</span> Complete</li>
              <li className="flex items-center gap-3"><span className="text-primary">✓</span> Execution-consistent</li>
            </ul>
          </div>

          <div className="bg-card border border-border p-8 rounded-none font-mono text-sm overflow-x-auto shadow-2xl">
            <div className="text-muted-foreground mb-4">GET /v1/tx/{"{hash}"}/movements</div>
            <pre className="text-primary"><code>{`{
  "movements": [...],
  "execution_order": "deterministic",
  "classification": "context-aware",
  "metadata": {
    "trace_depth": 4,
    "delegate_count": 2
  }
}`}</code></pre>
          </div>
        </div>
      </div>
    </section>
  );
}
