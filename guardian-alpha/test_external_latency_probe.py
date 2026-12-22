"""Regression tests for guardian-alpha/external_latency_probe.py."""

import importlib.util
import sys
from pathlib import Path
from types import ModuleType

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
PROBE_PATH = REPO_ROOT / "guardian-alpha" / "external_latency_probe.py"


@pytest.fixture
def probe_module(monkeypatch):
    fake_quantum = ModuleType("quantum")
    fake_quantum.__path__ = []
    fake_yatra = ModuleType("quantum.yatra_core")
    fake_yatra.S60 = object
    fake_yatra.PI_S60 = object
    monkeypatch.setitem(sys.modules, "quantum", fake_quantum)
    monkeypatch.setitem(sys.modules, "quantum.yatra_core", fake_yatra)

    spec = importlib.util.spec_from_file_location("external_latency_probe_under_test", PROBE_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_legitimate_command_runs_with_argv_and_no_shell(probe_module, tmp_path, monkeypatch):
    calls = []
    real_run = probe_module.subprocess.run

    def spy_run(*args, **kwargs):
        calls.append((args, kwargs))
        return real_run(*args, **kwargs)

    monkeypatch.setattr(probe_module.subprocess, "run", spy_run)

    _, exit_code = probe_module.measure_execution_latency(["ls", str(tmp_path)], timeout=5.0)
    assert exit_code == 0

    cmd, kwargs = calls[0]
    assert cmd[0] == ["ls", str(tmp_path)]
    assert kwargs.get("shell", False) is False
    assert kwargs.get("timeout") == 5.0

    _, string_exit_code = probe_module.measure_execution_latency("ls /tmp", timeout=5.0)
    assert string_exit_code == 0
    assert calls[1][0][0] == ["ls", "/tmp"]


def test_malicious_metacharacters_do_not_execute_commands(probe_module, tmp_path):
    marker = tmp_path / "pwned"
    payloads = [
        f"ls /tmp; touch {marker}",
        f"ls $(touch {marker})",
        f"ls `touch {marker}`",
        ["ls", ";", "touch", str(marker)],
        ["ls", f"$(touch {marker})"],
        ["ls", f"`touch {marker}`"],
    ]

    for payload in payloads:
        _, exit_code = probe_module.measure_execution_latency(payload, timeout=1.0)
        assert exit_code == probe_module.BLOCKED_EXIT_CODE

    assert not marker.exists()


def test_non_allowlisted_executable_is_rejected(probe_module):
    with pytest.raises(probe_module.InvalidProbeCommand):
        probe_module.build_safe_command(["rm", "-rf", "/etc/shadow"])

    with pytest.raises(probe_module.InvalidProbeCommand):
        probe_module.build_safe_command("/tmp/evil-ls")

    with pytest.raises(probe_module.InvalidProbeCommand):
        probe_module.build_safe_command(["ls", 123])

    with pytest.raises(probe_module.InvalidProbeCommand):
        probe_module.build_safe_command("ls 'sin_cerrar")


def test_timeout_and_os_errors_return_error_codes(probe_module, monkeypatch):
    def timeout_run(*args, **kwargs):
        raise probe_module.subprocess.TimeoutExpired(cmd=args[0], timeout=kwargs.get("timeout", 1))

    monkeypatch.setattr(probe_module.subprocess, "run", timeout_run)
    _, timeout_code = probe_module.measure_execution_latency(["ls", "/tmp"], timeout=0.01)
    assert timeout_code == probe_module.TIMEOUT_EXIT_CODE

    def missing_run(*args, **kwargs):
        raise FileNotFoundError("ls")

    monkeypatch.setattr(probe_module.subprocess, "run", missing_run)
    _, os_error_code = probe_module.measure_execution_latency(["ls", "/tmp"], timeout=1.0)
    assert os_error_code == probe_module.OS_ERROR_EXIT_CODE


def test_probe_source_has_no_shell_true_or_os_system():
    source = PROBE_PATH.read_text(encoding="utf-8")
    assert "shell=True" not in source
    assert "os.system" not in source
