import { createHash, timingSafeEqual } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";
import {
  ADMIN_COOKIE,
  ADMIN_PARAM,
  BASE_HEADER,
  PROGRAM_SLUG,
  RESERVED_SUBDOMAINS,
  SHARE_COOKIE_MAX_AGE,
  SHARE_PARAM,
  shareCookie,
} from "@/lib/access";

/**
 * Host routing and access, in front of every page.
 *
 *   paralens.ai, www            the landing site and /txn, untouched
 *   <slug>.paralens.ai          rewritten to /p/<slug>/…  (a program report)
 *   <slug>.localhost            the same, for local development
 *   /p/<slug>/…                 the same report by path (previews, localhost)
 *   /incentives/…               the operator explorer, behind INCENTIVES_ADMIN_KEY
 *
 * The proxy only moves credentials into cookies and routes. Whether a share
 * key opens a program is decided by the incentives API on every read.
 */

const ROOT_DOMAIN = (process.env.PARALENS_ROOT_DOMAIN ?? "paralens.ai").toLowerCase();

const NOINDEX = "noindex, nofollow, noarchive";

export function programFromHost(host: string | null): string | null {
  if (!host) return null;
  const name = host.split(":")[0].toLowerCase();
  for (const suffix of [`.${ROOT_DOMAIN}`, ".localhost"]) {
    if (!name.endsWith(suffix)) continue;
    const label = name.slice(0, -suffix.length);
    if (PROGRAM_SLUG.test(label) && !RESERVED_SUBDOMAINS.has(label)) return label;
  }
  return null;
}

/** 404 through the app's own not-found page, without revealing why. */
function hidden(request: NextRequest) {
  const response = NextResponse.rewrite(new URL("/404", request.url), { status: 404 });
  response.headers.set("X-Robots-Tag", NOINDEX);
  return response;
}

/** Move a credential from the query string into a cookie and reload without it. */
function exchange(request: NextRequest, param: string, cookie: string) {
  const clean = request.nextUrl.clone();
  const value = clean.searchParams.get(param) ?? "";
  clean.searchParams.delete(param);
  const response = NextResponse.redirect(clean, 303);
  response.cookies.set(cookie, value, {
    httpOnly: true,
    secure: request.nextUrl.protocol === "https:",
    sameSite: "lax",
    path: "/",
    maxAge: SHARE_COOKIE_MAX_AGE,
  });
  // The key is in this URL; keep it out of any Referer and any index.
  response.headers.set("Referrer-Policy", "no-referrer");
  response.headers.set("X-Robots-Tag", NOINDEX);
  return response;
}

function serveProgram(request: NextRequest, slug: string, rest: string, base: string) {
  if (!PROGRAM_SLUG.test(slug) || RESERVED_SUBDOMAINS.has(slug)) return hidden(request);
  if (request.nextUrl.searchParams.has(SHARE_PARAM)) {
    return exchange(request, SHARE_PARAM, shareCookie(slug));
  }

  const forwarded = new Headers(request.headers);
  forwarded.set(BASE_HEADER, base);

  const response =
    base === ""
      ? NextResponse.rewrite(
          new URL(`/p/${slug}${rest === "/" ? "" : rest}${request.nextUrl.search}`, request.url),
          { request: { headers: forwarded } },
        )
      : NextResponse.next({ request: { headers: forwarded } });
  response.headers.set("X-Robots-Tag", NOINDEX);
  response.headers.set("Referrer-Policy", "no-referrer");
  return response;
}

function sameSecret(presented: string, expected: string): boolean {
  const a = createHash("sha256").update(presented).digest();
  const b = createHash("sha256").update(expected).digest();
  return timingSafeEqual(a, b);
}

function gateExplorer(request: NextRequest) {
  const expected = process.env.INCENTIVES_ADMIN_KEY;
  if (!expected) {
    // Unset means local development. In production an unset key must not
    // leave every program's runs readable.
    return process.env.NODE_ENV === "production" ? hidden(request) : NextResponse.next();
  }
  const offered = request.nextUrl.searchParams.get(ADMIN_PARAM);
  if (offered !== null) {
    return sameSecret(offered, expected)
      ? exchange(request, ADMIN_PARAM, ADMIN_COOKIE)
      : hidden(request);
  }
  const cookie = request.cookies.get(ADMIN_COOKIE)?.value;
  if (!cookie || !sameSecret(cookie, expected)) return hidden(request);
  const response = NextResponse.next();
  response.headers.set("X-Robots-Tag", NOINDEX);
  return response;
}

export function proxy(request: NextRequest) {
  const { pathname } = request.nextUrl;

  const hostProgram = programFromHost(request.headers.get("host"));
  if (hostProgram) return serveProgram(request, hostProgram, pathname, "");

  const byPath = pathname.match(/^\/p\/([^/]+)(\/.*)?$/);
  if (byPath) return serveProgram(request, byPath[1], byPath[2] ?? "/", `/p/${byPath[1]}`);

  if (pathname === "/incentives" || pathname.startsWith("/incentives/")) {
    return gateExplorer(request);
  }
  return NextResponse.next();
}

export const config = {
  // Everything but build assets, route handlers and public files.
  matcher: ["/((?!_next/|api/|favicon|fonts/|paralens-logo|survay).*)"],
};
