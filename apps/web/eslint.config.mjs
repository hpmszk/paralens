import { defineConfig, globalIgnores } from "eslint/config";
import nextVitals from "eslint-config-next/core-web-vitals";
import nextTs from "eslint-config-next/typescript";

export default defineConfig([
  ...nextVitals,
  ...nextTs,
  {
    // React-Compiler rules introduced with eslint-plugin-react-hooks 6. The
    // chart tooltips return `{ ref, state }` from one hook, which `refs` reads
    // as a ref access on every property; the access gate's refresh-on-mount is
    // what `set-state-in-effect` flags. Kept visible as warnings rather than
    // errors until those components are restructured.
    rules: {
      "react-hooks/refs": "warn",
      "react-hooks/immutability": "warn",
      "react-hooks/set-state-in-effect": "warn",
    },
  },
  globalIgnores([".next/**", "node_modules/**", "next-env.d.ts", "public/**"]),
]);
