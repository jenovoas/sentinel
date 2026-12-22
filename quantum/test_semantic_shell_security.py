"""Regression tests for command execution hardening in quantum/semantic_shell.py."""

import asyncio
import importlib.util
import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SHELL_PATH = REPO_ROOT / "quantum" / "semantic_shell.py"


@pytest.fixture
def shell_module(monkeypatch):
    fake_router_module = type(sys)("semantic_router")
    fake_router_module.SemanticRouter = type("SemanticRouter", (), {})
    monkeypatch.setitem(sys.modules, "semantic_router", fake_router_module)
    monkeypatch.syspath_prepend(str(REPO_ROOT / "quantum"))

    spec = importlib.util.spec_from_file_location("semantic_shell_under_test", SHELL_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class _OracleRouter:
    async def classify_intent(self, _user_input):
        return ("QUERY_ORACLE", "test")


def test_oracle_query_with_metacharacters_is_single_argument(shell_module, tmp_path, monkeypatch):
    output_path = tmp_path / "args.json"
    marker = tmp_path / "pwned"
    recording_script = tmp_path / "record_args.py"
    recording_script.write_text(
        "import json, sys\n"
        "from pathlib import Path\n"
        f"Path({str(output_path)!r}).write_text(json.dumps(sys.argv[1:]), encoding='utf-8')\n",
        encoding="utf-8",
    )
    payload = f"pregunta; touch {marker}; echo $(touch {marker}); `touch {marker}`"

    monkeypatch.setattr(shell_module, "ORACLE_SCRIPT", recording_script)
    monkeypatch.setattr(shell_module.time, "sleep", lambda _seconds: None)

    calls = []
    real_run = shell_module.subprocess.run

    def spy_run(*args, **kwargs):
        calls.append((args, kwargs))
        return real_run(*args, **kwargs)

    monkeypatch.setattr(shell_module.subprocess, "run", spy_run)

    shell = shell_module.SemanticShell.__new__(shell_module.SemanticShell)
    shell.router = _OracleRouter()

    asyncio.run(shell.process_command(payload))

    assert not marker.exists()
    assert json.loads(output_path.read_text(encoding="utf-8")) == [payload]
    assert len(calls) == 1
    cmd, kwargs = calls[0]
    assert isinstance(cmd[0], list)
    assert cmd[0][-1] == payload
    assert kwargs.get("shell", False) is False
    assert kwargs.get("timeout") == shell_module.SCRIPT_TIMEOUT_SECONDS


def test_oracle_rejects_invalid_input_without_subprocess(shell_module, monkeypatch):
    calls = []

    def fake_run(*args, **kwargs):
        calls.append((args, kwargs))
        return SimpleNamespace(returncode=0)

    monkeypatch.setattr(shell_module.subprocess, "run", fake_run)
    monkeypatch.setattr(shell_module.time, "sleep", lambda _seconds: None)

    shell = shell_module.SemanticShell.__new__(shell_module.SemanticShell)
    shell.router = _OracleRouter()

    invalid_inputs = (
        "",
        "   ",
        "consulta\x00con_nulo",
        "x" * (shell_module.MAX_ORACLE_QUERY_LENGTH + 1),
    )
    for payload in invalid_inputs:
        asyncio.run(shell.process_command(payload))

    assert calls == []


def test_oracle_timeout_and_os_errors_are_handled(shell_module, monkeypatch):
    def timeout_run(*args, **kwargs):
        raise shell_module.subprocess.TimeoutExpired(cmd=args[0], timeout=kwargs.get("timeout", 1))

    monkeypatch.setattr(shell_module.subprocess, "run", timeout_run)
    assert shell_module.run_oracle_query("hola") is None

    def missing_run(*args, **kwargs):
        raise FileNotFoundError("python")

    monkeypatch.setattr(shell_module.subprocess, "run", missing_run)
    assert shell_module.run_oracle_query("hola") is None


@pytest.mark.parametrize(
    ("user_input", "expected_script", "expected_args"),
    [
        ("abre el dashboard", "sentinel_dashboard.py", []),
        ("haz un scan", "quantum_scanner.py", ["RESONANT_ARCH_SPECS.md"]),
        ("activa lattice", "quantum_lattice.py", []),
        ("audit truth", "TRUTHSYNC_FULL_SYSTEM_AUDIT.py", []),
    ],
)
def test_system_actions_use_fixed_argv_without_shell(
    shell_module,
    monkeypatch,
    user_input,
    expected_script,
    expected_args,
):
    calls = []

    def fake_run(*args, **kwargs):
        calls.append((args, kwargs))
        return SimpleNamespace(returncode=0)

    monkeypatch.setattr(shell_module.subprocess, "run", fake_run)

    shell = shell_module.SemanticShell.__new__(shell_module.SemanticShell)
    shell.execute_system_action(f"{user_input}; touch /tmp/pwned; $(id)", "test")

    assert len(calls) == 1
    cmd, kwargs = calls[0]
    expected = [
        sys.executable,
        str(shell_module.QUANTUM_DIR / expected_script),
        *(str(shell_module.QUANTUM_DIR / arg) for arg in expected_args),
    ]
    assert cmd[0] == expected
    assert kwargs.get("shell", False) is False
    assert kwargs.get("timeout") == shell_module.SCRIPT_TIMEOUT_SECONDS
    assert "touch" not in " ".join(cmd[0])


def test_clear_uses_subprocess_without_shell_and_falls_back_on_error(shell_module, monkeypatch):
    calls = []

    def fake_run(*args, **kwargs):
        calls.append((args, kwargs))
        return SimpleNamespace(returncode=0)

    monkeypatch.setattr(shell_module.subprocess, "run", fake_run)
    shell = shell_module.SemanticShell.__new__(shell_module.SemanticShell)
    shell.clear()

    assert calls[0][0] == (["clear"],)
    assert calls[0][1].get("shell", False) is False

    def broken_run(*args, **kwargs):
        raise OSError("clear no disponible")

    monkeypatch.setattr(shell_module.subprocess, "run", broken_run)
    shell.clear()


def test_semantic_shell_source_has_no_os_system_or_shell_true():
    source = SHELL_PATH.read_text(encoding="utf-8")
    assert "os.system" not in source
    assert "shell=True" not in source
