# 🚨 Descubrimiento Crítico: Alteración Dinámica de Memoria en BPF Map ID 24 (`sentinel-gamma-watchdog`)

> **Servidor:** Fan (`10.88.0.1`)  
> **Mapa Afectado:** `god_mode_uids` (BPF Map ID 24)  
> **Proceso Activo Reescritor:** `sentinel-gamma-watchdog.service` (PID `979338`)  
> **Fecha:** 29 de Julio, 2026

> **Cotejo de estado 2026-12-05 — informe histórico, no instrucción operativa.**
> El informe documenta una observación atribuida a un host/proceso/mapa en julio de
> 2026; esta sesión no accedió a ese runtime y no confirma el estado del mapa ni del
> servicio en vivo. En el código actual (`ebpf/gamma_watchdog.c`, `main` en `ffdbfbf`),
> el watchdog abre `known_peer_prog_ids` y `gamma_heartbeat`, registra IDs de programas
> peer en el primer mapa y actualiza el heartbeat. No abre ni escribe `god_mode_uids`.
> Por tanto, la atribución de la reescritura a este binario no está respaldada por el
> código actual. No aplicar la recomendación de modificar el mapa ni iniciar enforcement
> basándose en este documento; cualquier discrepancia requiere evidencia nueva del nodo
> activo y su versión exacta. La preparación local no equivale a verificación ni despliegue.

---

## 🔬 Evidencia Empírica del Comportamiento Dinámico

Al actualizar manualmente el Mapa BPF ID 24 mediante `bpftool`:

1. **Escritura Manual**: `sudo bpftool map update id 24 key hex 00 00 00 00 value hex 01` $\rightarrow$ `value: 01` (OK).
2. **Dump 2 Segundos Después (`bpftool map dump id 24`)**:
   - `key: 00 00 00 00  value: ca` (El valor conmuta automáticamente a bytes de rotación dinámica `ca`, `d4`, `fd`, `ef`).

---

## ⚠️ Causa Raíz Atribuida en el Informe Histórico (no verificada en el código actual)

El daemon en segundo plano **`sentinel-gamma-watchdog.service`** (PID `979338`) mantiene abierto y bloqueado el Mapa BPF ID 24 (`god_mode_uids`) reescribiendo continuamente los tokens de desafío (*challenge tokens*) y estado de presencia cada 17 segundos.

### ⚠️ Conclusión que el informe atribuyó entonces (no confirmada actualmente):
- **NO debes confiar únicamente en reportes estáticos**.
- Si hubiéramos activado el enforzamiento estricto del LSM asumiendo que `root` estaba fijo en `0x01`, **`sentinel-gamma-watchdog` habría sobreescrito la clave de root en el siguiente ciclo**, bloqueando el acceso al sistema.
- **Recomendación histórica:** Ajustar la lógica del `gamma-watchdog` para persistir el passthrough estático de `root` y `jnovoas` mientras rota tokens de agentes AI. Esta recomendación queda suspendida: el código actual revisado no contiene esa ruta de escritura y no se ha cotejado el runtime en el nodo.

