import { timingSafeEqual } from "node:crypto";

export const SESSION_COOKIE = "sentinel_session";
export const CSRF_COOKIE = "sentinel_csrf";

export function readCookie(request: Request, name: string): string | undefined {
  const prefix = `${name}=`;
  const value = request.headers
    .get("cookie")
    ?.split(";")
    .map((part) => part.trim())
    .find((part) => part.startsWith(prefix))
    ?.slice(prefix.length);
  if (!value) return undefined;
  try {
    return decodeURIComponent(value);
  } catch {
    return undefined;
  }
}

// Explicit opt-in for local HTTP development. Even when enabled, plain HTTP is
// only accepted for loopback hosts; remote hosts and HTTPS proxies keep the
// production HTTPS requirement. The flag alone never relaxes remote origins.
export function allowLocalHttpDev(): boolean {
  const flag = process.env.SENTINEL_ALLOW_HTTP_LOCAL?.trim().toLowerCase();
  return flag === "1" || flag === "true" || flag === "yes";
}

function hostnameOf(hostHeader: string | undefined): string | null {
  const host = hostHeader?.split(",")[0]?.trim();
  if (!host) return null;
  try {
    return new URL(`http://${host}`).hostname.toLowerCase();
  } catch {
    return null;
  }
}

export function isLoopbackHost(hostHeader: string | undefined): boolean {
  const hostname = hostnameOf(hostHeader);
  return hostname === "localhost" || hostname === "127.0.0.1" || hostname === "::1" || hostname === "[::1]";
}

export function isSameOrigin(request: Request): boolean {
  const origin = request.headers.get("origin");
  if (!origin) return false;
  try {
    const parsedOrigin = new URL(origin);
    const forwardedHost = request.headers.get("x-forwarded-host")?.split(",")[0].trim();
    const requestHost = forwardedHost || request.headers.get("host") || new URL(request.url).host;
    const forwardedProto = request.headers.get("x-forwarded-proto")?.split(",")[0].trim();
    if (parsedOrigin.host.toLowerCase() !== requestHost.toLowerCase()) return false;
    if (forwardedProto && parsedOrigin.protocol !== `${forwardedProto}:`) return false;
    if (parsedOrigin.protocol === "https:") return true;
    if (parsedOrigin.protocol !== "http:") return false;
    if (process.env.NODE_ENV !== "production") return true;
    return allowLocalHttpDev()
      && isLoopbackHost(requestHost)
      && isLoopbackHost(parsedOrigin.hostname);
  } catch {
    return false;
  }
}

export function hasValidCsrf(request: Request): boolean {
  const cookie = readCookie(request, CSRF_COOKIE);
  const header = request.headers.get("x-csrf-token");
  if (!cookie || !header) return false;
  const cookieBytes = Buffer.from(cookie);
  const headerBytes = Buffer.from(header);
  return cookieBytes.length === headerBytes.length && timingSafeEqual(cookieBytes, headerBytes);
}
