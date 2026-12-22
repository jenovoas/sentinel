import assert from "node:assert/strict";
import test from "node:test";
import "./server-test-hooks.mts";
import { isSameOrigin } from "../src/lib/server/security.ts";
import {
  describeAiError,
  parseAnomaliesFeed,
  parseDashboardStatus,
  parseFailSafeStatus,
  parseMetricsRecent,
  parseStorageSummary,
} from "../src/lib/contracts.ts";

const { shouldUseSecureCookies } = await import("../src/lib/server/session.ts");
const { POST: logoutPost } = await import("../src/app/api/auth/logout/route.ts");

function withEnv(overrides: Record<string, string | undefined>, run: () => void | Promise<void>) {
  const previous: Record<string, string | undefined> = {};
  for (const key of Object.keys(overrides)) {
    previous[key] = process.env[key];
    if (overrides[key] === undefined) delete process.env[key];
    else process.env[key] = overrides[key];
  }
  return Promise.resolve().then(run).finally(() => {
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  });
}

function localRequest(origin = "http://127.0.0.1:3000", host = "127.0.0.1:3000") {
  return new Request("http://127.0.0.1:3000/api/auth/login", {
    headers: { origin, host },
  });
}

test("HTTP same-origin in production requires the explicit local flag and a loopback host", async () => {
  await withEnv({ NODE_ENV: "production", SENTINEL_ALLOW_HTTP_LOCAL: undefined }, async () => {
    assert.equal(isSameOrigin(localRequest()), false);
    await withEnv({ SENTINEL_ALLOW_HTTP_LOCAL: "1" }, async () => {
      assert.equal(isSameOrigin(localRequest()), true);
      assert.equal(isSameOrigin(localRequest("http://localhost:3000", "localhost:3000")), true);
      assert.equal(isSameOrigin(localRequest("http://127.0.0.1:3000", "sentinel.example")), false);
      assert.equal(isSameOrigin(localRequest("http://attacker.example", "127.0.0.1:3000")), false);
      const remote = new Request("http://sentinel.example/api/auth/login", {
        headers: { origin: "http://sentinel.example", host: "sentinel.example" },
      });
      assert.equal(isSameOrigin(remote), false);
      const https = new Request("https://sentinel.example/api/auth/login", {
        headers: { origin: "https://sentinel.example", host: "sentinel.example" },
      });
      assert.equal(isSameOrigin(https), true);
    });
  });
});

test("Secure cookies stay enabled remotely and relax only for flagged loopback HTTP", async () => {
  await withEnv({ NODE_ENV: "production", SENTINEL_ALLOW_HTTP_LOCAL: undefined }, async () => {
    assert.equal(shouldUseSecureCookies(localRequest()), true);
    await withEnv({ SENTINEL_ALLOW_HTTP_LOCAL: "1" }, async () => {
      assert.equal(shouldUseSecureCookies(localRequest()), false);
      const remote = new Request("http://sentinel.example/api/auth/login", {
        headers: { host: "sentinel.example" },
      });
      assert.equal(shouldUseSecureCookies(remote), true);
      const forwardedHttps = new Request("http://127.0.0.1:3000/api/auth/login", {
        headers: { host: "127.0.0.1:3000", "x-forwarded-proto": "https" },
      });
      assert.equal(shouldUseSecureCookies(forwardedHttps), true);
    });
  });
});

test("Logout clears session and CSRF cookies on valid same-origin local HTTP requests", async () => {
  await withEnv({ NODE_ENV: "production", SENTINEL_ALLOW_HTTP_LOCAL: "1" }, async () => {
    const valid = await logoutPost(new Request("http://127.0.0.1:3000/api/auth/logout", {
      method: "POST",
      headers: {
        origin: "http://127.0.0.1:3000",
        host: "127.0.0.1:3000",
        cookie: "sentinel_session=token; sentinel_csrf=csrf-ok",
        "x-csrf-token": "csrf-ok",
      },
    }));
    assert.equal(valid.status, 200);
    const setCookies = valid.headers.getSetCookie();
    assert.ok(setCookies.some((cookie) => cookie.startsWith("sentinel_session=;") && /Max-Age=0/i.test(cookie)));
    assert.ok(setCookies.some((cookie) => cookie.startsWith("sentinel_csrf=;") && /Max-Age=0/i.test(cookie)));
    assert.ok(setCookies.every((cookie) => !/;\s*Secure/i.test(cookie)));

    const crossOrigin = await logoutPost(new Request("http://127.0.0.1:3000/api/auth/logout", {
      method: "POST",
      headers: {
        origin: "http://attacker.example",
        host: "127.0.0.1:3000",
        cookie: "sentinel_session=token; sentinel_csrf=csrf-ok",
        "x-csrf-token": "csrf-ok",
      },
    }));
    assert.equal(crossOrigin.status, 403);
    assert.equal(crossOrigin.headers.getSetCookie().length, 0);
  });
});

