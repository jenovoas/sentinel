# Diagnóstico medido — CPU de sentinel-cortex (2026-12-18)

> Regla aplicada (skill `sentinel-runtime-verification`): medir, no especular.
> Todo número de este documento proviene de una medición en vivo o del código
> fuente citado. No se propone ningún cambio de diseño: el drive continuo y la
> respiración QHC no se tocan (CAPA 2). Este documento registra el estado
> implementado para que los agentes no re-especulen.

## Entorno medido

- Host: laptop de desarrollo, despliegue Docker Compose (`sentinel-dev`).
- Contenedor: `sentinel-cortex` (imagen `sentinel-cortex:latest` con
  `SENTINEL_CRYSTAL_RUNTIME=1`, sin eBPF: `SENTINEL_XDP...`=0, ringbuf
  `/sys/fs/bpf/sentinel/events` inaccesible → bridge reintenta cada 2 s).
- Duración del proceso al medir: ~9 h wall (16.245 s de CPU del hilo caliente).

## Medición

| Fuente | Valor |
|---|---|
| `docker stats` | **62,58 %** de un núcleo, 128 MiB RSS |
| `ps -T` hilo `sentinel-crysta` (CrystalRuntime) | **61,4 %**, resto ~0 % |
| Duty cycle por muestreo de `/proc/<tid>/stat` (300 muestras × 10 ms) | ~50 % running |
| Syscalls | sin `strace`/`perf`/`gdb` en host; análisis por código |

## Desglose por código (lo que hace cada ciclo)

Ciclo DTC: **23,9 ms** (`DTC_TICK_INTERVAL_NS = 23_939_835`,
`sentinel-cortex/src/memory/crystal_runtime.rs:40`), modulado por QHC entre
41,02–43,52 mHz (`me-60os-core/src/qhc.rs:40`, patrón 10,5,6,5; Salto-17 cada
68 ticks). Malla: **67.951 nodos × 2 carriles**.

| Trabajo | Frecuencia | Costo por evento | Fuente |
|---|---|---|---|
| `apply_phase_shift` × 2 carriles | cada tick (≈42/s) | 2 × 67.951 conversiones `SPA to_raw→checked_add→from_raw` ≈ 135.902 iter/tick ≈ **5,7 M iter/s** | `main.rs:291-293`, `resonant_matrix.rs:259` |
| `step()` S60PID + `apply_sympathetic_coupling` + `sync_shm` | cada 500 ms | 2 carriles × O(6N) con `Vec` por nodo + copia SHM 2 × 13 MB | `crystal_runtime.rs:381-425`, `main.rs:816` |
| `status()` (telemetría) | cada 20 ticks (≈0,48 s) | 2 × `total_energy()` = 2 × 67.951 | `crystal_runtime.rs:501`, `main.rs:418` |
| `sync_shm` desde tick DTC | cada 68 ticks (≈1,63 s) | 2 × 13 MB `copy_nonoverlapping` | `crystal_runtime.rs:275-280`, `resonant_matrix.rs:346` |
| `entropy_reset` + `lattice_gc` | cada 68 ticks | 2 × 67.951 | `crystal_runtime.rs:283-285,596` |

**Conclusión medida**: el consumo domina en `apply_phase_shift` — el shift QHC
es común a todos los nodos (verificado en SHM: R_A=R_B=1.000000), pero se
aplica convirtiendo el SPA de **cada nodo** de representación sexagesimal a
raw y de vuelta (i128 con ~10 divisiones en `from_raw`), 135.902 veces por
tick a 41,77 Hz. El hilo duerme entre deadlines (~50 % del tiempo) y quema el
resto en esa conversión. No hay spin-loop ni busy-wait: el loop duerme con
`std::thread::sleep(next_deadline)` (`main.rs:441`).

## Coherencia con el histórico

Doc vault `27_GAP_Sistema_Integral.md` registra 78,27 % (`d8c109b9`), 77,51 %
(`d7f0530c`) y ~60 % asociado a `73607764` (PortalDetector + reset 68 ticks).
El **61-62 % medido hoy es consistente** con ese último estado. El objetivo
GAP de 5-6 % sigue **sin corrida funcional demostrada** (doc 27, sección
"Procedencia del objetivo de CPU"); no se encontró en los historiales y este
documento no lo valida ni lo refuta.

## Estado honesto de /health (verificado en código y en vivo)

`/health` publica AMBOS registros, sin ocultar ninguno
(`sentinel-cortex/src/main.rs:1047`):

