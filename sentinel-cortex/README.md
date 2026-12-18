# 🧠 Sentinel Cortex — Decision Engine (Rust/Axum)

**Patent Claim 2**: Multi-factor cognitive threat assessment system.

> 2026-12-18: este README fue reescrito. La versión anterior describía la era
> Python del cortex con playbooks en n8n — arquitectura obsoleta. El cortex
> vigente es el crate Rust de este directorio.

## Rol en el despliegue vigente

`sentinel-cortex` es el núcleo cognitivo de Sentinel: mantiene el retículo
SHM (`/dev/shm/me60os_lattice`, 67.951 nodos, doble carril A/B), ejecuta el
drive continuo del cristal fonónico (QHC), consume eventos eBPF
(`ebpf_cortex_bridge` → ringbufs de `me-60os-core`) y expone la API que
consumen el backend FastAPI, el frontend Next.js y Grafana.

- **Imagen**: `sentinel-cortex/Dockerfile` copia el binario release
  (`sentinel-cortex.bin`, generado por `scripts/build-sentinel-cortex-image.sh`
  desde fuente — artefacto, no versionado).
- **Puerto**: `:8001` (env `SENTINEL_PORT`).
- **Auth**: JWT propio — requiere `SENTINEL_JWT_SECRET` (≥32 bytes, ver
  `.env.example`).

## API principal (Axum)

| Ruta | Método | Descripción |
|---|---|---|
| `/health` | GET | Salud del servicio |
| `/metrics` | GET | Métricas Prometheus |
| `/api/v1/lattice` | GET | Estado del retículo SHM |
| `/api/v1/lattice/hologram` | GET | Datos de holograma del lattice |
| `/api/v1/sentinel_status` | GET | Estado global del Sentinel |
| `/api/v1/qhc/status` | GET | Estado del reloj de cristal cuántico (QHC) |
| `/api/v1/crystal_runtime/status` | GET | Runtime del cristal |
| `/api/v1/truth_claim` | POST | Ingesta de truth claims |
| `/api/v1/phonon_lattice` | GET | Estado del retículo fonónico |
| `/api/v1/backup/status` | GET | Estado de respaldo |
| `/api/v1/ai/query` | POST | Consulta del dashboard AI |
| `/api/v1/dashboard/status` | GET | Estado del dashboard |

## Variables de entorno relevantes

| Variable | Uso |
|---|---|
| `SENTINEL_PORT` | Puerto HTTP (default 8001) |
| `SENTINEL_JWT_SECRET` | Secreto JWT, obligatorio, ≥32 bytes |
| `REDIS_URL` | Redis (default `redis://127.0.0.1:6379`) |
| `SENTINEL_CRYSTAL_RUNTIME` | `1` activa el runtime del cristal |
| `SENTINEL_EBPF_PREOPEN` | `1` pre-abre el bridge eBPF |
| `EBPF_MONITOR_PATH` | Ruta del monitor eBPF |
| `SENTINEL_SUPERCONDUCTOR` | `1` activa el modo superconductor |

## Código

```
sentinel-cortex/src/
├── main.rs              Arranque, router Axum, SHM, drive continuo
├── auth.rs              JWT (AuthConfig::from_env)
├── collectors/          Fuentes de eventos
├── detectors/           Detección (incl. PortalDetector)
├── engine/              Motor de decisión
├── ebpf_cortex_bridge.rs  Puente ringbuf eBPF (me-60os-core)
├── dashboard.rs         Handlers de dashboard
└── qhc_client.rs        Estado QHC
```

## Perfil de CPU medido y semántica de /health

> Ver `docs/ops/diagnostico-cortex-cpu-2026-12-18.md` para la medición completa
> con referencias de código. Resumen para agentes (no especular de nuevo):

- CPU en vivo: **29 %** de un núcleo tras las optimizaciones del 2026-12-18
  (antes 61-62 %); hilo dominante = `sentinel-crysta` (CrystalRuntime). El loop
  **sí duerme** entre deadlines; el costo restante es la física SPA por nodo
  (`oscillate`/`sin` Taylor) y el ancho de banda de SHM materializado en cada
  sync (el shift QHC se difiere a `sync_shm`/`step`/`phase_align`/`persist`).
- El objetivo GAP de 5-6 % de CPU NO tiene corrida funcional demostrada
  (vault doc 27, sección "Procedencia del objetivo de CPU").
- `/health` publica dos registros sin ocultar ninguno:
  - `coherence` (top-level, raw) = coherencia **bio** del PortalDetector
    (0..12.960.000; en vivo ≈72 %).
  - `lattice_coherence_percent`, `dual_lane_portal_open`, `bio_portal_open`,
    `lattice_portal_open` = estado honesto del bio-resonador y del portal
    (0 y cerrado sin eBPF).
- `/metrics` no expone portal/coherencia (solo energía, retención y
  amplitudes/fases por nodo) — Prometheus no puede alertar el portal hoy.

## Verificación local

```bash
cargo test --workspace          # suite Rust completa
cargo build --release -p sentinel-cortex
scripts/build-sentinel-cortex-image.sh <tag>   # regenera .bin y la imagen
```

El smoke del stack espera `/health` en `127.0.0.1:8001` → 200.
