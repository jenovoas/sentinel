"""Regression tests for backend API contracts consumed by the frontend."""

import asyncio
from types import SimpleNamespace
from uuid import uuid4

from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.database import get_db
from app.routers import ai, analytics, dashboard, failsafe, tenants
from app.security.auth import get_current_active_user, get_current_user
from app.services import monitoring
from app.services.metrics_history import MetricsHistoryService


class _FakeResponse:
    def __init__(self, status_code=200, payload=None):
        self.status_code = status_code
        self._payload = payload

    def json(self):
        return self._payload


class _FakeAsyncClient:
    def __init__(self, response=None, error=None):
        self._response = response
        self._error = error

    async def __aenter__(self):
        return self

    async def __aexit__(self, *_args):
        return False

    async def get(self, _url):
        if self._error is not None:
            raise self._error
        return self._response


def _fake_user():
    return SimpleNamespace(is_superuser=False, organization_id=uuid4(), is_active=True)


def test_failsafe_status_exposes_runtime_contract_and_qhc_sync(monkeypatch):
    async def fake_qhc_sync():
        return {"connected": True, "stale": False, "tick": 42}

    monkeypatch.setattr(failsafe, "get_qhc_sync", fake_qhc_sync)

    app = FastAPI()
    app.include_router(failsafe.router)
    app.dependency_overrides[get_current_user] = _fake_user

    response = TestClient(app).get("/api/v1/failsafe/status")

    assert response.status_code == 200
    body = response.json()
    assert body["available"] is True
    assert body["status"] == "initializing"
    assert body["last_auto_remediation"] is None
    assert body["active_playbooks"] == 6
    assert body["success_rate_30d"] == 0.0
    assert body["total_executions"] == 0
    assert body["playbooks"] == []
    assert body["qhc_sync"] == {"connected": True, "stale": False, "tick": 42}
    assert body["playbook_metrics_available"] is False
    assert body["execution_history_available"] is False


def test_qhc_sync_reads_real_cortex_status_and_fails_closed(monkeypatch):
    payload = {
        "connected": True,
        "stale": False,
        "snapshot": {"tick": 17},
    }
    monkeypatch.setattr(
        failsafe.httpx,
        "AsyncClient",
        lambda **_kwargs: _FakeAsyncClient(response=_FakeResponse(payload=payload)),
    )
    assert asyncio.run(failsafe.get_qhc_sync()) == {
        "connected": True,
        "stale": False,
        "tick": 17,
    }

    stale_payload = {
        "connected": False,
        "stale": True,
        "snapshot": {"tick": 9},
    }
    monkeypatch.setattr(
        failsafe.httpx,
        "AsyncClient",
        lambda **_kwargs: _FakeAsyncClient(response=_FakeResponse(payload=stale_payload)),
    )
    assert asyncio.run(failsafe.get_qhc_sync()) == {
        "connected": False,
        "stale": True,
        "tick": None,
    }

    monkeypatch.setattr(
        failsafe.httpx,
        "AsyncClient",
        lambda **_kwargs: _FakeAsyncClient(error=RuntimeError("cortex down")),
    )
    assert asyncio.run(failsafe.get_qhc_sync()) == {
        "connected": False,
        "stale": True,
        "tick": None,
    }


def test_dashboard_snapshot_adds_database_contract_from_db_health(monkeypatch):
    async def fake_system():
        return {"cpu_percent": 1.0}

    async def fake_gpu():
        return {"available": False}

    async def fake_network():
        return {"bytes_sent": 0}

    async def fake_repo_activity():
        return []

    async def fake_db_health():
        return {"status": "healthy"}

    async def fake_db_stats():
        return {"connections_total": 1}

    async def fake_db_activity():
        return []

    async def fake_thresholds(*_args):
        return None

    monkeypatch.setattr(monitoring, "get_system_metrics", fake_system)
    monkeypatch.setattr(monitoring, "get_gpu_metrics", fake_gpu)
    monkeypatch.setattr(monitoring, "get_network_metrics", fake_network)
    monkeypatch.setattr(monitoring, "get_repo_activity", fake_repo_activity)
    monkeypatch.setattr(monitoring, "get_db_health", fake_db_health)
    monkeypatch.setattr(monitoring, "get_db_stats", fake_db_stats)
    monkeypatch.setattr(monitoring, "get_active_queries", fake_db_activity)
    monkeypatch.setattr(monitoring, "check_thresholds_and_log", fake_thresholds)

    snapshot = asyncio.run(monitoring.get_dashboard_snapshot())

    assert snapshot["db_health"] == {"status": "healthy"}
    assert snapshot["database"] == {
        "available": True,
        "status": "healthy",
        "type": "postgresql",
        "host": monitoring.engine.url.host,
    }
    assert snapshot["db_stats"] == {"connections_total": 1}
    assert snapshot["system"] == {"cpu_percent": 1.0}
    assert "://" not in (snapshot["database"]["host"] or "")


