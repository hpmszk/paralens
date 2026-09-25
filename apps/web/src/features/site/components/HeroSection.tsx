import Link from "next/link";
import HeroModel from "./HeroModel";

export function HeroSection() {
  return (
    <section className="relative h-full w-full">
      <HeroModel>
        <div className="z-10 mx-auto flex w-full max-w-4xl flex-1 flex-col items-center justify-center px-6 text-center">
          <h1 className="font-heading mb-6 text-5xl leading-[1.05] md:text-7xl">
            Onchain data,
            <br />
            without ambiguity.
          </h1>
          <p className="mb-10 max-w-2xl text-lg text-muted-foreground md:text-xl">
            Every transaction reconstructed from its trace. Every incentive dollar traced to the
            capital it bought.
          </p>
          <div className="pointer-events-auto flex flex-wrap items-center justify-center gap-3">
            <Link href="/txn" className="btn btn-primary">
              Explore a transaction
            </Link>
            <Link href="/products/incentives" className="btn btn-secondary">
              Incentive efficiency
            </Link>
          </div>
        </div>
      </HeroModel>
    </section>
  );
}
