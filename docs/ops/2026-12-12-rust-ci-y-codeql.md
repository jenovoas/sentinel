# Revisión de Rust CI y CodeQL — 2026-12-12

## Hallazgos en GitHub

- La ejecución actual de Rust CI en `main` (run `48068386874`, commit `63133a08`) terminó correctamente.
- El fallo más reciente estaba en el PR de Dependabot [#156](https://github.com/jenovoas/sentinel/pull/156), run `47937694987`: `cargo build --all --release` no compilaba `sentinel-cortex/src/auth.rs` al actualizar `jsonwebtoken` de 11.1 a 12.0. `DecodingKey::from_secret` ahora devuelve `Result`.
- Tras el primer push, Rust CI run `49016887992` pasó build, tests, Clippy y formato, pero falló `cargo audit`: `serde`, `serde_core` y `serde_derive` 1.0.229 estaban yanked.
- CodeQL detectó de nuevo una clave constante inicializada con `[0; 32]` en el test de cifrado, aunque luego se sobrescribía; ahora el test obtiene directamente 32 bytes aleatorios.
- Dependabot PR [#157](https://github.com/jenovoas/sentinel/pull/157) ya pasa todos sus checks e incluye serde 1.0.230.
- Dependabot PR [#154](https://github.com/jenovoas/sentinel/pull/154) fallaba al resolver `celery==5.7.0` con `python-dateutil==4.0.0`; Celery exige `2.9.0.post0`. Se corrigió el pin en la rama del PR y se configuró ignorar solo el major de `python-dateutil` hasta que Celery permita el cambio.
- La consulta autenticada de GitHub muestra 0 alertas Dependabot abiertas y 0 alertas CodeQL abiertas.

## Cambios locales

- Se subió la dependencia `jsonwebtoken` de `sentinel-cortex` a 12.0 y se propaga el error de `DecodingKey::from_secret` como `String` desde la construcción de `AuthConfig`.
- Los helpers de test que crean `EncodingKey` ahora manejan el `Result` de la API 12.0.
- El test de cifrado usa 32 bytes generados por `rand`, sin inicializador criptográfico constante.
- Se actualizaron `serde`, `serde_core` y `serde_derive` de 1.0.229 a 1.0.230 en el lockfile.
- `.github/dependabot.yml` excluye las actualizaciones major de `python-dateutil` por la restricción exacta de Celery.
- Se modernizaron dos recorridos indexados que disparaban `clippy::needless_range_loop` y un retorno booleano que disparaba `clippy::needless_bool`; los recorridos conservan el orden de celdas.
- Commit `425471e90e1eefa59d0f9e70f8ec51e55634183b` publicado en `main`; sin despliegue ni cambio manual del estado de las alertas.
- La rama del PR #154 se actualizó con un pin compatible. Su primer check Rust falló porque el PR todavía usaba `Cargo.lock` basado en `425471e` y `serde 1.0.229`; al actualizar la rama ya apunta a `c5e1302`.
- La validación del PR #154 identificó además que Dependabot rechazaba una regla `ignore` con `directories`, propiedad no admitida por el esquema. Se retiró ese bloque inválido y se validó la sintaxis YAML localmente; el push dispara nueva validación de GitHub.
- Rust CI run `49046582382` en `c5e13021` terminó correctamente: build, tests, Clippy, formato, `cargo audit` y `cargo deny` pasaron. CodeQL run `49046582413` también terminó correctamente; las alertas 11 y 12 figuran `fixed` y no quedan alertas abiertas.
- PR #154 se actualizó y sus checks volvieron a pasar antes de que Dependabot lo cerrara como obsoleto (`dependencies are no longer updatable`).
- PRs nuevos #159 (`syn` 3) y #160 (`react-chartjs-2` 6) quedaron abiertos como actualizaciones normales; Rust CI, CodeQL, eBPF y frontend pasan en ambos. No se fusionaron.
- Rust CI en `main` para `7ca2d91f` terminó correctamente. La consulta final de GitHub muestra cero alertas de seguridad abiertas de Dependabot y cero alertas CodeQL abiertas.

## Validación local

- `cargo check --workspace`: correcto con `jsonwebtoken 12.0.0`.
- `cargo build --all --release`: correcto después de incluir los ajustes encontrados por Clippy.
- `cargo test -p sentinel-cortex --lib --bin sentinel-cortex`: 66 + 76 pruebas correctas.
- `cargo test -p me60os --lib`: 152 pruebas correctas.
- `cargo test -p deployment-orchestrator --lib`: 12 pruebas correctas.
- `cargo clippy --all -- -D warnings`: correcto; Cargo reporta además avisos de manifiesto/dependencias no usadas que no bloquean esta invocación.
- `cargo fmt --all -- --check` y `git diff --check`: correctos.
- `cargo audit`: no disponible localmente; pasó en GitHub Actions con serde 1.0.230, tanto en `main` como en el PR #154.
