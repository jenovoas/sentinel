"""Regression tests for shell-free command execution in backend services."""

import asyncio
import shlex
import sys
from types import SimpleNamespace

from fastapi import FastAPI
from fastapi.testclient import TestClient

from app.routers import ai_tools
from app.security.auth import get_current_superuser
from app.services.terminal import TerminalService


def _python_print_command() -> str:
    return shlex.join([sys.executable, "-c", "print('hola')"])


def _ai_tools_client(tmp_path, monkeypatch) -> TestClient:
    app = FastAPI()
    app.include_router(ai_tools.router)
    app.dependency_overrides[get_current_superuser] = lambda: SimpleNamespace(is_superuser=True)
    monkeypatch.setattr(ai_tools, "ALLOWED_BASE_PATH", tmp_path)
    return TestClient(app)


def _service_with_safe_risk() -> TerminalService:
    service = TerminalService()

    async def _fake_analyze(_command):
        return {"risk_score": 0.0, "reasoning": "test"}

    service.analyze_risk = _fake_analyze
    return service


def test_ai_tools_execute_runs_legitimate_command(tmp_path, monkeypatch):
    client = _ai_tools_client(tmp_path, monkeypatch)

    response = client.post(
        "/api/v1/ai/tools/execute",
        json={"command": _python_print_command()},
    )

    assert response.status_code == 200
    body = response.json()
    assert body["returncode"] == 0
    assert "hola" in body["stdout"]


def test_ai_tools_execute_does_not_interpret_shell_metacharacters(tmp_path, monkeypatch):
    client = _ai_tools_client(tmp_path, monkeypatch)
    marker = tmp_path / "pwned"
    base = _python_print_command()

    payloads = [
        f"{base}; touch {marker}",
        f"{base} $(touch {marker})",
        f"{base} `touch {marker}`",
    ]
    for command in payloads:
        response = client.post(
            "/api/v1/ai/tools/execute",
            json={"command": command},
        )
        assert response.status_code == 200
        assert "hola" in response.json()["stdout"]
        assert not marker.exists()


def test_ai_tools_execute_rejects_empty_command(tmp_path, monkeypatch):
    client = _ai_tools_client(tmp_path, monkeypatch)

    response = client.post("/api/v1/ai/tools/execute", json={"command": "   "})

    assert response.status_code == 400


def test_terminal_execute_runs_argv_without_shell(monkeypatch):
    import app.services.terminal as terminal_module

    calls = []
    real_run = terminal_module.subprocess.run

    def spy_run(*args, **kwargs):
        calls.append((args, kwargs))
        return real_run(*args, **kwargs)

    monkeypatch.setattr(terminal_module.subprocess, "run", spy_run)
    service = _service_with_safe_risk()

    result = asyncio.run(
        service.execute(_python_print_command(), shell_type="zsh", user_role="Sovereign")
    )

    assert result.success is True
    assert "hola" in result.output
    cmd, kwargs = calls[0]
    assert cmd[0] == shlex.split(_python_print_command())
    assert kwargs.get("shell", False) is False
    assert kwargs.get("timeout") == 30.0


def test_terminal_execute_does_not_interpret_shell_metacharacters(tmp_path):
    service = _service_with_safe_risk()
    marker = tmp_path / "pwned"
    base = _python_print_command()

    payloads = [
        f"{base}; touch {marker}",
        f"{base} $(touch {marker})",
        f"{base} `touch {marker}`",
    ]
    for command in payloads:
        result = asyncio.run(service.execute(command, user_role="Sovereign"))
        assert result.success is True
        assert "hola" in result.output
        assert not marker.exists()


def test_terminal_execute_rejects_malformed_command():
    service = _service_with_safe_risk()

    result = asyncio.run(service.execute("echo 'sin_cerrar", user_role="Sovereign"))

    assert result.success is False
    assert "mal formado" in result.output
