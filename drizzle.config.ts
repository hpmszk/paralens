import { config } from "dotenv";
import { defineConfig } from "drizzle-kit";

config({ path: ".env.local" });
config({ path: ".env" });

/**
 * Use Supabase **direct** connection (port 5432) for migrations when possible.
 * Pooler URLs (6543) can fail or behave oddly with `drizzle-kit push`.
 * Set `DIRECT_URL` in `.env.local`; falls back to `DATABASE_URL`.
 */
const url = process.env.DIRECT_URL ?? process.env.DATABASE_URL;
if (!url) {
  throw new Error("Set DIRECT_URL or DATABASE_URL for Drizzle Kit (see .env.example).");
}

export default defineConfig({
  schema: "./db/schema.ts",
  out: "./drizzle/migrations",
  dialect: "postgresql",
  dbCredentials: {
    url,
  },
});
