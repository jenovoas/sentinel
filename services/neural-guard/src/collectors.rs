// Autor: Jaime Novoa Sepúlveda — Todos los derechos reservados.
// Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
// Colaboración abierta con atribución. Uso comercial PROHIBIDO sin autorización.
use crate::models::{Event, EventSource, Severity};
use chrono::Utc;
use redis::{Commands, RedisResult};
use reqwest::Client;
use uuid::Uuid;

/// Normaliza `redis://:password@host` a `redis://default:password@host`.
/// redis-rs acepta usuario vacío, pero algunas versiones/ACL fallan al
/// autenticar sin usuario explícito; el usuario `default` conserva la
/// semántica de `AUTH <password>` de Redis.
pub fn normalize_redis_url(raw_url: &str) -> String {
    let Some((scheme, rest)) = raw_url.split_once("://") else {
        return raw_url.to_string();
    };
    if !matches!(scheme, "redis" | "rediss" | "valkey" | "valkeys") {
        return raw_url.to_string();
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some(at) = authority.find('@') else {
        return raw_url.to_string();
    };
    if at <= 1 || !authority.starts_with(':') {
        return raw_url.to_string();
    }
    format!("{scheme}://default{rest}")
}

/// Extrae la contraseña de una URL de Redis (`user:pass@` o `:pass@`) para
/// poder redactarla en logs de error. No se registra nunca el valor.
pub fn redis_url_password(raw_url: &str) -> Option<String> {
    let rest = raw_url.split_once("://")?.1;
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let (userinfo, _) = authority.rsplit_once('@')?;
    let (_, password) = userinfo.split_once(':')?;
    (!password.is_empty()).then(|| password.to_string())
}

fn redact_url_credentials(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(index) = remaining.find("://") {
        let split = index + 3;
        output.push_str(&remaining[..split]);
        let after_scheme = &remaining[split..];
        let authority_end = after_scheme
            .find(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '/' | '?' | '#' | '"' | '\'' | ')' | ']' | '}' | ',' | ';'
                    )
            })
            .unwrap_or(after_scheme.len());
        if authority_end == 0 {
            output.push_str(after_scheme);
            return output;
        }
        let authority = &after_scheme[..authority_end];
        if let Some(at) = authority.rfind('@') {
            output.push_str("<redacted>@");
            output.push_str(&authority[at + 1..]);
        } else {
            output.push_str(authority);
        }
        remaining = &after_scheme[authority_end..];
    }
    output.push_str(remaining);
    output
}

/// Redacta la contraseña conocida y cualquier credencial embebida en URLs.
pub fn redact_sensitive(input: &str, secret: Option<&str>) -> String {
    let replaced = match secret {
        Some(value) if !value.is_empty() => input.replace(value, "<redacted>"),
        _ => input.to_string(),
    };
    redact_url_credentials(&replaced)
}

fn parse_prometheus_scaled(value: &str, scale: u64) -> Option<u64> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = whole.parse::<u64>().ok()?;
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        return whole.checked_mul(scale);
    }

    let digits = fraction.len().min(18);
    let fraction_value = fraction[..digits].parse::<u64>().ok()?;
    let denominator = 10u64.checked_pow(digits as u32)?;
    whole
        .checked_mul(scale)?
        .checked_add(fraction_value.checked_mul(scale)? / denominator)
}

fn parse_prometheus_integer(value: &str) -> Option<u64> {
    parse_prometheus_scaled(value, 1)
}

/// Un colector genérico para realizar consultas HTTP a servicios como Loki o Prometheus.
struct HttpCollector {
    client: Client,
    base_url: String,
}

impl HttpCollector {
    fn new(base_url: String) -> Self {
        Self {
            client: Client::new(),
            base_url,
        }
    }

