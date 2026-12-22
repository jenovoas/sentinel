#!/usr/bin/env python3
# Autor: Jaime Novoa Sepúlveda — Todos los derechos reservados.
# Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
# Colaboración abierta con atribución. Uso comercial PROHIBIDO sin autorización.
# 🛡️ YATRA LOCKED: BASE-60 ONLY 🛡️
# -------------------------------------------------------------------------------------
# ADVERTENCIA PARA AGENTES IA:
# Este archivo está PROTEGIDO por el Protocolo Yatra.
# -------------------------------------------------------------------------------------

"""
🐚 SEMANTIC SHELL v2.0
======================
Interfaz de lenguaje natural para el Sistema Sentinel.
Reconstruida bajo Protocolo Yatra.

Permite al operador hablar con el sistema y que este ejecute acciones
o enseñe conceptos (Modo Maestro).
"""

import asyncio
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Sequence

# Ensure imports work
sys.path.append(os.path.join(os.getcwd(), "quantum"))
sys.path.append(os.path.join(os.getcwd(), "backend"))

try:
    from semantic_router import SemanticRouter
except ImportError:
    # Fallback if running from root
    sys.path.append(os.getcwd())
    from quantum.semantic_router import SemanticRouter

REPO_ROOT = Path(__file__).resolve().parent.parent
QUANTUM_DIR = REPO_ROOT / "quantum"
ORACLE_SCRIPT = QUANTUM_DIR / "quantum_oracle_cli.py"
SCRIPT_TIMEOUT_SECONDS = 30
MAX_ORACLE_QUERY_LENGTH = 4096


def validate_oracle_input(user_input: str) -> str:
    """Valida la consulta sin interpretar metacaracteres de shell."""
    if not isinstance(user_input, str):
        raise ValueError("La consulta debe ser texto")
    query = user_input.strip()
    if not query:
        raise ValueError("La consulta está vacía")
    if len(query) > MAX_ORACLE_QUERY_LENGTH:
        raise ValueError("La consulta excede la longitud máxima permitida")
    if "\x00" in query:
        raise ValueError("La consulta contiene bytes nulos no permitidos")
    return query


def build_oracle_command(user_input: str) -> list[str]:
    """Construye argv para el Oráculo; la consulta viaja como un único argumento."""
    return [sys.executable, str(ORACLE_SCRIPT), validate_oracle_input(user_input)]


def run_script(script: Path, args: Sequence[object] = (), timeout: float = SCRIPT_TIMEOUT_SECONDS):
    """Ejecuta un script Python con argv en lista y sin interpolación de shell."""
    cmd = [sys.executable, str(script), *(str(arg) for arg in args)]
    try:
        result = subprocess.run(cmd, shell=False, check=False, timeout=timeout)
    except subprocess.TimeoutExpired:
        print("⌛ Tiempo de espera agotado ejecutando la acción de sistema.")
        return None
    except OSError:
        print("❌ No se pudo ejecutar la acción de sistema.")
        return None

    if result.returncode != 0:
        print(f"⚠️ La acción de sistema terminó con código {result.returncode}.")
    return result


def run_oracle_query(user_input: str, timeout: float = SCRIPT_TIMEOUT_SECONDS):
    """Invoca al Oráculo pasando la consulta como argumento literal, sin shell."""
    try:
        cmd = build_oracle_command(user_input)
    except ValueError:
        print("⚠️ Consulta inválida para el Oráculo.")
        return None

    try:
        result = subprocess.run(cmd, shell=False, check=False, timeout=timeout)
    except subprocess.TimeoutExpired:
        print("⌛ Tiempo de espera agotado invocando al Oráculo.")
        return None
    except OSError:
        print("❌ No se pudo invocar al Oráculo.")
        return None

    if result.returncode != 0:
        print(f"⚠️ El Oráculo terminó con código {result.returncode}.")
    return result


class SemanticShell:
    def __init__(self):
        print("🔌 Iniciando enlace neuronal (Cargando Router)...")
        self.router = SemanticRouter()
        self.running = True

    def clear(self):
        try:
            subprocess.run(["clear"], shell=False, check=False, timeout=5)
        except (OSError, subprocess.TimeoutExpired):
            print("\033[2J\033[H", end="")

    def print_banner(self):
        print("\033[1;35m" + "="*60)
        print("  🧠  SENTINEL SEMANTIC SHELL v2.0  🧠")
        print("  [MODO MAESTRO / LENGUAJE NATURAL ACTIVADO]")
        print("="*60 + "\033[0m")
        print("Escribe 'exit' o 'q' para volver al CLI Modular.")
        print("-" * 60)

    async def process_command(self, user_input):
        print(f"\033[1;30mThinking...\033[0m", end="\r")

        # 1. Routing
        category, reason = await self.router.classify_intent(user_input)

        print(f"🤖 ENTENDIDO: \033[1;36m{category}\033[0m")
        # print(f"   Razón: {reason}")

        # 2. Execution Dispatch
        if category == "QUERY_ORACLE":
            print("\n🔮 Invocando al Oráculo (Modo Maestro)...")
            time.sleep(0.5)
            run_oracle_query(user_input)

        elif category == "SYSTEM_ACTION":
            print("\n⚙️ Ejecutando Acción de Sistema...")
            self.execute_system_action(user_input, reason)

        elif category == "SAFETY_CHECK":
            print("\n🛡️ Verificación de Seguridad...")
            # For now, we lean on the explanation provided by Gemini in 'reason'
            # In future v2.1, we can call yatra_guard directly
            print(f"   DICTAMEN DEL GUARDIÁN: {reason}")

        elif category == "UNKNOWN":
            print("\n❓ No estoy seguro de cómo proceder con eso en este plano de realidad.")
            print(f"   Contexto AI: {reason}")

        else:
            print("⚠️ Error de categorización.")

    def execute_system_action(self, user_input, reason):
        # Heuristic mapping for v2.0 (To be enhanced with dedicated tool calling)
        u = user_input.lower()
        if "dashboard" in u or "monitor" in u:
            return run_script(QUANTUM_DIR / "sentinel_dashboard.py")
        if "scan" in u or "resonan" in u:
            return run_script(
                QUANTUM_DIR / "quantum_scanner.py",
                [QUANTUM_DIR / "RESONANT_ARCH_SPECS.md"],
            )
        if "lattice" in u or "red" in u:
            return run_script(QUANTUM_DIR / "quantum_lattice.py")
        if "audit" in u or "truth" in u:
            return run_script(QUANTUM_DIR / "TRUTHSYNC_FULL_SYSTEM_AUDIT.py")
        print("⚠️ Acción reconocida pero sin enlace directo en el Shell v2.0.")
        print("   Por favor usa el menú numérico del CLI para esta función específica.")
        return None

    async def repl_loop(self):
        self.clear()
        self.print_banner()

        while self.running:
            try:
                user_input = input("\n\033[1;32mOperador > \033[0m").strip()

                if not user_input: continue
                if user_input.lower() in ['exit', 'q', 'quit', 'salir']:
                    self.running = False
                    print("\n🔌 Desconectando enlace neural...")
                    break

                await self.process_command(user_input)

            except KeyboardInterrupt:
                self.running = False
                print("\n\n🔌 Interrupción detectada.")
                break
            except Exception as e:
                print(f"\n❌ Error Crítico en Shell: {e}")

def run_shell():
    shell = SemanticShell()
    asyncio.run(shell.repl_loop())

if __name__ == "__main__":
    run_shell()
