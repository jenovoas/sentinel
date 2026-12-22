/**
 * Analytics API Service
 * Centralized data fetching logic following Single Responsibility Principle
 */

import { AnalyticsSample, StorageSummary, AnalyticsAnomalyFeed } from "./types";
import { parseAnomaliesFeed, parseMetricsRecent, parseStorageSummary } from "./contracts";

const API_BASE = "";

export const AnalyticsAPI = {
  /**
   * Fetch recent metric samples and preserve the backend availability signal.
   */
  async getRecentMetricsFeed(limit = 200): Promise<{
    available: boolean;
    persisted: boolean | null;
    sampleCount: number | null;
    retentionCapacity: number | null;
    samples: AnalyticsSample[];
  }> {
    try {
      const res = await fetch(`${API_BASE}/api/v1/analytics/metrics/recent?limit=${limit}`, {
        cache: "no-store",
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return parseMetricsRecent(await res.json());
    } catch (err) {
      console.error("[AnalyticsAPI] getRecentMetricsFeed error:", err);
      return { available: false, persisted: null, sampleCount: null, retentionCapacity: null, samples: [] };
    }
  },

  async getRecentMetrics(limit = 200): Promise<AnalyticsSample[]> {
    const feed = await this.getRecentMetricsFeed(limit);
    return feed.samples;
  },

  /**
   * Fetches the current anomaly snapshot.
   */
  async getAnomalies(limit = 200): Promise<AnalyticsAnomalyFeed> {
    try {
      const res = await fetch(
        `${API_BASE}/api/v1/analytics/anomalies?limit=${limit}`,
        { cache: "no-store" }
      );
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return parseAnomaliesFeed(await res.json());
    } catch (err) {
      console.error("[AnalyticsAPI] getAnomalies error:", err);
      return { available: false, scope: "current_snapshot", anomalies: [] };
    }
  },

  /**
   * Fetch storage summary (metrics count, anomalies count, DB size)
   */
  async getStorageSummary(): Promise<StorageSummary | null> {
    try {
      const res = await fetch(`${API_BASE}/api/v1/analytics/storage/summary`, {
        cache: "no-store",
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      return parseStorageSummary(await res.json());
    } catch (err) {
      console.error("[AnalyticsAPI] getStorageSummary error:", err);
      return null;
    }
  },
};
