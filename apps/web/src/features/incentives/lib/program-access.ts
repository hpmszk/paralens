import "server-only";
import { cookies, headers } from "next/headers";
import { notFound } from "next/navigation";
import { BASE_HEADER, shareCookie } from "@/lib/access";
import { programApi } from "./api";

/**
 * What a program page needs before it reads anything: the API client narrowed
 * to this program by its share key, and the prefix its links resolve under.
 *
 * No cookie is the same 404 as a wrong key or an unknown program — the page
 * never says which, so a guessed subdomain learns nothing.
 */
export async function programAccess(slug: string) {
  const key = (await cookies()).get(shareCookie(slug))?.value;
  if (!key) notFound();
  const base = (await headers()).get(BASE_HEADER) ?? `/p/${slug}`;
  return { client: programApi({ slug, key }), base };
}
