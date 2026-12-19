# Sentinel: autenticación local y aislamiento tenant en Luna

## Alcance y causa

El 2026-12-19 se integró en `main` la rama `jenovoas/sentinel-task-29a7bfbb9146` (`03b58afc55f340262f9990165fb8e54ee8d66e75`) y se aplicó a `sentinel-dev`. `LDAP_URL` estaba vacío y `users` no tenía filas; además, la aplicación se conectaba como superusuario, por lo que PostgreSQL omitía RLS. Las rutas de incidentes fijaban el tenant y la lectura por ID no filtraba por organización.

## Aplicación verificada

Se generó `SENTINEL_APP_PASSWORD` aleatorio solo en el `.env` local, con permisos `0600`, y se habilitó `LOCAL_AUTH_ENABLED=true` solo en desarrollo. No se añadió contraseña, token ni clave al repositorio. En el volumen PostgreSQL existente se ejecutó manualmente `infrastructure/postgres/initdb/10-create-app-role.sh`; `sentinel_app` quedó sin `SUPERUSER`, `BYPASSRLS`, `CREATEDB` ni `CREATEROLE`, y el backend usa ese rol para runtime. La URL administrativa queda limitada a Alembic y se elimina del entorno de Uvicorn al iniciar.

La migración `20261219_tenant_rls` se aplicó desde `20261030_directory_identity_auth`. `users`, `audit_logs`, `incidents`, `incident_audit_logs` y `incident_attachments` muestran `relrowsecurity=true` y `relforcerowsecurity=true`. El backend responde `200` en `/api/v1/health`; Celery worker respondió `pong`, Celery beat quedó activo y ambos logs no registraron errores. La prueba `test_login_and_incident_isolation_across_two_tenants` pasó contra `sentinel-dev`: ambos tenants iniciaron sesión, consultaron sus propios incidentes, recibieron `404` para el incidente ajeno, vieron estadísticas aisladas y no pudieron leer ni actualizar filas del otro tenant con `sentinel_app`. Los datos de prueba se limpiaron; al terminar, `users=0` e `incidents=0`.

La primera ejecución en vivo llegó a la aserción final y falló porque esperaba que el dueño de las tablas se llamara `sentinel_owner`; este volumen conserva `sentinel_user` como usuario administrativo. Se corrigió la prueba para exigir que `sentinel_app` no sea propietario, condición que se verificó junto con RLS forzado; la ejecución repetida pasó (`1 passed`).

Durante el arranque del backend quedaron dos errores de asyncio del listener existente `quantum_pulse_listener` (`Task was destroyed but it is pending` y `aclose(): asynchronous generator is already running`). La ruta de salud, el worker, beat y la prueba de autenticación/tenancy siguieron funcionando; el listener no fue modificado en esta entrega y su causa queda pendiente de investigar.

## Respaldo y límites

El dump `pg_dump -Fc` de la base previa a la migración se guardó fuera del repositorio con permisos `0600`; su catálogo se validó y se restauró en una base temporal aislada, donde se verificaron 16 tablas públicas. La restauración se probó en copia, no sobre el volumen de `sentinel-dev`. Antes de la migración había una organización y un tenant, sin usuarios ni incidentes; el slug activo es `default`. No se creó el usuario administrador, porque su contraseña debe escribirla el dueño. LDAP real, concurrencia, carga y demás consumidores de tablas con RLS no se probaron.

## Alta del primer usuario y acceso

En una terminal de Luna, el dueño puede ejecutar esta única línea; el programa pide organización, correo, username, nombre, apellido y contraseña dos veces, sin mostrar la contraseña:

```sh
cd /home/jnovoas/Proyectos/sentinel && docker compose -p sentinel-dev --env-file .env exec backend python -m app.bootstrap_admin
```

El slug de organización es `default`. Después del alta, abrir `http://127.0.0.1:3000/login` e introducir `default`, el correo o username elegido y la contraseña creada por el dueño.

## Reversión

El downgrade se comprobó en la instancia de integración aislada. Para revertir antes de quitar el código que contiene la migración, detener backend y Celery y ejecutar:

```sh
cd /home/jnovoas/Proyectos/sentinel && docker compose -p sentinel-dev --env-file .env stop backend celery_worker celery_beat && docker compose -p sentinel-dev --env-file .env run --rm --no-deps --entrypoint python backend -m alembic downgrade 20261030_directory_identity_auth
```

Después, restaurar el código anterior con commits `git revert` en orden inverso, recrear backend y Celery, deshabilitar la autenticación local y retirar el rol cuando ya no existan procesos que lo usen. Si se requiere restaurar el snapshot completo en vez del downgrade, detener todos los escritores y usar el dump privado previo; restaurarlo reemplaza los datos creados después del respaldo. No ejecutar una restauración destructiva sobre el volumen sin confirmar primero el destino.

## Historial en `main`

- Integración autorizada: `03b58afc55f340262f9990165fb8e54ee8d66e75`.
- Corrección de la aserción de propietario basada en el rol que usa la base existente: `676225b5c63c7036f6f6720515b1c74f75e0cb37` y ajuste de formato `fe7fd65385f31ae7bc0601fbfb6fe943126a0594`.
