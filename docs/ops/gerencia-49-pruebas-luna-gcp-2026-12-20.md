# Gerencia 49 — pruebas de Sentinel en luna-gcp

Fecha: 2026-12-20 16:24 UTC. Entorno: desarrollo local de Sentinel en `luna-gcp`; no se hicieron cambios en fenix-az ni en producción.

## Identidad y límites

- `hostname`: `luna` (coincide con el nombre esperado para luna-gcp).
- `ip -br a show wg0`: `10.89.0.6/24` (coincide con la VPN vigente).
- Docker Compose del proyecto `sentinel-dev`; los contenedores existentes se consultaron sin ejecutar `up`, recrear ni arrancar servicios.
- `cortex`, `qhc` y `neural-guard` aparecen detenidos (salida 137). No se intentó arrancarlos. `mycnetd` no se probó.
- Frontend y Prometheus aparecen activos a pesar de su dependencia de componentes deshabilitados. No se consultaron ni modificaron; se consideran **NO PROBADOS**. `neural-guard` también queda **NO PROBADO**. No se infiere funcionamiento de servicios a partir de que sus contenedores estén activos.

## Resultados

| Servicio o control | Resultado | Evidencia |
| --- | --- | --- |
| Postgres | OK | Contenedor healthy; `pg_isready -q` dentro del contenedor terminó con código 0. |
| Redis | OK | Contenedor healthy; `redis-cli -a "$REDIS_PASSWORD" ping` respondió `PONG` (el valor de la contraseña no se imprimió). |
| Backend | OK, comprobación básica | Contenedor healthy; `GET http://127.0.0.1:8000/` devolvió 200 y metadatos básicos de la API. No se consultaron rutas de salud agregadas que puedan comprobar componentes pausados. |
| Celery worker | OK, prueba de disponibilidad | `celery -A app.celery_app inspect ping --timeout=5` devolvió `pong`; un nodo online. |
| Celery beat | OK, comprobación de proceso y actividad | PID 1 corresponde al proceso celery beat; logs recientes muestran despacho de `health-check` y `collect-metrics`. |
| `GET /health` en raíz | No aplica | Respondió 404; la ruta del router está bajo `/api/v1`. No se repitió contra la ruta agregada porque su ejecución puede alcanzar dependencias deshabilitadas. |
| Frontend, Prometheus, neural-guard y mycnetd | **NO PROBADO** | Excluidos por alcance y dependencias/deshabilitación indicada por el dueño. |

Estas comprobaciones son de disponibilidad y conectividad puntuales; no constituyen una prueba funcional integral, de carga, aislamiento ni recuperación.

## `.env.staging`

Se verificó que `.env.staging.example` existe. Se creó `.env.staging` como copia literal con permisos `0600`; no se imprimió ni se incluyó en Git. La plantilla deja vacíos varios valores sensibles requeridos (contraseñas, claves y tokens) y conserva valores de ejemplo para LDAP/orígenes, así que el archivo creado es solo un punto de partida y **no está listo para levantar staging**. No se ejecutó ningún comando Compose con él.

## Propuesta pendiente: reponer copia externa de respaldos

La nota de corte `SecurePenguin/PLAN_CORTE_FENIX.md` registra que la tarea `copia-offsite` dependía de la identidad administrada de Azure y ya no funciona en luna-gcp; también deja pendiente decidir un destino para la copia externa. Propuesta para incorporar a esa nota, **sin aplicar cambios operativos**:

1. Mantener el repositorio restic primario en luna-gcp y elegir un destino offsite con credenciales independientes de la identidad administrada de Azure. Confirmar primero proveedor, región, retención y costo con el dueño; no habilitar GCS como “offsite” hasta aceptar explícitamente el riesgo de concentrar origen y copia en Google.
2. Crear un bucket/repositorio dedicado con cifrado en tránsito y reposo, versionado o protección contra borrado según capacidades del proveedor, y una identidad de mínimo privilegio limitada a ese repositorio. Guardar credenciales en un archivo root-only o mecanismo de secretos; nunca en Git ni en argumentos visibles de procesos.
3. Sustituir la autenticación Azure del job `copia-offsite` por esa identidad, apuntando al repositorio remoto y manteniendo la política restic de retención aprobada. Dejar la unidad y el timer deshabilitados hasta completar una prueba manual autorizada.
4. Validar primero `restic check` y una restauración aislada de una muestra representativa; comprobar integridad, permisos y que una recuperación no escribe sobre producción. Registrar hashes/resultado, tiempos, fecha de la última copia y procedimiento de recuperación sin guardar credenciales.
5. Tras aceptación, habilitar el timer en luna-gcp, revisar el primer ciclo y una alerta de fallo, y acordar una comprobación periódica de restauración. La activación y cualquier escritura al proveedor quedan pendientes de autorización del dueño.

No se instalaron unidades, no se habilitaron timers y no se escribió en ningún destino de respaldos.