test("Fail-safe parser accepts legacy and extended payloads without throwing", () => {
  const legacy = parseFailSafeStatus({
    status: "initializing",
    active_playbooks: 6,
    success_rate_30d: 0,
    total_executions: 0,
  });
  assert.equal(legacy.available, null);
  assert.equal(legacy.qhcSync, null);
  assert.equal(legacy.activePlaybooks, 6);

  const extended = parseFailSafeStatus({
    available: true,
    status: "healthy",
    qhc_sync: { connected: true, stale: false, tick: 42 },
    playbook_metrics_available: true,
    execution_history_available: false,
  });
  assert.equal(extended.available, true);
  assert.deepEqual(extended.qhcSync, { connected: true, stale: false, tick: 42 });
  assert.equal(extended.playbookMetricsAvailable, true);
  assert.equal(parseFailSafeStatus(null).qhcSync, null);
});

test("Dashboard parser preserves legacy db fields and reads the new database block", () => {
  const legacy = parseDashboardStatus({
    db_health: { status: "healthy" },
    db_stats: { connections_total: 8, connections_active: 2, locks: 39, db_size_bytes: 1024 },
    db_activity: [{ pid: 1, user: "postgres", state: "active", wait_event: "", duration_seconds: 1.2, query: "SELECT 1" }],
    system: { cpu_percent: 12, mem_percent: 34, disk_percent: 56 },
    gpu: { available: false },
  });
  assert.equal(legacy.database, null);
  assert.equal(legacy.dbHealthStatus, "healthy");
  assert.equal(legacy.dbStats?.connections_active, 2);
  assert.equal(legacy.dbActivity?.[0].pid, 1);

  const extended = parseDashboardStatus({
    database: { available: true, status: "healthy", type: "postgresql", host: "database" },
    db_health: { status: "healthy" },
  });
  assert.deepEqual(extended.database, { available: true, status: "healthy", type: "postgresql", host: "database" });
  assert.equal(parseDashboardStatus(undefined).database, null);
});

test("Metrics and storage parsers use new fields and stay honest when absent", () => {
  const legacyMetrics = parseMetricsRecent({
    available: true,
    count: 2,
    samples: [
      { sampled_at: "2026-01-01T00:00:00Z", cpu_percent: 10 },
      { sampled_at: "2026-01-01T00:01:00Z", cpu_percent: 20 },
    ],
  });
  assert.equal(legacyMetrics.sampleCount, 2);
  assert.equal(legacyMetrics.persisted, null);
  assert.equal(legacyMetrics.retentionCapacity, null);
  assert.equal(legacyMetrics.samples.length, 2);

  const extendedMetrics = parseMetricsRecent({
    available: true,
    persisted: true,
    sample_count: 500,
    retention_capacity: 1000,
    samples: [],
  });
  assert.equal(extendedMetrics.sampleCount, 500);
  assert.equal(extendedMetrics.persisted, true);
  assert.equal(extendedMetrics.retentionCapacity, 1000);

  const legacyStorage = parseStorageSummary({
    metrics_count: 25,
    anomalies_count: 4,
    status: "healthy",
  });
  assert.equal(legacyStorage.available, true);
  assert.equal(legacyStorage.storage_type, null);
  assert.equal(legacyStorage.persisted, null);
  assert.equal(legacyStorage.retention_capacity, null);

  const extendedStorage = parseStorageSummary({
    available: true,
    storage_type: "postgresql",
    persisted: true,
    metrics_count: 25,
    retention_capacity: 10000,
    status: "healthy",
  });
  assert.equal(extendedStorage.storage_type, "postgresql");
  assert.equal(extendedStorage.persisted, true);
  assert.equal(extendedStorage.retention_capacity, 10000);
});

test("Anomaly feed keeps non CPU/RAM types and AI errors are understandable", () => {
  const feed = parseAnomaliesFeed({
    available: true,
    anomalies: [
      { id: "1", detected_at: "2026-01-01T00:00:00Z", severity: "warning", title: "Locks", type: "lock_detected", metric_value: 12 },
      { id: "2", detected_at: "2026-01-01T00:01:00Z", severity: "critical", title: "GPU", type: "gpu_overheat", metric_value: 90 },
      { id: "bad", detected_at: "not-a-date", severity: "info", title: "x", type: "cpu_spike" },
    ],
  });
  assert.equal(feed.anomalies.length, 2);
  assert.equal(feed.anomalies[0].metric, "database");
  assert.equal(feed.anomalies[1].metric, "gpu");

  assert.match(describeAiError(503, { detail: "AI Service Unavailable (Ollama Disconnected)" }), /Ollama/i);
  assert.match(describeAiError(403, { detail: "Potentially malicious prompt detected" }), /prompt/i);
  assert.match(describeAiError(422, { detail: "Field required" }), /prompt/i);
  assert.match(describeAiError(403, { error: "Solicitud no válida" }), /CSRF/i);
});
