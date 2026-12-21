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

## Continuación — frontend y Prometheus aislados

Verificación adicional en `luna` sobre `wg0` `10.89.0.6/24`; se confirmó que seguía siendo el mismo host. Base de trabajo: commit `78c757f2ae7f131e7f32b58a08df2f4f5f29baba`.

### Aislamiento

- No se ejecutó `docker compose up`, ni se arrancó/recreó ningún servicio de Sentinel existente. `sentinel-cortex`, `sentinel-qhc` y `sentinel-neural-guard` permanecieron en estado `exited`; `mycnetd` no se invocó.
- Se usó una red nueva `sentinel-gerencia49-isolated` con `--internal`; solo contenía los dos contenedores de prueba. No se conectó con la red del stack ni con backend, cortex o servicios de producción.
- Frontend escuchó en TCP `38101` dentro de esa red. Prometheus escuchó en `39090`, con configuración temporal propia, un solo scrape de sí mismo y datos en `/prometheus` temporal. Frontend y Prometheus usaron el sistema de archivos de solo lectura, más tmpfs acotados para caché/datos.
- Los mapeos de puertos de host que se intentaron inicialmente no quedaron instalados por el motor Docker en la red `internal`; la evidencia siguiente se obtuvo por las IP privadas de los contenedores y sus puertos internos dedicados (`38101` y `39090`). No hubo listeners en puertos del host para estas pruebas.
- Al terminar se eliminaron ambos contenedores de prueba, la red interna y los archivos temporales de configuración/respuesta.

### Comandos y evidencia

Se creó la red con `docker network create --internal sentinel-gerencia49-isolated`. Se arrancó el frontend desde la imagen local `sentinel-dev-frontend` con `--network sentinel-gerencia49-isolated --read-only`, tmpfs limitados para `/tmp` y `/app/.next/cache`, `--cap-drop ALL`, `--security-opt no-new-privileges` y `PORT=38101`. Prometheus `prom/prometheus:v3.15.1` recibió una configuración montada read-only desde `/tmp`, escuchó en `0.0.0.0:39090`, y usó `/prometheus` tmpfs de 128 MiB; la configuración definió solo el job `prometheus-isolated-self` hacia `127.0.0.1:39090`.

Comandos principales de la ejecución (sin configuración ni volúmenes del stack):

```sh
docker network create --internal sentinel-gerencia49-isolated
docker run -d --name gerencia49-frontend --network sentinel-gerencia49-isolated \
  --read-only --tmpfs /tmp:rw,noexec,nosuid,size=64m,uid=1001,gid=1001 \
  --tmpfs /app/.next/cache:rw,noexec,nosuid,size=64m,uid=1001,gid=1001 \
  --cap-drop ALL --security-opt no-new-privileges -e PORT=38101 sentinel-dev-frontend
docker run -d --name gerencia49-prometheus --network sentinel-gerencia49-isolated \
  --read-only --tmpfs /prometheus:rw,nosuid,size=128m,uid=65534,gid=65534 \
  --tmpfs /tmp:rw,noexec,nosuid,size=16m,uid=65534,gid=65534 \
  --mount type=bind,src=/tmp/sentinel-gerencia49-prometheus.yml,dst=/etc/prometheus/prometheus.yml,readonly \
  --cap-drop ALL --security-opt no-new-privileges prom/prometheus:v3.15.1 \
  --config.file=/etc/prometheus/prometheus.yml --storage.tsdb.path=/prometheus \
  --web.listen-address=0.0.0.0:39090
front_ip=$(docker inspect gerencia49-frontend --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}')
prom_ip=$(docker inspect gerencia49-prometheus --format '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}')
curl -fsS --max-time 10 "http://$front_ip:38101/"
curl -fsS --max-time 5 "http://$prom_ip:39090/-/healthy"
curl -fsS --max-time 5 "http://$prom_ip:39090/-/ready"
curl -fsS --max-time 5 "http://$prom_ip:39090/api/v1/status/config"
curl -fsS --max-time 5 "http://$prom_ip:39090/api/v1/targets"
docker rm -f gerencia49-frontend gerencia49-prometheus
docker network rm sentinel-gerencia49-isolated
```

