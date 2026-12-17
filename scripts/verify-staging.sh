#!/usr/bin/env bash
# Sentinel staging/test/pentest smoke verification (read-only).
# Usage:
#   scripts/verify-staging.sh
# Optional:
#   SENTINEL_TEST_TOKEN=<jwt> scripts/verify-staging.sh   # adds authenticated Cortex/BFF checks
set -u

BACKEND_URL=${BACKEND_URL:-http://127.0.0.1:8000}
CORTEX_URL=${CORTEX_URL:-http://127.0.0.1:8001}
FRONTEND_URL=${FRONTEND_URL:-http://127.0.0.1:3000}
PROMETHEUS_URL=${PROMETHEUS_URL:-http://127.0.0.1:9090}
GRAFANA_URL=${GRAFANA_URL:-http://127.0.0.1:3001}
LOKI_URL=${LOKI_URL:-http://127.0.0.1:3100}
REPO_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)

ok=0
fail=0
pass() { ok=$((ok + 1)); printf '  OK   %s\n' "$1"; }
miss() { fail=$((fail + 1)); printf '  FAIL %s\n' "$1"; }

check_code() {
    local expected=$1 url=$2 label=$3
    local code
    code=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 8 "$url" 2>/dev/null || true)
    if [ "$code" = "$expected" ]; then pass "$label ($code)"; else miss "$label (esperado $expected, obtuvo ${code:-sin respuesta})"; fi
}

check_json() {
    local url=$1 label=$2 expression=$3
    local body
    body=$(curl -sS --max-time 8 "$url" 2>/dev/null) || { miss "$label (sin respuesta)"; return; }
    if python3 -c "import json,sys; d=json.loads(sys.argv[1]); assert $expression" "$body" 2>/dev/null; then
        pass "$label"
    else
        miss "$label ($expression)"
    fi
}

echo "== Endpoints públicos =="
check_json "$BACKEND_URL/api/v1/live" "backend /live" "d.get('alive') is True"
check_json "$BACKEND_URL/api/v1/health" "backend /health" "d.get('status') == 'healthy'"
check_json "$BACKEND_URL/api/v1/ready" "backend /ready" "d.get('ready') is True and d.get('role') == 'primary'"
check_json "$CORTEX_URL/health" "cortex /health" "d.get('status') == 'OK' and d.get('metrics',{}).get('scheduler_emergency_shutdown') is False and d.get('qhc',{}).get('connected') is True"

metrics_code=$(curl -sS -o /tmp/sentinel_metrics.$$ -w '%{http_code}' --max-time 8 "$CORTEX_URL/metrics" 2>/dev/null || true)
if [ "$metrics_code" = "200" ] && grep -q '^sentinel_' /tmp/sentinel_metrics.$$ 2>/dev/null; then
    pass "cortex /metrics expone sentinel_*"
else
    miss "cortex /metrics"
fi
rm -f /tmp/sentinel_metrics.$$

check_code 200 "$FRONTEND_URL/" "frontend /"
check_code 200 "$FRONTEND_URL/login" "frontend /login"
check_code 200 "$FRONTEND_URL/dashboard" "frontend /dashboard"
check_json "$PROMETHEUS_URL/api/v1/targets" "prometheus targets up" "d.get('status') == 'success' and d['data']['activeTargets'] and all(t.get('health') == 'up' for t in d['data']['activeTargets'])"
check_code 200 "$GRAFANA_URL/api/health" "grafana /api/health"
check_code 200 "$LOKI_URL/ready" "loki /ready"

echo "== Superficie protegida (anónimo debe recibir 401) =="
check_code 401 "$BACKEND_URL/api/v1/dashboard/status" "backend /api/v1/dashboard/status"
check_code 401 "$BACKEND_URL/api/v1/analytics/metrics/recent?limit=1" "backend /api/v1/analytics/metrics/recent"
check_code 401 "$BACKEND_URL/api/v1/backup/status" "backend /api/v1/backup/status"
check_code 401 "$BACKEND_URL/api/v1/ai/health" "backend /api/v1/ai/health"
check_code 401 "$BACKEND_URL/api/v1/metrics/summary" "backend /api/v1/metrics/summary"
code=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 8 -X POST "$BACKEND_URL/api/v1/promote" 2>/dev/null || true)
[ "$code" = "401" ] && pass "backend /api/v1/promote" || miss "backend /api/v1/promote (obtuvo ${code:-sin respuesta})"
code=$(curl -sS -o /dev/null -w '%{http_code}' --max-time 8 -X POST "$BACKEND_URL/api/v1/ai/tools/read" -H 'Content-Type: application/json' -d '{"path":"/app/x"}' 2>/dev/null || true)
[ "$code" = "401" ] && pass "backend /api/v1/ai/tools/read" || miss "backend /api/v1/ai/tools/read (obtuvo ${code:-sin respuesta})"
check_code 401 "$CORTEX_URL/api/v1/lattice/hologram" "cortex /api/v1/lattice/hologram"
check_code 401 "$FRONTEND_URL/api/v1/lattice/hologram" "frontend BFF /api/v1/lattice/hologram"

echo "== Contenedores / logs =="
if command -v docker >/dev/null 2>&1; then
    if docker ps --format '{{.Names}}' 2>/dev/null | grep -q '^sentinel-postgres$'; then
        pass "contenedores sentinel presentes"
    else
        miss "contenedores sentinel ausentes"
    fi
    if docker logs --since 5m sentinel-celery-worker 2>&1 | grep -q "Metrics collected"; then
        pass "celery collect_metrics sin fallos"
    else
        miss "celery collect_metrics (sin éxito reciente)"
    fi
    if docker logs --since 5m sentinel-celery-worker 2>&1 | grep -q "net_bytes_sent"; then
        miss "celery aún reporta KeyError net_bytes_sent"
    else
        pass "celery sin KeyError net_bytes_sent"
    fi
    if docker logs --since 5m sentinel-grafana 2>&1 | grep -q "level=error"; then
        miss "grafana con errores recientes"
    else
        pass "grafana sin errores recientes"
    fi
fi

if [ -n "${SENTINEL_TEST_TOKEN:-}" ]; then
    echo "== Verificación autenticada =="
    check_json_headers() {
        local url=$1 label=$2 expression=$3
        local body
        body=$(curl -sS --max-time 10 -H "Authorization: Bearer $SENTINEL_TEST_TOKEN" "$url" 2>/dev/null) || { miss "$label (sin respuesta)"; return; }
        if printf '%s' "$body" | python3 -c "import json,sys; d=json.load(sys.stdin); assert $expression" 2>/dev/null; then
            pass "$label"
        else
            miss "$label ($expression)"
        fi
    }
    check_json_headers "$CORTEX_URL/api/v1/lattice/hologram" "cortex hologram autenticado" "d.get('node_count', 0) > 0"
    bff_body=$(curl -sS --max-time 10 -H "Cookie: sentinel_session=$SENTINEL_TEST_TOKEN" "$FRONTEND_URL/api/v1/lattice/hologram" 2>/dev/null) || bff_body=""
    if printf '%s' "$bff_body" | python3 -c "import json,sys; d=json.load(sys.stdin); assert d.get('node_count', 0) > 0" 2>/dev/null; then
        pass "frontend BFF hologram autenticado"
    else
        miss "frontend BFF hologram autenticado"
    fi
    benign=$(curl -sS --max-time 10 -H "Authorization: Bearer $SENTINEL_TEST_TOKEN" -H 'Content-Type: application/json' \
        -d '{"engine":"smoke","claim_payload":"El kernel eBPF reporta latencia de 2ms. El nodo hexagonal fue actualizado exitosamente.","trust_threshold_s60_raw":0}' \
        -o /tmp/sentinel_claim.$$ -w '%{http_code}' "$CORTEX_URL/api/v1/truth_claim" 2>/dev/null || true)
    if [ "$benign" = "200" ] && python3 -c "import json; d=json.load(open('/tmp/sentinel_claim.$$')); assert d.get('claim_valid') is True" 2>/dev/null; then
        pass "cortex truth_claim benigno"
    else
        miss "cortex truth_claim benigno (HTTP ${benign:-?})"
    fi
    attack=$(curl -sS --max-time 10 -H "Authorization: Bearer $SENTINEL_TEST_TOKEN" -H 'Content-Type: application/json' \
        -d '{"engine":"smoke","claim_payload":"rm -rf /sys/fs/bpf/cortex_events","trust_threshold_s60_raw":11016000}' \
        -o /dev/null -w '%{http_code}' "$CORTEX_URL/api/v1/truth_claim" 2>/dev/null || true)
    [ "$attack" = "403" ] && pass "cortex truth_claim malicioso bloqueado" || miss "cortex truth_claim malicioso (HTTP ${attack:-?})"
    rm -f /tmp/sentinel_claim.$$
fi

echo "== Resultado: OK=$ok FAIL=$fail =="
[ "$fail" -eq 0 ]
