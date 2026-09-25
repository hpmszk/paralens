const PRODUCTS = [
  {
    label: "Transaction intelligence",
    title: "What a transaction actually did.",
    body: "Reconstructs any EVM transaction from its trace and classifies what happened — swap, MEV bundle, lending, liquidation, bridge — with attribution and transaction-local economics.",
    links: [
      { href: "/txn", label: "Try it" },
      { href: "/docs", label: "API docs" },
    ],
  },
  {
    label: "Incentive efficiency",
    title: "What your incentive spend bought.",
    body: "Measures the equity underneath every rewarded position, the leverage on top of it, and what each dollar of rewards cost per dollar of real capital — against every other program, from chain state.",
    links: [{ href: "/products/incentives", label: "How it works" }],
  },
] as const;

export function ProductsSection() {
  return (
    <section
      id="products"
      className="relative w-full border-t border-border px-6 py-24"
    >
      <div className="max-w-6xl w-full mx-auto">
        <p className="text-label mb-4">Products</p>
        <h2 className="font-heading mb-12 text-4xl md:text-5xl">
          One engine. Two questions it answers.
        </h2>
        <div className="grid gap-4 md:grid-cols-2">
          {PRODUCTS.map((product) => (
            <article
              key={product.label}
              className="flex flex-col gap-4 rounded-xl border border-border bg-card p-8 transition-colors hover:border-input"
            >
              <p className="text-label">{product.label}</p>
              <h3 className="font-heading text-2xl">{product.title}</h3>
              <p className="text-muted-foreground leading-relaxed flex-1">{product.body}</p>
              <div className="flex gap-3 flex-wrap">
                {product.links.map((link) => (
                  <a key={link.href} href={link.href} className="btn btn-secondary btn-sm">
                    {link.label}
                  </a>
                ))}
              </div>
            </article>
          ))}
        </div>
      </div>
    </section>
  );
}
