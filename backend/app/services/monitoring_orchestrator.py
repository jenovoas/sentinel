"""
Monitoring Orchestration Service - Phase 2
Integrates metrics collection, anomaly detection, and historical storage
"""

from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
import logging
from datetime import datetime
from typing import Dict, Any, Optional

from sqlalchemy.ext.asyncio import AsyncSession

from app.services.monitoring import get_dashboard_snapshot
from app.services.anomaly_detector import get_anomaly_detector, save_anomalies
from app.services.metrics_history import MetricsHistoryService


logger = logging.getLogger(__name__)


class MonitoringOrchestrator:
    """
    Orchestrates the complete monitoring pipeline:
    1. Collect metrics
    2. Detect anomalies
    3. Store historical data
    """

    @staticmethod
    async def collect_and_process_metrics(session: AsyncSession) -> Dict[str, Any]:
        """
        Complete monitoring cycle: collect, detect, store.

        Returns:
            Dictionary with collection results and detected anomalies
        """
        try:
            # Step 1: Collect current metrics
            snapshot = await get_dashboard_snapshot()

            # Step 2: Detect anomalies
            detector = await get_anomaly_detector()
            system = snapshot.get("system", {})
            network = snapshot.get("network", {})
            db_stats = snapshot.get("db_stats", {})
            gpu = snapshot.get("gpu", {}) or {}
            network_bytes = network.get("net_bytes_sent", network.get("bytes_sent", 0)) + network.get(
                "net_bytes_recv", network.get("bytes_recv", 0)
            )
            memory_used_mb = system.get("mem_used", 0) / (1024 * 1024)
            memory_total_mb = system.get("mem_total", 0) / (1024 * 1024)
            anomalies = await detector.analyze_metrics(
                cpu=system.get("cpu_percent", 0.0),
                memory=system.get("mem_percent", 0.0),
                network_bytes=network_bytes,
                gpu=gpu.get("percent", gpu.get("gpu_percent")),
                db_connections=db_stats.get("connections_active", 0),
                db_locks=db_stats.get("locks", 0),
                memory_used_mb=memory_used_mb,
                memory_total_mb=memory_total_mb,
            )

            # Step 3: Store metrics sample
            net_stats = network
            db_stats_info = db_stats
            wifi_info = net_stats.get("wifi", {}) or {}
            
            sample = await MetricsHistoryService.store_metric_sample(
                session,
                cpu=system.get("cpu_percent", 0.0),
                memory=system.get("mem_percent", 0.0),
                memory_used_mb=memory_used_mb,
                memory_total_mb=memory_total_mb,
                network_bytes_sent=net_stats.get("net_bytes_sent", net_stats.get("bytes_sent", 0)),
                network_bytes_recv=net_stats.get("net_bytes_recv", net_stats.get("bytes_recv", 0)),
                network_packets_sent=net_stats.get("net_packets_sent", 0),
                network_packets_recv=net_stats.get("net_packets_recv", 0),
                db_connections_total=db_stats_info.get("connections_total", 0),
                db_connections_active=db_stats_info.get("connections_active", 0),
                db_locks=db_stats_info.get("locks", 0),
                db_size_bytes=db_stats_info.get("db_size_bytes", 0),
                gpu_percent=gpu.get("percent", gpu.get("gpu_percent")),
                gpu_memory_percent=gpu.get("memory_percent", gpu.get("gpu_memory_percent")),
                gpu_temperature=gpu.get("temperature", gpu.get("gpu_temp")),
                wifi_ssid=wifi_info.get("ssid"),
                wifi_signal=wifi_info.get("signal"),
                wifi_connected=wifi_info.get("connected", False),
                metadata={
                    "version": "S60(1, 0, 0)",
                    "phase": "2-analytics",
                },
            )

            # Step 4: Save anomalies
            if anomalies:
                await save_anomalies(session, anomalies)
                logger.warning(f"⚠️ Detected {len(anomalies)} anomalies")

            # Commit transaction
            await session.commit()

            return {
                "success": True,
                "sample_id": str(sample.id),
                "sampled_at": sample.sampled_at,
                "anomalies_detected": len(anomalies),
                "anomalies": [
                    {
                        "type": a.anomaly_type.value,
                        "severity": a.severity.value,
                        "title": a.title,
                    }
                    for a in anomalies
                ],
            }

        except Exception as e:
            logger.error(f"❌ Error in monitoring pipeline: {e}", exc_info=True)
            await session.rollback()
            return {
                "success": False,
                "error": str(e),
            }


logger.info("✅ MonitoringOrchestrator initialized for Phase 2")
