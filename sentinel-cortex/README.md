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

## Verificación local

```bash
cargo test --workspace          # suite Rust completa
cargo build --release -p sentinel-cortex
scripts/build-sentinel-cortex-image.sh <tag>   # regenera .bin y la imagen
```

El smoke del stack espera `/health` en `127.0.0.1:8001` → 200.
