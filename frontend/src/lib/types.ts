/**
 * Shared types for Sentinel Dashboard
 */

export type AnomalyType = 
  | "cpu_spike"
  | "memory_spike"
  | "network_spike"
  | "port_open"
  | "connection_surge"
  | "lock_detected"
  | "query_slow"
  | "gpu_overheat"
  | "unauthorized_access";

export type SeverityLevel = "info" | "warning" | "critical";

export type MetricValue = {
  timestamp: number;
  value: number;
};

export type MetricHistory = MetricValue[];

export type HistoryState = {
  cpu: MetricHistory;
  memory: MetricHistory;
  gpu: MetricHistory;
  network: MetricHistory;
  hostCpu?: MetricHistory;
  hostMemory?: MetricHistory;
  hostGpu?: MetricHistory;
  hostNetwork?: MetricHistory;
};

export type AnomalyPoint = {
  id: string;
  timestamp: number;
  severity: SeverityLevel;
  title: string;
  type: AnomalyType;
  metric: keyof HistoryState | "database" | "security";
  metricValue?: number;
};

export type AnalyticsAnomalyFeed = {
  available: boolean;
  scope: "current_snapshot";
  anomalies: AnomalyPoint[];
};

export type StorageSummary = {
  available: boolean;
  storage_type: string | null;
  persisted: boolean | null;
  metrics_count: number | null;
  anomalies_count: number | null;
  latest_metric_at: string | null;
  latest_anomaly_at: string | null;
  db_size_bytes: number | null;
  retention_capacity: number | null;
  status: string;
};

export type AnalyticsSample = {
  sampled_at: string;
  cpu_percent: number | null;
  memory_percent: number | null;
  memory_used_mb: number | null;
  gpu_percent: number | null;
  network_bytes_sent: number | null;
  network_bytes_recv: number | null;
  db_connections_active: number | null;
  db_locks: number | null;
};

export type DetailModalType = "metrics" | "anomalies" | "database" | null;

export interface HologramNode {
  index: number;
  amplitude_raw: number;
  phase_raw: number;
  amplitude_u16: number;
  phase_u16: number;
}

export interface LatticeHologramData {
  total_energy: number;
  node_count: number;
  coherence_raw: number;
  nodes: HologramNode[];
}
