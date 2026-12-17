"""Security boundary tests: readiness, failover endpoints, AI tools, protected reads."""

from types import SimpleNamespace

import pytest
from fastapi import FastAPI, HTTPException
from fastapi.testclient import TestClient

from app.routers import ai_tools, analytics, dashboard, health
from app.security.auth import get_current_superuser


class _Healthy:
    @staticmethod
    async def database():
        return {"status": "healthy", "latency_ms": 1.0}

    @staticmethod
    async def redis():
        return {"status": "healthy", "latency_ms": 1.0}


def _health_app():
    app = FastAPI()
    app.include_router(health.router)
    return app


def test_readiness_is_primary_when_configured(monkeypatch):
    monkeypatch.setattr(health, "check_database", _Healthy.database)
    monkeypatch.setattr(health, "check_redis", _Healthy.redis)
    monkeypatch.setattr(health, "app_role", "primary")
    monkeypatch.setattr(health, "accept_requests", True)

    response = TestClient(_health_app()).get("/api/v1/ready")

    assert response.status_code == 200
    body = response.json()
    assert body["ready"] is True
    assert body["role"] == "primary"
    assert body["accept_requests"] is True


def test_failover_endpoints_require_superuser(monkeypatch):
    app = _health_app()
    client = TestClient(app)

    assert client.post("/api/v1/promote").status_code == 401
    assert client.post("/api/v1/demote").status_code == 401

    app.dependency_overrides[get_current_superuser] = lambda: SimpleNamespace(is_superuser=True)
    assert client.post("/api/v1/promote").status_code == 200
    assert client.post("/api/v1/demote").status_code == 200


def test_ai_tools_require_superuser_and_block_path_traversal(tmp_path, monkeypatch):
    app = FastAPI()
    app.include_router(ai_tools.router)

    assert TestClient(app).post("/api/v1/ai/tools/read", json={"path": "/app/x"}).status_code == 401

    app.dependency_overrides[get_current_superuser] = lambda: SimpleNamespace(is_superuser=True)
    client = TestClient(app)

    allowed = tmp_path / "allowed"
    allowed.mkdir()
    (allowed / "note.txt").write_text("ok", encoding="utf-8")
    sibling = tmp_path / "allowed-evil"
    sibling.mkdir()
    (sibling / "secret.txt").write_text("no", encoding="utf-8")

    monkeypatch.setattr(ai_tools, "ALLOWED_BASE_PATH", allowed)

    ok = client.post("/api/v1/ai/tools/read", json={"path": str(allowed / "note.txt")})
    assert ok.status_code == 200
    assert ok.json()["content"] == "ok"

    for escaped in (str(sibling / "secret.txt"), str(allowed / ".." / "allowed-evil" / "secret.txt")):
        response = client.post("/api/v1/ai/tools/read", json={"path": escaped})
        assert response.status_code == 403

    with pytest.raises(HTTPException) as exc:
        ai_tools.validate_path("../outside")
    assert exc.value.status_code == 403


def test_analytics_and_dashboard_reject_anonymous_requests():
    from app.api import workflows
    from app.routers import ai, backup

    app = FastAPI()
    app.include_router(analytics.router)
    app.include_router(dashboard.router)
    app.include_router(backup.router)
    app.include_router(ai.router)
    app.include_router(workflows.router)
    client = TestClient(app)

    assert client.get("/api/v1/analytics/metrics/recent?limit=1").status_code == 401
    assert client.get("/api/v1/dashboard/status").status_code == 401
    assert client.get("/api/v1/backup/status").status_code == 401
    assert client.get("/api/v1/ai/health").status_code == 401
    assert client.get("/api/workflows/stats").status_code == 401
