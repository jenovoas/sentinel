# Build nativo del backend (Luna, 2026-12-20)

> Este documento conserva el nombre histórico de la rama rescatada; solo cubre la construcción nativa del backend. Promtail y el cambio de `docker-compose.yml` de la rama original quedaron fuera porque Alloy es el agente de logs vigente.

## Diagnóstico y cambio

El build de `backend/Dockerfile` dependía de `backend/app/me60os_core.so`, un artefacto ignorado por Git y ausente en un clon limpio. El Dockerfile ahora compila el módulo con una etapa Rust (`rust:bookworm`) que instala las mismas dependencias de `scripts/build-sentinel-backend-image.sh` (`python3.11`, `python3.11-dev`, `build-essential`, `clang`, `libbpf-dev`, `libelf-dev`, `libzstd-dev`, `zlib1g-dev`, `libssl-dev`, `pkg-config`) y ejecuta:

```sh
PYO3_PYTHON=/usr/bin/python3.11 cargo build --locked --release \
  --package me60os --features extension-module --lib
```

La imagen final `python:3.11-slim` copia `target/release/libme60os_core.so` de la etapa `native-extension` a `./quantum/me60os_core.so`, por lo que el backend se construye sin depender de un `.so` local.

## Verificación

- Clon limpio sin `backend/app/me60os_core.so` ni artefactos locales.
- `docker build --pull -t sentinel-backend-native-build:verify -f backend/Dockerfile .` terminó correctamente.
- La imagen contiene `quantum/me60os_core.so` y el módulo se importa correctamente con Python.
- No se recrearon ni reiniciaron contenedores del proyecto `sentinel-dev`.

## Riesgos

- Cada build limpio compila el crate Rust, aumentando tiempo y espacio de compilación.
- El cambio no modifica el historial del repositorio ni otros servicios.

## Reversión

Revertir el commit de esta rama: elimina la etapa nativa y vuelve a `COPY backend/app/me60os_core.so`; no requiere cambiar el stack activo mientras no se despliegue.
