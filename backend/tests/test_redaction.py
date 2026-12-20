"""Tests that connection credentials never appear in log output."""

import asyncio
import importlib.util
import logging
from pathlib import Path

from app import redis_client as redis_client_module
from app.redaction import mask_url_credentials

REDIS_TEST_URL = "redis://:unit-test-redis-password@redis:6379/0"
DATABASE_TEST_URL = "postgresql+asyncpg://unit-test-db-user:unit-test-db-password@db:5432/app"


def test_mask_url_credentials_redacts_userinfo_and_query_tokens():
    redis_masked = mask_url_credentials(REDIS_TEST_URL)
    assert "unit-test-redis-password" not in redis_masked
    assert redis_masked == "redis://***@redis:6379/0"

    db_masked = mask_url_credentials(DATABASE_TEST_URL)
    assert "unit-test-db-user" not in db_masked
    assert "unit-test-db-password" not in db_masked
    assert db_masked == "postgresql+asyncpg://***@db:5432/app"

    query_masked = mask_url_credentials(
        "postgresql://db:5432/app?sslmode=require&password=unit-test-query-secret"
    )
    assert "unit-test-query-secret" not in query_masked
    assert "sslmode=require" in query_masked
    assert "password=%2A%2A%2A" in query_masked

    safe_url = "redis://localhost:6379/0"
    assert mask_url_credentials(safe_url) == safe_url


def test_redis_client_log_does_not_expose_password(monkeypatch, caplog):
    monkeypatch.setenv("REDIS_URL", REDIS_TEST_URL)
    dummy_client = object()
    monkeypatch.setattr(redis_client_module.redis, "from_url", lambda *_args, **_kwargs: dummy_client)
    monkeypatch.setattr(redis_client_module, "_redis_client", None)

    with caplog.at_level(logging.INFO, logger="app.redis_client"):
        client = asyncio.run(redis_client_module.get_redis_client())

    assert client is dummy_client
    assert "unit-test-redis-password" not in caplog.text
    assert "redis:6379" in caplog.text
    assert "***@redis:6379" in caplog.text
    redis_client_module._redis_client = None


def test_poc_database_url_print_is_masked(monkeypatch, capsys, tmp_path):
    poc_database_path = Path(__file__).resolve().parents[1] / "poc" / "database.py"
    monkeypatch.setenv("DATABASE_URL", f"sqlite:///{tmp_path / 'poc-test.db'}")
    spec = importlib.util.spec_from_file_location("poc_database_under_test", poc_database_path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)

    monkeypatch.setattr(module, "DATABASE_URL", DATABASE_TEST_URL)
    module.print_database_url()
    output = capsys.readouterr().out

    assert "unit-test-db-password" not in output
    assert "unit-test-db-user" not in output
    assert "***@db:5432" in output