def test_dashboard_status_endpoint_preserves_shape_and_adds_database(monkeypatch):
    async def fake_snapshot():
        return {
            "timestamp": "2026-12-22T00:00:00Z",
            "db_health": {"status": "healthy"},
            "database": {
                "available": True,
                "status": "healthy",
                "type": "postgresql",
                "host": "postgres",
            },
            "db_stats": {"connections_total": 1},
        }

    monkeypatch.setattr(dashboard, "get_dashboard_snapshot", fake_snapshot)
    app = FastAPI()
    app.include_router(dashboard.router)
    app.dependency_overrides[get_current_user] = _fake_user

    response = TestClient(app).get("/api/v1/dashboard/status")

    assert response.status_code == 200
    body = response.json()
    assert body["db_health"] == {"status": "healthy"}
    assert body["database"]["host"] == "postgres"
    assert body["database"]["type"] == "postgresql"
    assert body["db_stats"] == {"connections_total": 1}


def test_analytics_metrics_recent_reports_persisted_count_and_capacity(monkeypatch):
    sample = SimpleNamespace(
        sampled_at="2026-12-22T00:00:00Z",
        cpu_percent=1.0,
        memory_percent=2.0,
        memory_used_mb=3.0,
        gpu_percent=None,
        network_bytes_sent=4,
        network_bytes_recv=5,
        db_connections_active=6,
        db_locks=7,
    )

    async def fake_last_n(_db, _limit):
        return [sample]

    async def fake_count(_db):
        return 22758

    monkeypatch.setattr(
        analytics.MetricsHistoryService,
        "get_last_n_samples",
        staticmethod(fake_last_n),
    )
    monkeypatch.setattr(
        analytics.MetricsHistoryService,
        "count_samples",
        staticmethod(fake_count),
    )

    app = FastAPI()
    app.include_router(analytics.router)
    app.dependency_overrides[get_db] = lambda: SimpleNamespace()
    app.dependency_overrides[get_current_user] = _fake_user

    response = TestClient(app).get("/api/v1/analytics/metrics/recent?limit=1")

    assert response.status_code == 200
    body = response.json()
    assert body["available"] is True
    assert body["count"] == 1
    assert body["persisted"] is True
    assert body["sample_count"] == 22758
    assert body["retention_capacity"] == MetricsHistoryService.RETENTION_CAPACITY
    assert len(body["samples"]) == 1


def test_analytics_storage_summary_exposes_postgresql_contract():
    class FakeResult:
        def __init__(self, value):
            self._value = value

        def scalar(self):
            return self._value

    class FakeDb:
        def __init__(self, values):
            self._values = iter(values)

        async def execute(self, _stmt):
            return FakeResult(next(self._values))

    db = FakeDb([22758, 34429, "2026-12-22T00:00:00Z", "2026-12-22T00:00:00Z", 24894487])
    app = FastAPI()
    app.include_router(analytics.router)
    app.dependency_overrides[get_db] = lambda: db
    app.dependency_overrides[get_current_user] = _fake_user

    response = TestClient(app).get("/api/v1/analytics/storage/summary")

    assert response.status_code == 200
    body = response.json()
    assert body["available"] is True
    assert body["metrics_count"] == 22758
    assert body["anomalies_count"] == 34429
    assert body["db_size_bytes"] == 24894487
    assert body["retention_capacity"] == MetricsHistoryService.RETENTION_CAPACITY
    assert body["persisted"] is True
    assert body["storage_type"] == "postgresql"
    assert body["status"] == "healthy"


def test_tenants_list_and_detail_accept_legacy_null_timestamps():
    tenant_id = uuid4()
    tenant = SimpleNamespace(
        id=tenant_id,
        name="Default",
        slug="default",
        is_active=True,
        created_at=None,
        updated_at=None,
    )

    class FakeResult:
        def scalars(self):
            return self

        def all(self):
            return [tenant]

        def first(self):
            return tenant

    class FakeDb:
        async def execute(self, _stmt):
            return FakeResult()

    user = SimpleNamespace(
        is_superuser=False,
        organization_id=tenant_id,
        is_active=True,
    )
    app = FastAPI()
    app.include_router(tenants.router)
    app.dependency_overrides[get_db] = lambda: FakeDb()
    app.dependency_overrides[get_current_user] = lambda: user
    client = TestClient(app, raise_server_exceptions=False)

    listing = client.get("/api/v1/tenants/")
    assert listing.status_code == 200
    assert listing.json() == [
        {
            "id": str(tenant_id),
            "name": "Default",
            "slug": "default",
            "is_active": True,
            "created_at": None,
            "updated_at": None,
        }
    ]

    detail = client.get(f"/api/v1/tenants/{tenant_id}")
    assert detail.status_code == 200
    assert detail.json()["id"] == str(tenant_id)
    assert detail.json()["created_at"] is None


def test_ai_query_keeps_prompt_contract(monkeypatch):
    monkeypatch.setattr(ai, "AI_ENABLED", False)
    app = FastAPI()
    app.include_router(ai.router)
    app.dependency_overrides[get_current_active_user] = lambda: SimpleNamespace(is_active=True)
    client = TestClient(app)

    missing_prompt = client.post("/api/v1/ai/query", json={"query": "hola"})
    assert missing_prompt.status_code == 422

    with_prompt = client.post("/api/v1/ai/query", json={"prompt": "hola"})
    assert with_prompt.status_code == 200
    assert with_prompt.json()["enabled"] is False
