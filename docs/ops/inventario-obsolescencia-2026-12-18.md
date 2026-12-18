# Inventario de obsolescencia — auditoría 2026-12-18

> Fuente: 3 auditorías paralelas (scripts/, directorios raíz, docs/env/CI) sobre el
> despliegue vigente (`docker-compose.yml` + `docker-compose.staging.yml`, proyecto
> `sentinel-dev`, 12 servicios). Este documento es la lista etiquetada para aprobación
> y ejecución. Nada se borra sin pase de Jaime.
>
> Regla aplicada (skill `sentinel-comprehension`, CAPA 2): módulos de estudio no se
> eliminan — se etiquetan como MUSEO con encabezado documentado.

## Resumen ejecutivo

| Etiqueta | Ítems | Impacto |
|---|---|---|
| 🔴 CRÍTICO (rompe hoy) | 2 | `.env.example` sin `SENTINEL_JWT_SECRET`; CI `ebpf.yml` roto |
| 🗑️ ELIMINAR | 30 archivos + 2 directorios | ~56 MB de binarios/duplicados, eras Podman/WG/Guacamole/Pinguino |
| ✏️ ACTUALIZAR | 18 archivos | READMEs con enlaces rotos, envs muertas, docs de eras anteriores |
| 🏛️ MUSEO (etiquetar, no borrar) | 6 conjuntos | guardian-alpha, quantum_cooling, bci, mycnet, .soma, quantum/ |
| ✅ VIGENTE | resto | verificado contra compose/CI/docs |

---

## 🔴 CRÍTICO — arreglar primero

1. **`.env.example` sin `SENTINEL_JWT_SECRET`** — `cortex` (auth.rs) la exige ≥32
   bytes; levantar el stack con un `.env` copiado del ejemplo rompe Cortex.
   Añadirla y eliminar `JWT_SECRET` (variable muerta: nadie la lee).
2. **`.github/workflows/ebpf.yml` roto** — `make -C ebpf` sin Makefile (borrado en
   `cb1949ba`). Restaurar `ebpf/Makefile` desde `git show cb1949ba^:ebpf/Makefile`
   o reescribir el workflow contra `ebpf/compilar_ebpf.sh`.

## 🗑️ ELIMINAR (con aprobación)

### scripts/ (20)
- `dashboard_*.json` ×7 (cortex, fix_loki, full_security_telemetry, lattice_nodes,
  master, sentinel_complete, with_verifier_stream) — el provisioning carga otros
  JSON desde `observability/grafana/provisioning/dashboards/json`
- `refactor-*.sh` ×4 (Podman/WireGuard, migración abandonada)
- `configure-guacamole-network.sh` — Guacamole ausente del compose
- `mimir_standalone.yaml` — duplicado de `service-operation/deploy/marte/mimir.yml`
- `test-nginx-auth.sh` — no hay nginx en el compose (LDAP/AD + JWT)
- `startup.sh`, `healthcheck.sh` — stack viejo; `sentinel-health.sh` los declara obsoletos
- `prompts.py` — 214 bytes, solo cabecera de licencia
- `limpiar_caos_manual.sh` — 26 bytes, resto de limpieza
- `investigate_map24.py`, `fix_root_godmode.py`, `reload_ebpf_array_fan.py` — one-off de debugging (host `fan` histórico)
- `backup/legacy/` ×3 — autodeclarado legacy, sustituido por `backup/backup.sh`

### Directorios (2)
- `redis/` — configs de Redis Sentinel HA (marzo 2026); el compose usa `redis:7-alpine` simple
- `quantum_cooling/` — ver MUSEO si Jaime prefiere etiquetar (0 refs, 5 meses sin tocar)

### Raíz (4)
- `Dockerfile.cortex` + `requirements.cortex.txt` — imagen Python del cortex antiguo;
  ningún compose la construye (sustituida por `sentinel-cortex/Dockerfile` Rust)
- `pnpm-lock.yaml` — vacío (168 B); el frontend usa npm
- `uv.lock` — 52 B, exige Python ≥3.13; el backend corre 3.11

### Duplicados / datos runtime (3)
- `service-operation/monitoring/observability/` — duplicado divergente de
  `observability/`; volcar `kill_board.json` si vale y eliminar el resto
- `service-operation/monitoring/host-metrics/data/*.csv` (4,8 MB) — datos runtime versionados; mover a almacenamiento de datos, no a git
- `guardian-alpha/vmlinux.h` (2,6 MB) — duplicado del de `ebpf/`

### Binarios committeados (decisión de política, ~65 MB)
| Binario | Tamaño | Opciones |
|---|---|---|
| `quantum/me60os_core.so` | **49 MB** | duplicado desalineado del artefacto CI; la imagen usa `backend/app/me60os_core.so` (1,1 MB). ELIMINAR del repo (el build lo genera) |
| `sentinel-cortex/sentinel-cortex.bin` | 10,8 MB | artefacto release a mano; CI ya lo compila → gitignore + GitHub Release |
| `services/neural-guard/neural-guard.bin` | 4,2 MB | ídem |
| `quantum/libme60os_core.so` | 1,2 MB | duplicado del anterior |

## ✏️ ACTUALIZAR

