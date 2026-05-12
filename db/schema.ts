import { pgTable, serial, text, timestamp } from "drizzle-orm/pg-core";

/**
 * Source of truth for Drizzle Kit (`npm run db:push`).
 * Keep columns in sync with the inline table in `api/waitlist.ts` (Vercel does not ship `db/` to the function).
 */
export const waitlist = pgTable("waitlist", {
  id: serial("id").primaryKey(),
  email: text("email").notNull().unique(),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
});
