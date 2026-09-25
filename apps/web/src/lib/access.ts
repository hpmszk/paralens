/**
 * Names shared by `proxy.ts` (which sets them) and the pages that read them.
 *
 * A program report is served on `<slug>.paralens.ai` and opened with a share
 * key. The key arrives once as `?k=`, is moved into an httpOnly cookie, and is
 * then only ever sent server-to-server to the incentives API, which decides
 * what the key may read. Nothing here grants access by itself.
 */

/** Hosts that can never be a program. Mirrors `RESERVED_SLUGS` in `crates/incentives/src/program.rs`. */
export const RESERVED_SUBDOMAINS = new Set([
  "www",
  "api",
  "app",
  "docs",
  "staging",
  "admin",
  "incentives",
  "p",
  "mail",
  "status",
]);

/** A DNS label of 2-40 chars; the same rule as `validate_slug`. */
export const PROGRAM_SLUG = /^[a-z0-9](?:[a-z0-9-]{0,38}[a-z0-9])$/;

/** Query parameter a share link carries its key in. */
export const SHARE_PARAM = "k";
/** Query parameter that unlocks the operator explorer. */
export const ADMIN_PARAM = "admin";
export const ADMIN_COOKIE = "pl_admin";

export function shareCookie(slug: string): string {
  return `pl_share_${slug}`;
}

/**
 * Request header carrying the path prefix program links resolve under: empty
 * on a program's own host, `/p/<slug>` when reached by path. Always set by the
 * proxy, overwriting anything a client sent.
 */
export const BASE_HEADER = "x-pl-program-base";

export const SHARE_COOKIE_MAX_AGE = 60 * 60 * 24 * 90;
