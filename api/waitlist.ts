import type { VercelRequest, VercelResponse } from "@vercel/node";
import { eq } from "drizzle-orm";
import { drizzle } from "drizzle-orm/postgres-js";
import { pgTable, serial, text, timestamp } from "drizzle-orm/pg-core";
import postgres from "postgres";
import { z } from "zod";

/**
 * Must stay aligned with `db/schema.ts` (used by Drizzle Kit).
 * Vercel serverless only ships `api/` — do not import from `../db/`.
 */
const waitlist = pgTable("waitlist", {
  id: serial("id").primaryKey(),
  email: text("email").notNull().unique(),
  createdAt: timestamp("created_at", { withTimezone: true }).notNull().defaultNow(),
});

const drizzleSchema = { waitlist };

const bodySchema = z.object({
  email: z.string().email(),
});

export type JoinWaitlistResult =
  | { status: 201; body: { message: string } }
  | { status: 400; body: { error: string } }
  | { status: 409; body: { error: string } }
  | { status: 500; body: { error: string } }
  | { status: 503; body: { error: string } };

/** Shared by Vercel and local Vite dev middleware — single file, no repo imports outside `api/`. */
export async function joinWaitlistFromBody(body: unknown): Promise<JoinWaitlistResult> {
  const parsed = bodySchema.safeParse(body);
  if (!parsed.success) {
    return { status: 400, body: { error: "Invalid email address" } };
  }

  const url = process.env.DATABASE_URL;
  if (!url) {
    return { status: 500, body: { error: "Server is not configured with a database." } };
  }

  const email = parsed.data.email.toLowerCase();
  const sql = postgres(url, { max: 1, prepare: false, idle_timeout: 20, connect_timeout: 10 });
  const db = drizzle(sql, { schema: drizzleSchema });

  try {
    const existing = await db
      .select()
      .from(waitlist)
      .where(eq(waitlist.email, email))
      .limit(1);

    if (existing.length > 0) {
      return { status: 409, body: { error: "This email is already on the waitlist" } };
    }

    await db.insert(waitlist).values({ email });
    return { status: 201, body: { message: "You're on the list. We'll be in touch." } };
  } catch (err) {
    const code =
      typeof err === "object" && err !== null && "code" in err ? (err as { code: string }).code : undefined;
    if (code === "23505") {
      return { status: 409, body: { error: "This email is already on the waitlist" } };
    }
    if (code === "42P01") {
      console.error(
        "waitlist table missing — run `npm run db:push` or execute `db/init-waitlist.sql` in Supabase SQL Editor",
      );
      return {
        status: 503,
        body: {
          error:
            "Database is not ready yet. Create the waitlist table: run `npm run db:push`, or open `db/init-waitlist.sql` in the Supabase SQL Editor.",
        },
      };
    }
    console.error("waitlist insert failed", err);
    return { status: 500, body: { error: "Something went wrong. Please try again." } };
  } finally {
    await sql.end({ timeout: 5 });
  }
}

export default async function handler(req: VercelRequest, res: VercelResponse) {
  if (req.method !== "POST") {
    res.status(405).json({ error: "Method not allowed" });
    return;
  }

  const result = await joinWaitlistFromBody(req.body);
  res.status(result.status).json(result.body);
}
