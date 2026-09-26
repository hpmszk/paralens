const PRODUCTS = [
  {
    label: "Transaction intelligence",
    title: "What a transaction actually did.",
    body: "Reconstructs any EVM transaction from its trace and classifies what happened — swap, MEV bundle, lending, liquidation, bridge — with attribution and transaction-local economics.",
    links: [
      { href: "/txn", label: "Transaction explorer" },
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
      className="relative w-full min-h-screen flex items-center px-6 pb-16 pt-28"
    >
      <div className="max-w-6xl w-full mx-auto">
        <p className="text-label mb-4">Products</p>
        <h2 className="text-3xl md:text-5xl font-heading mb-12">
          One engine. Two questions it answers.
        </h2>
        <div className="grid md:grid-cols-2 gap-px bg-border border border-border">
          {PRODUCTS.map((product) => (
            <article key={product.label} className="bg-background p-8 flex flex-col gap-5">
              <p className="text-label">{product.label}</p>
              <h3 className="text-2xl font-heading">{product.title}</h3>
              <p className="text-muted-foreground leading-relaxed flex-1">{product.body}</p>
              <div className="flex gap-3 flex-wrap">
                {product.links.map((link) => (
                  <a key={link.href} href={link.href} className="btn-ghost-outline">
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