- `coherence` (top-level) = coherencia **bio** del PortalDetector
  (`resonance.get_coherence_raw()`). En vivo: 9.340.328 de
  `SPA::SCALE_0`=12.960.000 → **72,07 %**, consistente con la energía por nodo
  medida en SHM (A=0,7001 / B=0,7000, umbral de pase 0,90).
- `lattice_coherence_raw` / `lattice_coherence_percent` = coherencia del
  **bio-resonador** (sin eBPF no llega entropía → 0).
- `dual_lane_portal_open` / `lattice_portal_open` / `bio_portal_open` = **false**
  (portal cerrado; `tasks_in_portal: 2371`, `tasks_critical: 528` retenidos).

Corrección al diagnóstico de sesión anterior: NO hay "maquillaje" en `/health`
— los campos honestos existen y se publican. Lo que sí ocurre: el número
top-level `coherence` se expresa en raw sin porcentaje, y `/metrics` **no
expone** portal/coherencia/convergencia (solo energía, retención y 67.951
amplitudes/fases por nodo), por lo que Prometheus no puede alertar sobre el
estado del portal. Exponerlo sería una adición de observabilidad pendiente de
decisión.

## Optimización aplicada (2026-12-18, aprobada por Jaime) y resultado medido

Cambios de rendimiento puro con semántica EXACTA (commits posteriores a este
diagnóstico; equivalencia validada por 6 tests contra la referencia
`from_raw(to_raw+to_raw)`):

1. `apply_phase_shift` (me-60os-core): camino rápido por componentes con
   acarreo cuando shift y fase están normalizados; fallback por raw en caso
   contrario. Bench release: 1,13 ms → 0,93 ms/call. El costo real resultó ser
   ancho de banda de memoria (13 MB/carril/tick), no las conversiones.
2. `step()` (me-60os-core): vecinos hexagonales en array de stack en vez de
   `Vec::with_capacity(6)` por nodo (−136k allocs/step). Bench: 40,5 → 37,0 ms.
3. `/metrics` (sentinel-cortex): gauges nuevos `sentinel_portal_open{lane}`,
   `sentinel_bio_coherence_raw`, `sentinel_bio_resonator_coherence_percent`,
   `sentinel_scheduler_tasks_*` — enteros puros, sin f64.

**Resultado medido en el contenedor reconstruido (dos ventanas de 60 s):
61-62 % → 52 % de un núcleo (−10 puntos, −16 % relativo).** Cadencia QHC
verificada post-reinicio: 1.259 ticks/30 s ≈ 41,97 Hz (respiración intacta).
No se tocó QHC, gate, ni cadencia DTC. El costo restante es la física SPA por
nodo (`oscillate`/`sin` Taylor, ~596 ns/nodo/step) y el ancho de banda de SHM —
inherente al drive continuo implementado.

### Ronda 2 (2026-12-18, mismo día): shift QHC diferido en CrystalRuntime

`sentinel-cortex/src/memory/crystal_runtime.rs`: el `apply_phase_shift` por
tick se **difiere**: `pending_shift_raw: i64` acumula O(1) por tick y la
materialización exacta ocurre solo en `sync_shm()`, `step()`, `phase_align()`,
`persist()` y `reset()` (que limpia el pending). `publish_fractal_seed` computa
el minuto de fase con el pending sin materializar; `dual_lane_portal_open()` no
cambia (la diferencia de fases es invariante al shift común). `step()` además
ya no copia `get_amplitudes()` completa (acceso directo a las 68 muestras con
stride). Equivalencia bit a bit probada en
`shift_diferido_equivalente_a_materializacion_por_tick` (200 ticks + steps +
phase_align + entropy_reset vs eager por tick). Suite completa: 381 passed.

**Resultado medido en el contenedor reconstruido (ventana de 60 s):
52 % → 29 % de un núcleo (−23 puntos, −44 % relativo; acumulado 61-62 % →
29 %, −53 % relativo).** Cadencia DTC verificada post-reinicio: 42 Hz
(respiración intacta). Gauges `/metrics` y smoke OK. El costo restante es la
física SPA por nodo y el ancho de banda de SHM materializado en cada sync.

## Qué NO se hizo (por regla CAPA 2 y porque el código manda)

- No se tocó la respiración QHC, el gate, ni la cadencia DTC.
- No se "optimizó" el tick (el gap ahorra energía por diseño).
- No se cambió `apply_phase_shift`: cualquier reingeniería (p. ej. aplicar el
  shift común sin reconversión por nodo) es una decisión de diseño de Jaime y
  debe validarse contra la invariancia SPA de los tests.
