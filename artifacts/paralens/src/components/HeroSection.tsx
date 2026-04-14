import HeroModel from "./HeroModel";

export function HeroSection() {
  return (
    <section className="relative w-full h-screen min-h-[100dvh]">
      <HeroModel>
        <div className="flex flex-col items-center justify-center flex-1 w-full max-w-7xl mx-auto px-6 z-10 text-center">
          <h1 className="text-5xl md:text-7xl font-bold tracking-tight text-white mb-6">
            Onchain data, <br />
            Without ambiguity.
          </h1>
          <p className="text-lg md:text-xl text-muted-foreground max-w-2xl font-mono">
            One transaction. One result.
          </p>
        </div>
      </HeroModel>
    </section>
  );
}
