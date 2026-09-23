import type { NextConfig } from "next";

const config: NextConfig = {
  reactStrictMode: true,
  // The run explorer reads a Rust API that is not part of this build, so
  // nothing here is statically prerenderable at build time.
  output: "standalone",
};

export default config;
