// Autor: Jaime Novoa Sepúlveda — Todos los derechos reservados.
// Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
// Colaboración abierta con atribución. Uso comercial PROHIBIDO sin autorización.
mod collectors;
mod engine;
mod models;
mod patterns;

use crate::engine::DecisionEngine;
use crate::models::Event;

fn should_send_alert(
    sent_alerts: &mut std::collections::HashMap<String, std::time::Instant>,
    key: &str,
    now: std::time::Instant,
    cooldown: std::time::Duration,
) -> bool {
    sent_alerts.retain(|_, last| {
        now.checked_duration_since(*last)
            .is_some_and(|age| age < cooldown)
    });
    !sent_alerts.contains_key(key)
}

use collectors::{
    redact_sensitive, redis_url_password, LokiCollector, NervioBCollector, PrometheusCollector,
    RedisStreamCollector,
};
use std::time::Duration;

fn record_collection<E: std::fmt::Display>(
    collector: &str,
    result: Result<Vec<Event>, E>,
    all_events: &mut Vec<Event>,
    redis_secret: Option<&str>,
) {
    match result {
        Ok(events) => all_events.extend(events),
        Err(error) => {
            let error = redact_sensitive(&error.to_string(), redis_secret);
            tracing::warn!(
                collector = %collector,
                error = %error,
                "Fallo la recolección del colector; se continúa con el resto"
            );
        }
    }
}

#[tokio::main]
async fn main() {
    // 1. Inicializar logging y variables de entorno
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok();

    let prometheus_url =
        std::env::var("PROMETHEUS_URL").expect("PROMETHEUS_URL variable de entorno no encontrada");
    let n8n_url = std::env::var("N8N_URL").unwrap_or_default();
    let n8n_enabled =
        !n8n_url.trim().is_empty() && !n8n_url.trim().eq_ignore_ascii_case("disabled");
    let loki_url = std::env::var("LOKI_URL").expect("LOKI_URL variable de entorno no encontrada");
    let redis_url =
        std::env::var("REDIS_URL").expect("REDIS_URL variable de entorno no encontrada");
    let redis_secret = redis_url_password(&redis_url).or_else(|| {
        std::env::var("REDIS_PASSWORD")
            .ok()
            .filter(|value| !value.is_empty())
    });

    // 2. Inicializar componentes
    let prom_collector = PrometheusCollector::new(prometheus_url.clone());
    let loki_collector = LokiCollector::new(loki_url);
    let mut redis_collector = match RedisStreamCollector::new(&redis_url, &prometheus_url) {
        Ok(collector) => collector,
        Err(error) => {
            tracing::error!(
                error = %redact_sensitive(&error.to_string(), redis_secret.as_deref()),
                "Redis: configuración inválida; no se puede iniciar Neural Guard"
            );
            std::process::exit(1);
        }
    };
    let nervio_b_collector = NervioBCollector::new(prometheus_url.clone());
    let mut engine = DecisionEngine::new();
    let n8n_client = reqwest::Client::new();
    let mut sent_alerts: std::collections::HashMap<String, std::time::Instant> =
        std::collections::HashMap::new();
    let alert_cooldown = Duration::from_secs(300);

    match redis_collector.verify_auth() {
        Ok(pong) => tracing::info!(
            ping = %pong,
            "Redis: conexión y autenticación verificadas al arrancar"
        ),
        Err(error) => tracing::error!(
            error = %redact_sensitive(&error.to_string(), redis_secret.as_deref()),
            "Redis: falló la conexión/autenticación al arrancar"
        ),
    }

    tracing::info!("🧠 Neural Guard Cortex iniciado. Esperando señales...");

    // Limita consultas repetidas a Loki; se puede ajustar según la carga del nodo.
    let interval_secs = std::env::var("COLLECT_INTERVAL_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
        .unwrap_or(60);
    let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
    loop {
        interval.tick().await;
        tracing::info!("Recolectando eventos...");

        let mut all_events = Vec::new();

        // Collect from all sources: cada fallo se registra, nunca se traga.
        record_collection(
            "prometheus",
            prom_collector.collect().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "prometheus_redis_metrics",
            prom_collector.collect_redis_metrics().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "prometheus_thermal",
            prom_collector.collect_thermal_metrics().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "loki_logs",
            loki_collector.collect_logs().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "loki_metrics",
            loki_collector.collect_metrics().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "redis_stream",
            redis_collector.collect().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "nervio_b",
            nervio_b_collector.collect().await,
            &mut all_events,
            redis_secret.as_deref(),
        );
        record_collection(
            "loki_auditd",
            loki_collector.collect_auditd().await,
            &mut all_events,
            redis_secret.as_deref(),
        );

        for event in all_events {
            tracing::warn!(?event, "Nuevo evento recibido");
            engine.add_event(event);
        }

        let incidents = engine.correlate();
        if !incidents.is_empty() {
            for incident in incidents {
                let alert_key = format!(
                    "{}:{:?}:{}",
                    incident.name, incident.severity, incident.n8n_playbook
                );
                if should_send_alert(
                    &mut sent_alerts,
                    &alert_key,
                    std::time::Instant::now(),
                    alert_cooldown,
                ) {
                    if !n8n_enabled {
                        tracing::warn!(
                            ?incident,
                            "🚨 Incidente correlacionado detectado (webhook N8N deshabilitado)"
                        );
                        sent_alerts.insert(alert_key, std::time::Instant::now());
                        continue;
                    }
                    tracing::error!("🚨 Incidente correlacionado detectado: {:?}", incident);
                    let webhook_url = format!("{}/webhook/{}", n8n_url, incident.n8n_playbook);
                    match n8n_client.post(&webhook_url).json(&incident).send().await {
                        Ok(response) if response.status().is_success() => {
                            sent_alerts.insert(alert_key, std::time::Instant::now());
                        }
                        Ok(response) => tracing::warn!(
                            status = %response.status(),
                            "El webhook rechazó la alerta; se permitirá reintentar"
                        ),
                        Err(error) => tracing::error!(
                            %error,
                            "No se pudo entregar la alerta; se permitirá reintentar"
                        ),
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{record_collection, should_send_alert};
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    #[test]
    fn alert_cooldown_suppresses_duplicates_and_expires() {
        let start = Instant::now();
        let cooldown = Duration::from_secs(300);
        let mut sent = HashMap::new();

        assert!(should_send_alert(&mut sent, "incident", start, cooldown));
        sent.insert("incident".to_string(), start);
        assert!(!should_send_alert(
            &mut sent,
            "incident",
            start + Duration::from_secs(299),
            cooldown
        ));
        assert!(should_send_alert(
            &mut sent,
            "incident",
            start + cooldown,
            cooldown
        ));
        assert!(sent.is_empty());
    }

    #[test]
    fn record_collection_logs_errors_without_appending_events() {
        let mut events = Vec::new();
        record_collection(
            "colector_prueba",
            Err::<Vec<super::Event>, _>("fallo simulado"),
            &mut events,
            Some("unit-test-password"),
        );
        assert!(events.is_empty());

        record_collection(
            "colector_prueba",
            Ok::<Vec<super::Event>, &str>(vec![super::Event::default()]),
            &mut events,
            Some("unit-test-password"),
        );
        assert_eq!(events.len(), 1);
    }
}
