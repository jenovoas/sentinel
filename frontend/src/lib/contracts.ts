/**
 * Runtime guards and normalizers for backend contracts.
 *
 * The backend may be older than this frontend during rolling upgrades, so every
 * new field is optional and malformed/missing values become explicit nulls
 * instead of triggering render crashes or misleading defaults.
 */

import type {
  AnalyticsAnomalyFeed,
  AnalyticsSample,
  AnomalyPoint,
  StorageSummary,
} from "./types";

type UnknownRecord = Record<string, unknown>;

const isRecord = (value: unknown): value is UnknownRecord =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const asString = (value: unknown): string | null =>
  typeof value === "string" ? value : null;

const asBool = (value: unknown): boolean | null =>
  typeof value === "boolean" ? value : null;

const asNumber = (value: unknown): number | null =>
  typeof value === "number" && Number.isFinite(value) ? value : null;

export type QhcSync = {
  connected: boolean;
  stale: boolean;
  tick: number | null;
};

export type FailSafeStatus = {
  available: boolean | null;
  status: string | null;
  qhcSync: QhcSync | null;
  playbookMetricsAvailable: boolean | null;
  executionHistoryAvailable: boolean | null;
  activePlaybooks: number | null;
  successRate30d: number | null;
  totalExecutions: number | null;
  lastAutoRemediation: string | null;
};

export function parseFailSafeStatus(value: unknown): FailSafeStatus {
  const record = isRecord(value) ? value : {};
  const qhc = isRecord(record.qhc_sync) ? record.qhc_sync : null;
  return {
    available: asBool(record.available),
    status: asString(record.status),
    qhcSync: qhc
      ? {
          connected: qhc.connected === true,
          stale: qhc.stale === true,
          tick: asNumber(qhc.tick),
        }
      : null,
    playbookMetricsAvailable: asBool(record.playbook_metrics_available),
    executionHistoryAvailable: asBool(record.execution_history_available),
    activePlaybooks: asNumber(record.active_playbooks),
    successRate30d: asNumber(record.success_rate_30d),
    totalExecutions: asNumber(record.total_executions),
    lastAutoRemediation: asString(record.last_auto_remediation),
  };
}

export type DbStats = {
  connections_total: number | null;
  connections_active: number | null;
  connections_idle: number | null;
  db_size_bytes: number | null;
  locks: number | null;
};

export type ActiveQuery = {
  pid: number;
  user: string;
  state: string;
  wait_event: string;
  duration_seconds: number;
  query: string;
};

export type DatabaseInfo = {
  available: boolean | null;
  status: string | null;
  type: string | null;
  host: string | null;
};

export type DashboardStatus = {
  timestamp: string | null;
  database: DatabaseInfo | null;
  dbHealthStatus: string | null;
  dbStats: DbStats | null;
  dbActivity: ActiveQuery[] | null;
  system: { cpu_percent: number | null; mem_percent: number | null; disk_percent: number | null } | null;
  gpuAvailable: boolean | null;
};

function parseDbStats(value: unknown): DbStats | null {
  if (!isRecord(value)) return null;
  return {
    connections_total: asNumber(value.connections_total),
    connections_active: asNumber(value.connections_active),
    connections_idle: asNumber(value.connections_idle),
    db_size_bytes: asNumber(value.db_size_bytes),
    locks: asNumber(value.locks),
  };
}

function parseDbActivity(value: unknown): ActiveQuery[] | null {
  if (!Array.isArray(value)) return null;
  return value.flatMap((item) => {
    if (!isRecord(item)) return [];
    const pid = asNumber(item.pid);
    if (pid === null) return [];
    return [{
      pid,
      user: asString(item.user) ?? "desconocido",
      state: asString(item.state) ?? "desconocido",
      wait_event: asString(item.wait_event) ?? "",
      duration_seconds: asNumber(item.duration_seconds) ?? 0,
      query: asString(item.query) ?? "",
    }];
  });
}

export function parseDashboardStatus(value: unknown): DashboardStatus {
  const record = isRecord(value) ? value : {};
  const databaseRecord = isRecord(record.database) ? record.database : null;
  const dbHealth = isRecord(record.db_health) ? record.db_health : null;
  const systemRecord = isRecord(record.system) ? record.system : null;
  const gpuRecord = isRecord(record.gpu) ? record.gpu : null;
  return {
    timestamp: asString(record.timestamp),
    database: databaseRecord
      ? {
          available: asBool(databaseRecord.available),
          status: asString(databaseRecord.status),
          type: asString(databaseRecord.type),
          host: asString(databaseRecord.host),
        }
      : null,
    dbHealthStatus: dbHealth ? asString(dbHealth.status) : null,
    dbStats: parseDbStats(record.db_stats),
    dbActivity: parseDbActivity(record.db_activity),
    system: systemRecord
      ? {
          cpu_percent: asNumber(systemRecord.cpu_percent),
          mem_percent: asNumber(systemRecord.mem_percent),
          disk_percent: asNumber(systemRecord.disk_percent),
        }
      : null,
    gpuAvailable: gpuRecord ? asBool(gpuRecord.available) : null,
  };
}

