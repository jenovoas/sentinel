"""Regression test for /api/v1/metrics/summary without synthetic values."""

from types import SimpleNamespace

from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.database import get_db
from app.routers import metrics_summary
from app.security.auth import get_current_user


def test_metrics_summary_returns_measured_values_and_nulls(monkeypatch):
    async def fake_stats(_db, _start, _end):
        return {"cpu": {"mean": 1.0, "p95": 2.0}, "database": {"avg_connections": 1}}

    class FakeCortexEngine:
        def __init__(self, _db):
            pass

        async def get_statistics(self, hours=24):
            return {"total_decisions": 0, "decisions_by_type": {}}

    async def fake_db_health():
        return {"status": "healthy", "latency_ms": 1.0}

    async def fake_redis_health():
        return {"status": "healthy", "latency_ms": 1.0}

    monkeypatch.setattr(
        metrics_summary.MetricsHistoryService, "compute_statistics", staticmethod(fake_stats)
    )
    monkeypatch.setattr(metrics_summary, "CortexDecisionEngine", FakeCortexEngine)
    monkeypatch.setattr(metrics_summary, "check_database", fake_db_health)
    monkeypatch.setattr(metrics_summary, "check_redis", fake_redis_health)
    monkeypatch.setattr(
        metrics_summary.psutil, "disk_io_counters", lambda: SimpleNamespace(read_bytes=0, write_bytes=0)
    )
    monkeypatch.setattr(metrics_summary.psutil, "cpu_percent", lambda: 3.0)
    monkeypatch.setattr(
        metrics_summary.psutil, "virtual_memory", lambda: SimpleNamespace(used=1024 * 1024 * 1024)
    )

    app = FastAPI()
    app.include_router(metrics_summary.router)
    app.dependency_overrides[get_db] = lambda: SimpleNamespace()
    app.dependency_overrides[get_current_user] = lambda: SimpleNamespace(is_superuser=False)

    response = TestClient(app).get("/api/v1/metrics/summary?hours=24")

    assert response.status_code == 200
    body = response.json()
    assert body["security_stats"]["xdp_drops"] is None
    assert body["security_stats"]["cortex_skew"] is None
    assert body["infra_health"]["cortex_bridge_uptime"] is None
    assert body["security_stats"]["cortex_accuracy"] is None


def test_metrics_summary_rejects_anonymous_requests():
    app = FastAPI()
    app.include_router(metrics_summary.router)

    assert TestClient(app).get("/api/v1/metrics/summary").status_code == 401