| Archivo | Corrección |
|---|---|
| `README.md` | enlace roto a `docs/00_fundamentos/AIOPS_SHIELD_COMMERCIAL.md`; cortex :8000 → :8001; "5 crates" → 6; quitar `gui/src-tauri/` |
| `README_es.md` | enlaces rotos (mykv, openspec); sincronizar con README.md (falta 3.1–3.7) |
| `TODO.md` | rutas rotas post-`cb1949ba`; ítem CI eBPF falso; frontend 3101 → 3000; quitar n8n del stack de 12 |
| `docker-compose.yml` | quitar `JWT_SECRET` muerta del backend |
| `.env.example` | ver CRÍTICO 1; borrar `FENIX_WIREGUARD_IP`, `SENTINEL_BACKEND_PORT` (muertas); comentario systemd → OpenRC |
| `.env.staging.example` | `N8N_URL` → `disabled` (no hay servicio n8n en staging) |
| `scripts/load-workflows.sh` | ruta `./docker/n8n/workflows` → `n8n/workflows` |
| `scripts/test-backup-system.sh` | llama a `scripts/backup-postgres.sh` inexistente → `backup/legacy/backup-postgres.sh` o nuevo |
| `observability/README.md` | retención 90d → 15d (dev); Promtail EOL → Alloy |
| `sentinel-cortex/README.md` | describe diseño antiguo (colector n8n); reescribir al rol actual |
| `n8n/README.md` + guía | URL/Authelia reales; quitar podman-compose y contraseña hardcodeada |
| `systemd/` (11 unidades) | ✅ RESUELTO 2026-12-18 (Jaime): era Alpine/OpenRC vive en rama `alpine_fenix`; vigente es Docker Compose → archivado como museo |
| `scripts/setup-observability-auth.sh` | htpasswd/nginx ya no aplica (LDAP/AD) — mover a museo o eliminar |
| `.cbmignore` | confirmar si el flujo codebase-memory sigue activo |

## 🏛️ MUSEO — etiquetar con encabezado, NO borrar (regla CAPA 2)

| Conjunto | Encabezado propuesto |
|---|---|
| `guardian-alpha/` (43 arch., 3 MB) | "REGISTRO HISTÓRICO — investigación BCI+eBPF 2025-12/2026-01; el LSM vivo está en `ebpf/`" |
| `quantum_cooling/` | "MUSEO — experimento sin módulo localizable; rutas de QUICK_START inexistentes" |
| `bci/` | "MUSEO — experimentos de hardware; sin refs en el despliegue vigente" |
| `mycnet/` | "PROPUESTA — plan de malla; `MYCNET_STREAM_URL=disabled` en vigente" |
| `.soma/` | "PROPUESTA — diseño SOMA; no refleja despliegue vigente" |
| `quantum/` (excepto 5 módulos runtime) | "MUSEO — prototipo; solo `yatra_core.py` + resonantes van a producción (backend/Dockerfile)" |

## ❓ DUDOSOS — requiere decisión de Jaime (24)

Predominan: herramientas de negocio ajeno al core (clientes hosting, Pinguino,
AD/mail), one-off de eBPF/Redis sin refs, y ops recientes sin refs estáticas
(`tenant_compute_storage_*`, `configure-backend-image.sh`, `bootstrap-production-node.sh`,
`package-frontend.sh`, `install_sentinel_tui.sh`, `sentinel_bci_sim.py`,
`translate_md_batch.py`, `test-health-endpoints.sh`, `test-redis-failover.sh`,
`observability-health.sh`, `observability-start.sh`, `load_sentinel_context.sh`,
`sync_ad_mail_identities.py`, `infra-init.py`, `infra-scanner.py`,
`inject_crystal_memories.py`, `populate_*.py`, `eliminar/listar/nuevo-cliente.sh`,
`audit_frozen_silicon.py`, `RECOVERED_quantum_vimana_*`).
Lista completa con motivo en la auditoría de scripts (sesión 2026-12-18).

## DUDOSOS de directorios

- `infrastructure/` (guacamole+nginx fenix) — confirmar estado real del host
- `modules/` vs `services/deployment-orchestrator/terraform/tenant-compute` — duplicado divergente; consolidar antes de decidir
- `authelia/` — servicio per-host activo fuera del compose; confirmar en host
- `sentinel-verifier/` — compila en CI, valioso para pentest, no desplegado; decidir si entra en staging
- `config/` — TODO cita `config/openrc/` (no existe); `config/systemd/` duplica `systemd/`

---

## Plan de ejecución propuesto (por fases, con commit por fase)

1. ~~Fase 0 — críticos~~ ✅ EJECUTADA 2026-12-18 (`2e5fd635`)
2. ~~Fase 1 — eliminaciones seguras~~ ✅ EJECUTADA (`344d963f`; kill_board.json rescatado; host-metrics a gitignore; vmlinux.h de guardian-alpha se conserva: difiere del de ebpf/)
3. ~~Fase 2 — binarios~~ ✅ EJECUTADA (~65 MB fuera del repo; build scripts los regeneran)
4. ~~Fase 3 — actualizaciones doc/env~~ ✅ EJECUTADA (excepto systemd/, setup-observability-auth.sh→museo, .cbmignore y sync completo README_es)
5. ~~Fase 4 — museos~~ ✅ EJECUTADA (encabezados en guardian-alpha, quantum_cooling, bci, mycnet, .soma, quantum/)
6. **Fase 5 — dudosos**: PENDIENTE — tras decisión de Jaime (24 ítems + systemd/)

Verificación por fase: suite local (pytest/node/cargo) + smoke del stack tras cada una.