Las solicitudes se hicieron contra `http://<IP privada frontend>:38101/` y `http://<IP privada Prometheus>:39090/`:

| Comprobación | Resultado |
| --- | --- |
| Frontend `/` | HTTP 200; 6.749 bytes de HTML; logs indican Next.js listo y escucha en `0.0.0.0:38101`. |
| Prometheus `/-/healthy` | HTTP 200. |
| Prometheus `/-/ready` | HTTP 200. |
| Prometheus `/api/v1/status/config` | HTTP 200. |
| Prometheus `/api/v1/targets` | 1 target activo, 1 `up`, job `prometheus-isolated-self`. |

### Alcance pendiente

El frontend solo se probó sirviendo la página raíz. No se probaron login, rutas BFF `/api/v1/*`, acceso autenticado, widgets con datos, ni su integración con backend/Cortex. Prometheus solo se verificó con su configuración efímera de auto-scrape; no se probaron reglas, Alertmanager, scrape de backend, persistencia ni alertas. Este resultado no valida los contenedores existentes de frontend o Prometheus ni constituye una prueba de producción. No se tocaron ni probaron servicios de fenix-az.

## Estado operativo en Luna — 2026-12-21

### Host y servicios

- `hostname` confirmó `luna`; `ip -4 addr show wg0` confirmó `10.89.0.6/24`.
- `sentinel-frontend` ya estaba `running`, con estado Docker `healthy`, política de reinicio `unless-stopped` y publicación solo en `127.0.0.1:3000`. `GET http://127.0.0.1:3000/` devolvió HTTP 200.
- `sentinel-prometheus` ya estaba `running`, con política `unless-stopped` y publicación solo en `127.0.0.1:9090`. No declara healthcheck Docker, pero `/-/healthy` y `/-/ready` devolvieron HTTP 200.
- No se necesitó arrancar ni cambiar configuración, porque ambos ya estaban activos y accesibles. No se reinició ni recreó ningún contenedor.
- `sentinel-cortex`, `sentinel-qhc` y `sentinel-neural-guard` siguieron `exited`. No se invocó `mycnetd` ni se tocaron servicios de correo.

### Salud y límites

La API de targets de Prometheus reportó tres targets: `prometheus` y `sentinel-backend` `up`; `sentinel-cortex` `down`. El motivo sanitizado fue que el nombre Docker `cortex` no resolvió en la red `sentinel-dev_default`, coherente con `sentinel-cortex` detenido. Prometheus como servicio está saludable y responde; no se arregló ese target porque implicaría alterar la configuración de observabilidad respecto de un componente que el dueño mantiene deshabilitado. Frontend sirve la raíz; no se probaron login, rutas autenticadas/BFF, datos del panel ni integración con Cortex. No se probaron alertas, reglas, retención ni persistencia de Prometheus.

Comprobaciones de solo lectura usadas:

```sh
hostname
ip -4 addr show wg0
docker inspect sentinel-frontend sentinel-prometheus sentinel-cortex sentinel-qhc sentinel-neural-guard \
  --format '{{.Name}}={{.State.Status}} restart={{.HostConfig.RestartPolicy.Name}}'
curl -sS --max-time 10 -o /dev/null -w '%{http_code}\n' http://127.0.0.1:3000/
curl -sS --max-time 5 -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9090/-/healthy
curl -sS --max-time 5 -o /dev/null -w '%{http_code}\n' http://127.0.0.1:9090/-/ready
curl -fsS --max-time 5 http://127.0.0.1:9090/api/v1/targets
```

### Cambio y reversión

No hubo cambio de estado ni de configuración en la máquina; por tanto, no hay reversión operativa que ejecutar y detener los contenedores preexistentes no sería un rollback seguro. El único cambio de esta continuación es esta documentación; si se rechaza, puede revertirse con `git revert <SHA-del-commit-documental>`. No se fusionó ni desplegó nada.
