"""Regression tests for the monitoring snapshot/orchestrator contract."""

import asyncio
from types import SimpleNamespace

from app.services import monitoring
from app.services import monitoring_orchestrator as orchestrator


def test_system_and_network_metrics_expose_orchestrator_contract(monkeypatch):
    memory = SimpleNamespace(percent=42.5, used=1024 * 1024 * 1024, total=2 * 1024 * 1024 * 1024)
    io = SimpleNamespace(bytes_sent=100, bytes_recv=200, packets_sent=3, packets_recv=4)

    monkeypatch.setattr(monitoring.psutil, "virtual_memory", lambda: memory)
    monkeypatch.setattr(monitoring.psutil, "cpu_percent", lambda interval=None: 12.5)
    monkeypatch.setattr(
        monitoring.psutil, "disk_usage", lambda _path: SimpleNamespace(percent=7.5)
    )
    monkeypatch.setattr(monitoring.psutil, "net_io_counters", lambda: io)

    system = asyncio.run(monitoring.get_system_metrics())
    network = asyncio.run(monitoring.get_network_metrics())

    assert system["mem_used"] == memory.used
    assert system["mem_total"] == memory.total
    assert network["net_bytes_sent"] == 100
    assert network["net_bytes_recv"] == 200
    assert network["net_packets_sent"] == 3
    assert network["net_packets_recv"] == 4
    assert network["bytes_sent"] == 100


def test_orchestrator_stores_sample_using_snapshot_contract(monkeypatch):
    captured = {}

    async def fake_snapshot():
        return {
            "system": {
                "cpu_percent": 11.0,
                "mem_percent": 22.0,
                "mem_used": 512 * 1024 * 1024,
                "mem_total": 1024 * 1024 * 1024,
            },
            "network": {
                "net_bytes_sent": 10,
                "net_bytes_recv": 20,
                "net_packets_sent": 1,
                "net_packets_recv": 2,
                "wifi": {},
            },
            "db_stats": {
                "connections_total": 3,
                "connections_active": 1,
                "locks": 0,
                "db_size_bytes": 4096,
            },
            "gpu": {"percent": None, "memory_percent": None, "temperature": None},
        }

    async def fake_analyze(**kwargs):
        captured["analyze"] = kwargs
        return []

    async def fake_get_detector():
        return SimpleNamespace(analyze_metrics=fake_analyze)

    async def fake_store(_session, **kwargs):
        captured["store"] = kwargs
        return SimpleNamespace(id="sample-1", sampled_at="2026-01-01T00:00:00Z")

    class FakeSession:
        async def commit(self):
            captured["committed"] = True

        async def rollback(self):
            captured["rolled_back"] = True

    monkeypatch.setattr(orchestrator, "get_dashboard_snapshot", fake_snapshot)
    monkeypatch.setattr(orchestrator, "get_anomaly_detector", fake_get_detector)
    monkeypatch.setattr(
        orchestrator.MetricsHistoryService,
        "store_metric_sample",
        staticmethod(fake_store),
    )

    result = asyncio.run(
        orchestrator.MonitoringOrchestrator.collect_and_process_metrics(FakeSession())
    )

    assert result["success"] is True
    assert result["sample_id"] == "sample-1"
    assert captured["committed"] is True
    assert captured["analyze"]["network_bytes"] == 30
    assert captured["store"]["memory_used_mb"] == 512.0
    assert captured["store"]["memory_total_mb"] == 1024.0
    assert captured["store"]["network_bytes_sent"] == 10
    assert captured["store"]["db_size_bytes"] == 4096
