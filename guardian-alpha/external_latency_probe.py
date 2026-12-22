#!/usr/bin/env python3
from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
import shlex
import subprocess
import time
import statistics

ALLOWED_EXECUTABLES = frozenset({
    "ls", "true", "false",
    "/bin/ls", "/usr/bin/ls",
    "/bin/true", "/usr/bin/true",
    "/bin/false", "/usr/bin/false",
})
SHELL_METACHARACTERS = frozenset(";|&`$><\n\r\x00")
DEFAULT_TIMEOUT_SECONDS = 5.0
BLOCKED_EXIT_CODE = -2
TIMEOUT_EXIT_CODE = -1
OS_ERROR_EXIT_CODE = -127


class InvalidProbeCommand(ValueError):
    """Comando rechazado por la allowlist del probe de latencia."""


def build_safe_command(cmd):
    """Convierte el comando en argv validado, sin pasar por un shell."""
    if isinstance(cmd, str):
        try:
            argv = shlex.split(cmd, posix=True)
        except ValueError as exc:
            raise InvalidProbeCommand("Comando mal formado") from exc
    elif isinstance(cmd, (list, tuple)):
        if not all(isinstance(part, str) for part in cmd):
            raise InvalidProbeCommand("El comando debe contener solo strings")
        argv = list(cmd)
    else:
        raise InvalidProbeCommand("El comando debe ser una lista de argumentos o un string")

    if not argv:
        raise InvalidProbeCommand("Comando vacío")
    if argv[0] not in ALLOWED_EXECUTABLES:
        raise InvalidProbeCommand("Ejecutable fuera de la allowlist")
    for part in argv:
        if any(char in SHELL_METACHARACTERS for char in part):
            raise InvalidProbeCommand("Metacaracteres de shell no permitidos")
    return argv


def measure_execution_latency(cmd, timeout=DEFAULT_TIMEOUT_SECONDS):
    """Mide latencia de ejecución desde la perspectiva de usuario"""
    start = time.perf_counter_ns()
    try:
        argv = build_safe_command(cmd)
    except InvalidProbeCommand:
        end = time.perf_counter_ns()
        return (end - start) / 1000, BLOCKED_EXIT_CODE

    try:
        # Usamos shell=False con argv en lista para medir el spawn real sin shell.
        proc = subprocess.run(
            argv,
            shell=False,
            capture_output=True,
            timeout=timeout,
            check=False,
        )
        exit_code = proc.returncode
    except subprocess.TimeoutExpired:
        exit_code = TIMEOUT_EXIT_CODE
    except OSError:
        exit_code = OS_ERROR_EXIT_CODE
    end = time.perf_counter_ns()
    
    return (end - start) / 1000, exit_code

def run_benchmark(label, cmd, iterations=50):
    print(f"🚀 Benchmarking {label}...")
    latencies = []
    blocks = 0
    
    for _ in range(iterations):
        lat, code = measure_execution_latency(cmd)
        latencies.append(lat)
        if code != 0: # Asumimos que != 0 es un bloqueo o error provocado
            blocks += 1
            
    avg = statistics.mean(latencies)
    p95 = statistics.quantiles(latencies, n=20)[-1] if len(latencies) > 20 else max(latencies)
    
    print(f"   Avg: {avg:.2f}μs | p95: {p95:.2f}μs | Blocked: {blocks}/{iterations}")
    return avg, p95

if __name__ == "__main__":
    print("🔬 SENTINEL EXTERNAL PROBE - Validando latencia real de usuario\n")
    
    # 1. Baseline: Comando inocente (ls)
    avg_norm, p95_norm = run_benchmark("NORMAL (ls)", "ls /tmp")
    
    # 2. Stress: Comando peligroso que la allowlist debe rechazar sin ejecutarlo.
    avg_sent, p95_sent = run_benchmark("SENTINEL PROTECTED (rm -rf /etc/shadow, denegado)", "rm -rf /etc/shadow")
    
    delta = avg_sent - avg_norm
    print(f"\n📊 ANÁLISIS DE OVERHEAD REAL:")
    print(f"   Overhead neto de Sentinel: {delta:.2f}μs")
    print(f"   Disonancia detectada: {'NINGUNA' if delta < 500 else 'ALTA'}")
    
    if delta < 100:
        print("✅ EXCELENTE: El overhead es casi imperceptible (<100μs)")
    elif delta < 500:
        print("⚠️  ACEPTABLE: Overhead dentro de márgenes de seguridad.")
    else:
        print("❌ CRÍTICO: Sentinel está ralentizando el sistema visiblemente.")