function parseSample(value: unknown): AnalyticsSample | null {
  if (!isRecord(value)) return null;
  const sampledAt = asString(value.sampled_at);
  if (!sampledAt) return null;
  return {
    sampled_at: sampledAt,
    cpu_percent: asNumber(value.cpu_percent),
    memory_percent: asNumber(value.memory_percent),
    memory_used_mb: asNumber(value.memory_used_mb),
    gpu_percent: asNumber(value.gpu_percent),
    network_bytes_sent: asNumber(value.network_bytes_sent),
    network_bytes_recv: asNumber(value.network_bytes_recv),
    db_connections_active: asNumber(value.db_connections_active),
    db_locks: asNumber(value.db_locks),
  };
}

export type MetricsRecent = {
  available: boolean;
  persisted: boolean | null;
  sampleCount: number | null;
  retentionCapacity: number | null;
  samples: AnalyticsSample[];
};

export function parseMetricsRecent(value: unknown): MetricsRecent {
  const record = isRecord(value) ? value : {};
  const samples = Array.isArray(record.samples)
    ? record.samples.flatMap((item) => {
        const sample = parseSample(item);
        return sample ? [sample] : [];
      })
    : [];
  const count = asNumber(record.count);
  const sampleCount = asNumber(record.sample_count) ?? count ?? (samples.length > 0 ? samples.length : null);
  return {
    available: asBool(record.available) ?? false,
    persisted: asBool(record.persisted),
    sampleCount,
    retentionCapacity: asNumber(record.retention_capacity),
    samples,
  };
}

export function parseStorageSummary(value: unknown): StorageSummary {
  const record = isRecord(value) ? value : {};
  const status = asString(record.status) ?? "unavailable";
  const available = asBool(record.available) ?? (status === "healthy" || status === "no_data");
  return {
    available,
    storage_type: asString(record.storage_type),
    persisted: asBool(record.persisted),
    metrics_count: asNumber(record.metrics_count),
    anomalies_count: asNumber(record.anomalies_count),
    latest_metric_at: asString(record.latest_metric_at),
    latest_anomaly_at: asString(record.latest_anomaly_at),
    db_size_bytes: asNumber(record.db_size_bytes),
    retention_capacity: asNumber(record.retention_capacity),
    status,
  };
}

const METRIC_BY_ANOMALY_TYPE: Record<AnomalyPoint["type"], AnomalyPoint["metric"]> = {
  cpu_spike: "cpu",
  memory_spike: "memory",
  network_spike: "network",
  port_open: "network",
  connection_surge: "database",
  lock_detected: "database",
  query_slow: "database",
  gpu_overheat: "gpu",
  unauthorized_access: "security",
};

export function parseAnomaliesFeed(value: unknown): AnalyticsAnomalyFeed {
  const record = isRecord(value) ? value : {};
  const rawAnomalies = Array.isArray(record.anomalies) ? record.anomalies : [];
  const anomalies: AnomalyPoint[] = rawAnomalies.flatMap((item) => {
    if (!isRecord(item)) return [];
    const type = asString(item.type) as AnomalyPoint["type"] | null;
    const detectedAt = asString(item.detected_at);
    const timestamp = detectedAt ? new Date(detectedAt).getTime() : NaN;
    if (!type || !(type in METRIC_BY_ANOMALY_TYPE) || !Number.isFinite(timestamp)) return [];
    const severity = asString(item.severity);
    return [{
      id: asString(item.id) ?? `${type}-${timestamp}`,
      timestamp,
      severity: severity === "critical" || severity === "warning" ? severity : "info",
      title: asString(item.title) ?? type,
      type,
      metric: METRIC_BY_ANOMALY_TYPE[type],
      metricValue: asNumber(item.metric_value) ?? undefined,
    }];
  });
  return {
    available: asBool(record.available) ?? false,
    scope: "current_snapshot",
    anomalies,
  };
}

export function describeAiError(status: number, body: unknown): string {
  const record = isRecord(body) ? body : {};
  const detail = (asString(record.detail) ?? asString(record.error) ?? "").trim();
  const normalized = detail.toLowerCase();
  if (
    status === 503 ||
    normalized.includes("ollama") ||
    normalized.includes("ai service unavailable") ||
    normalized.includes("disconnected")
  ) {
    return "El servicio de IA local (Ollama) no está disponible en este momento. Comprueba que Ollama esté activo e inténtalo de nuevo.";
  }
  if (status === 401) return "Tu sesión ha caducado. Vuelve a iniciar sesión para consultar la IA.";
  if (status === 403) {
    if (normalized.includes("malicious") || normalized.includes("prompt")) {
      return "El backend bloqueó el prompt por contenido no permitido.";
    }
    return "El backend rechazó la solicitud (revisa el origen y el token CSRF de la sesión).";
  }
  if (status === 422) return "La solicitud no cumple el contrato del backend: se requiere el campo prompt.";
  if (status === 404) return "El servicio de IA no está disponible en esta instalación.";
  if (detail) return `Error del servicio de IA: ${detail}`;
  return `Error del servicio de IA (HTTP ${status}).`;
}