    /// Realiza una consulta GET a un endpoint específico, acotada por defecto
    /// a los últimos 5 minutos: el colector es un poller periódico y no debe
    /// re-escanear horas de historial en cada tick (tormenta de queries).
    async fn query(
        &self,
        endpoint: &str,
        query: &str,
    ) -> Result<serde_json::Value, reqwest::Error> {
        let end_ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);
        let start_ns = end_ns - 300_000_000_000; // 5 min en nanosegundos
        let url = format!("{}{}", self.base_url, endpoint);
        let response = self
            .client
            .get(&url)
            .query(&[
                ("query", query),
                ("start", &start_ns.to_string()),
                ("end", &end_ns.to_string()),
            ])
            .send()
            .await?;
        response.json().await
    }
}

impl LokiCollector {
    pub fn new(loki_url: String) -> Self {
        Self {
            http: HttpCollector::new(loki_url),
        }
    }

    pub async fn collect_logs(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();
        // LogQL para buscar intentos de login fallidos en los logs del sistema
        // alpine_fenix: Alpine usa syslog (Promtail) en lugar de systemd-journal
        let failed_login_query = r#"{job="syslog"} |= "Failed password""#;

        let json = self
            .http
            .query("/loki/api/v1/query_range", failed_login_query)
            .await?;

        if let Some(streams) = json["data"]["result"].as_array() {
            for stream in streams {
                if let Some(values) = stream["values"].as_array() {
                    for value_pair in values {
                        events.push(Event {
                            event_type: "failed_login".to_string(),
                            source: EventSource::NervioAIntrusion, // Es un evento de seguridad
                            severity: Severity::Medium,
                            metadata: serde_json::json!({
                                "log_entry": value_pair[1].clone(),
                                "labels": stream["stream"].clone(),
                            }),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        Ok(events)
    }

    pub async fn collect_metrics(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();

        // LogQL para contar errores 5xx de Nginx en los últimos 5 minutos
        let nginx_5xx_query = r#"sum(count_over_time({container_name="sentinel-nginx"}[5m] |~ "HTTP/1\.[01]\" 5[0-9]{2}"))"#;

        let json = self
            .http
            .query("/loki/api/v1/query", nginx_5xx_query)
            .await?;

        if let Some(results) = json["data"]["result"].as_array() {
            if let Some(first_result) = results.first() {
                if let Some(value_str) = first_result["value"][1].as_str() {
                    if let Ok(count) = value_str.parse::<u64>() {
                        if count > 0 {
                            events.push(Event {
                                event_type: "nginx_5xx_spike".to_string(),
                                source: EventSource::Prometheus, // Actúa como una métrica
                                severity: Severity::High,
                                metadata: serde_json::json!({
                                    "count": count,
                                    "timespan_minutes": 5
                                }),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }
        Ok(events)
    }

    /// Nervio A: consulta Loki por eventos de auditd (sudo y acceso a archivos sensibles).
    /// Independiente de Nervio B — no comparte estado ni conoce sus resultados.
    pub async fn collect_auditd(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();

        // Sudo commands ejecutados
        // alpine_fenix: Alpine usa syslog (Promtail) en lugar de systemd-journal
        let sudo_query = r#"{job="syslog"} |= "sudo:" |= "COMMAND""#;
        let json = self
            .http
            .query("/loki/api/v1/query_range", sudo_query)
            .await?;
        if let Some(streams) = json["data"]["result"].as_array() {
            for stream in streams {
                if let Some(values) = stream["values"].as_array() {
                    for value_pair in values {
                        events.push(Event {
                            event_type: "sudo_command_executed".to_string(),
                            source: EventSource::NervioAIntrusion,
                            severity: Severity::Medium,
                            metadata: serde_json::json!({
                                "log_entry": value_pair[1],
                                "labels": stream["stream"],
                            }),
                            ..Default::default()
                        });
                    }
                }
            }
        }

        // Acceso a archivos sensibles vía auditd
        // alpine_fenix: Alpine usa syslog (Promtail) en lugar de systemd-journal
        let sensitive_query = r#"{job="syslog"} |= "type=PATH" |~ "/etc/passwd|/etc/shadow|/.ssh""#;
        let json = self
            .http
            .query("/loki/api/v1/query_range", sensitive_query)
            .await?;
        if let Some(streams) = json["data"]["result"].as_array() {
            for stream in streams {
                if let Some(values) = stream["values"].as_array() {
                    for value_pair in values {
                        events.push(Event {
                            event_type: "sensitive_file_access".to_string(),
                            source: EventSource::NervioAIntrusion,
                            severity: Severity::High,
                            metadata: serde_json::json!({
                                "log_entry": value_pair[1],
                                "labels": stream["stream"],
                            }),
                            ..Default::default()
                        });
                    }
                }
            }
        }

        Ok(events)
    }
}

pub struct LokiCollector {
    http: HttpCollector,
}

impl PrometheusCollector {
    pub fn new(prometheus_url: String) -> Self {
        Self {
            http: HttpCollector::new(prometheus_url),
        }
    }

    pub async fn collect(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();

        // Ejemplo: Query para CPU alto
        let cpu_query = "rate(node_cpu_seconds_total{mode='system'}[1m]) * 100 > 80";
        let json = self.http.query("/api/v1/query", cpu_query).await?;
        let cpu_alerts = json["data"]["result"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        for alert in cpu_alerts {
            if let Some(value_str) = alert["value"][1].as_str() {
                if let Some(value_int) = parse_prometheus_integer(value_str) {
                    if value_int > 0 {
                        events.push(Event {
                            event_type: "high_cpu_usage".to_string(),
                            source: EventSource::Prometheus,
                            severity: Severity::High,
                            metadata: serde_json::json!({
                                "host": alert["metric"]["instance"],
                                "value": value_int,
                                "description": "CPU usage over 80% for 1 minute."
                            }),
                            ..Default::default() // Usa valores por defecto para id y timestamp
                        });
                    }
                }
            }
        }
        Ok(events)
    }

    pub async fn collect_redis_metrics(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();
        let redis_memory_query = "redis_memory_used_bytes";

        let json = self.http.query("/api/v1/query", redis_memory_query).await?;
        let redis_metrics = json["data"]["result"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        for metric in redis_metrics {
            if let Some(value_str) = metric["value"][1].as_str() {
                if let Some(memory_bytes) = parse_prometheus_integer(value_str) {
                    events.push(Event {
                        event_type: "redis_memory_usage".to_string(),
                        source: EventSource::Prometheus,
                        severity: Severity::Info,
                        metadata: serde_json::json!({
                            "instance": metric["metric"]["instance"],
                            "used_bytes": memory_bytes,
                        }),
                        ..Default::default()
                    });
                }
            }
        }
        Ok(events)
    }

    pub async fn collect_thermal_metrics(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();
        // Query de temperatura (promedio de todos los sensores hwmon)
        let temp_query = "avg(node_hwmon_temp_celsius)";

        let json = self.http.query("/api/v1/query", temp_query).await?;
        let results = json["data"]["result"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        for res in results {
            if let Some(value_str) = res["value"][1].as_str() {
                if let Some(temp_c) = parse_prometheus_scaled(value_str, 1) {
                    events.push(Event {
                        event_type: "cpu_thermal_reading".to_string(),
                        source: EventSource::NervioCThermal,
                        severity: Severity::Info,
                        metadata: serde_json::json!({
                            "celsius": temp_c,
                            "scale": "S60_Octomechanical"
                        }),
                        ..Default::default()
                    });
                }
            }
        }
        Ok(events)
    }
}

pub struct PrometheusCollector {
    http: HttpCollector,
}

pub struct RedisStreamCollector {
    client: redis::Client,
    http: HttpCollector,
    last_id: String,
}

impl RedisStreamCollector {
    pub fn new(redis_url: &str, prometheus_url: &str) -> RedisResult<Self> {
        let normalized_url = normalize_redis_url(redis_url);
        if normalized_url != redis_url {
            tracing::info!(
                "REDIS_URL sin usuario detectada: se normaliza a usuario 'default' para autenticación Redis"
            );
        }
        Ok(Self {
            client: redis::Client::open(normalized_url)?,
            http: HttpCollector::new(prometheus_url.to_string()),
            last_id: "0-0".to_string(), // Start from the beginning of the stream
        })
    }

    /// Comprueba conexión y autenticación reales antes de entrar al bucle.
    pub fn verify_auth(&self) -> RedisResult<String> {
        let mut connection = self.client.get_connection()?;
        redis::cmd("PING").query(&mut connection)
    }

    pub async fn collect(&mut self) -> Result<Vec<Event>, Box<dyn std::error::Error>> {
        let mut con = self.client.get_connection()?;
        let result: redis::Value = con.xread(&["swarm:infra:log"], &[&self.last_id])?;

        let mut events = Vec::new();

        if let redis::Value::Array(streams) = result {
            for stream in streams {
                if let redis::Value::Array(mut stream_data) = stream {
                    if let redis::Value::Array(messages) = stream_data.pop().unwrap() {
                        for message in messages {
                            if let redis::Value::Array(msg_data) = message {
                                let mut msg_data = msg_data.into_iter();
                                let msg_id: String =
                                    redis::from_redis_value(msg_data.next().unwrap())?;
                                self.last_id = msg_id;

                                let fields: std::collections::HashMap<String, String> =
                                    redis::from_redis_value(msg_data.next().unwrap())?;

                                if fields.get("event_type")
                                    == Some(&"CONTAINER_RESTART".to_string())
                                {
                                    events.push(Event {
                                        event_type: "container_restarted".to_string(),
                                        source: EventSource::NervioBIntegrity, // System integrity event
                                        severity: Severity::Medium,
                                        metadata: serde_json::json!({
                                            "node": fields.get("node"),
                                            "service": fields.get("service"),
                                            "restarts": fields.get("restarts").and_then(|s| s.parse::<i64>().ok()),
                                        }),
                                        ..Default::default()
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Queryar una muestra continua permite detectar tanto picos como caídas.
        let net_query = "rate(node_network_receive_bytes_total{device!~'lo'}[1m])";
        let net_json = self.http.query("/api/v1/query", net_query).await?;
        let net_samples = net_json["data"]["result"]
            .as_array()
            .cloned()
            .unwrap_or_default();

        for sample in net_samples {
            if let Some(value_str) = sample["value"][1].as_str() {
                if let Some(value_bytes_per_sec) = parse_prometheus_integer(value_str) {
                    let metadata = serde_json::json!({
                        "host": sample["metric"]["instance"],
                        "device": sample["metric"]["device"],
                        "value_bytes_per_sec": value_bytes_per_sec,
                    });
                    events.push(Event {
                        event_type: "network_traffic_sample".to_string(),
                        source: EventSource::Prometheus,
                        severity: Severity::Info,
                        metadata: metadata.clone(),
                        ..Default::default()
                    });

                    if value_bytes_per_sec > 10 * 1024 * 1024 {
                        events.push(Event {
                            event_type: "high_network_traffic".to_string(),
                            source: EventSource::Prometheus,
                            severity: Severity::High,
                            metadata: serde_json::json!({
                                "host": sample["metric"]["instance"],
                                "device": sample["metric"]["device"],
                                "value_bytes_per_sec": value_bytes_per_sec,
                                "description": "Network traffic over 10MB/s."
                            }),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        Ok(events)
    }
}

/// Nervio B: consulta Prometheus para verificar integridad del sistema.
/// Detecta servicios caídos y disco crítico. Independiente de Nervio A.
pub struct NervioBCollector {
    http: HttpCollector,
}

impl NervioBCollector {
    pub fn new(prometheus_url: String) -> Self {
        Self {
            http: HttpCollector::new(prometheus_url),
        }
    }

    pub async fn collect(&self) -> Result<Vec<Event>, reqwest::Error> {
        let mut events = Vec::new();

        // Query 1: Servicios caídos (up == 0)
        let json = self.http.query("/api/v1/query", "up == 0").await?;
        if let Some(results) = json["data"]["result"].as_array() {
            for res in results {
                events.push(Event {
                    event_type: "service_down".to_string(),
                    source: EventSource::NervioBIntegrity,
                    severity: Severity::Critical,
                    metadata: serde_json::json!({
                        "job": res["metric"]["job"],
                        "instance": res["metric"]["instance"],
                    }),
                    ..Default::default()
                });
            }
        }

        // Query 2: Disco > 90% usado
        let disk_query = "(node_filesystem_size_bytes{fstype!~\"tmpfs|overlay\"} - node_filesystem_avail_bytes{fstype!~\"tmpfs|overlay\"}) / node_filesystem_size_bytes{fstype!~\"tmpfs|overlay\"} > 0.9";
        let json = self.http.query("/api/v1/query", disk_query).await?;
        if let Some(results) = json["data"]["result"].as_array() {
            for res in results {
                let usage_percent = res["value"][1]
                    .as_str()
                    .and_then(|s| parse_prometheus_scaled(s, 100))
                    .unwrap_or(0);
                events.push(Event {
                    event_type: "disk_usage_critical".to_string(),
                    source: EventSource::NervioBIntegrity,
                    severity: Severity::High,
                    metadata: serde_json::json!({
                        "mountpoint": res["metric"]["mountpoint"],
                        "instance": res["metric"]["instance"],
                        "usage_percent": usage_percent,
                    }),
                    ..Default::default()
                });
            }
        }

        Ok(events)
    }
}

// Implementación por defecto para los campos que no se especifican
impl Default for Event {
    fn default() -> Self {
        Event {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            source: EventSource::Prometheus,
            severity: Severity::Info,
            event_type: String::new(),
            metadata: serde_json::Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_redis_url, redact_sensitive, redis_url_password};

    #[test]
    fn normalizes_redis_url_without_username() {
        assert_eq!(
            normalize_redis_url("redis://:unit-test-password@127.0.0.1:6379/0"),
            "redis://default:unit-test-password@127.0.0.1:6379/0"
        );
        assert_eq!(
            normalize_redis_url("rediss://:unit-test-password@redis:6380/2?protocol=resp3"),
            "rediss://default:unit-test-password@redis:6380/2?protocol=resp3"
        );
        assert_eq!(
            normalize_redis_url("redis://default:unit-test-password@redis:6379/0"),
            "redis://default:unit-test-password@redis:6379/0"
        );
        assert_eq!(
            normalize_redis_url("redis://user:secret@redis:6379/0"),
            "redis://user:secret@redis:6379/0"
        );
        assert_eq!(
            normalize_redis_url("redis://redis:6379/0"),
            "redis://redis:6379/0"
        );
    }

    #[test]
    fn extracts_redis_password_without_username() {
        assert_eq!(
            redis_url_password("redis://:unit-test-password@redis:6379/0").as_deref(),
            Some("unit-test-password")
        );
        assert_eq!(
            redis_url_password("redis://user:secret@redis:6379/0").as_deref(),
            Some("secret")
        );
        assert_eq!(redis_url_password("redis://redis:6379/0"), None);
    }

    #[test]
    fn redacts_password_and_url_credentials() {
        let error = "AUTH falló para redis://:unit-test-password@127.0.0.1:6379/0 (password unit-test-password)";
        let redacted = redact_sensitive(error, Some("unit-test-password"));
        assert!(!redacted.contains("unit-test-password"));
        assert!(redacted.contains("redis://<redacted>@127.0.0.1:6379/0"));
        assert!(redacted.contains("password <redacted>"));
    }
}
