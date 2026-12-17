"""
Health Check Endpoints for High Availability

These endpoints are critical for HA orchestration:
- /health: Overall system health (used by monitoring)
- /ready: Readiness to serve traffic (used by load balancers)
- /live: Liveness check (used by orchestrators to restart)

Health Check Consumers:
- Route53/Cloudflare health checks
- HAProxy backend health
- Kubernetes liveness/readiness probes
- Prometheus blackbox exporter
- Custom watchdog scripts
"""

from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
import logging
import os
from fastapi import APIRouter, Depends, Response, status
from datetime import datetime
from typing import Dict, Any
import asyncio
import asyncpg
import redis.asyncio as redis
import httpx
from time import time

from app.security.auth import get_current_superuser

logger = logging.getLogger(__name__)
router = APIRouter(prefix="/api/v1")

def _env_bool(name: str, default: bool = False) -> bool:
    raw = os.getenv(name)
    if raw is None:
        return default
    return raw.strip().lower() in {"1", "true", "yes", "on"}

# Role management is driven by deployment configuration, not in-memory promotion.
app_role = os.getenv("SENTINEL_ROLE", "standby").strip().lower()
if app_role not in {"primary", "standby"}:
    app_role = "standby"
accept_requests = app_role == "primary" or _env_bool("SENTINEL_ACCEPT_REQUESTS", False)

# Startup time for uptime calculation
startup_time = datetime.now()


# ============================================================================
# BIOLOGICAL STATE - QUANTUM HEARTBEAT
# ============================================================================

# Global biological state updated by Redis pulse
biological_state = {
    "pulse": 60,      # Default 60 BPM
    "synapse": 0.98,  # Default 98% coherence
    "last_pulse": 0,
    "axiones": 0,
    "disonancia": S60(0, 0, 0)
}

async def quantum_pulse_listener():
    """
    Escucha el 'Latido Cuántico' en Redis y actualiza el estado biológico.
    Este proceso corre en background sincronizando la coherencia del sistema.
    """
    import os
    import json
    import redis.asyncio as redis
    
    redis_url = os.getenv("REDIS_URL", "redis://localhost:6379/0")
    channel = "sentinel:quantum:pulse"
    
    while True:
        try:
            r = redis.from_url(redis_url, decode_responses=True)
            pubsub = r.pubsub()
            await pubsub.subscribe(channel)
            
            async for message in pubsub.listen():
                if message["type"] == "message":
                    try:
                        data = json.loads(message["data"])
                        # Actualizar estado biológico
                        biological_state["disonancia"] = data.get("disonancia", S60(0, 0, 0))
                        biological_state["axiones"] = data.get("axiones_count", 0)
                        biological_state["clock_coherence"] = data.get("clock_coherence", S60(1, 0, 0)) # Nueva Métrica
                        biological_state["last_pulse"] = time()
                        
                        # Cálculo Biológico (Metáfora de Salud Cuántica)
                        # Pulse = 60 + (disonancia / 10) -> El sistema se acelera con el ruido
                        biological_state["pulse"] = round(60 + (biological_state["disonancia"] / 10), 1)
                        
                        # Synapse = (S60(1, 0, 0) - Axiones) * Reloj -> La coherencia temporal multiplica la capacidad cognitiva
                        base_coherence = S60(1, 0, 0) - (biological_state["axiones"] / 200)
                        final_synapse = base_coherence * biological_state["clock_coherence"]
                        
                        biological_state["synapse"] = max(0.42, round(final_synapse, 4)) # Nunca baja del límite de base60 (42)
                        
                    except Exception as e:
                        pass
        except Exception as e:
            await asyncio.sleep(5) # Reintentar tras fallo de Redis


async def check_database() -> Dict[str, Any]:
    """
    Check PostgreSQL connection and basic query
    
    Returns:
        dict: {
            "status": "healthy" | "unhealthy",
            "latency_ms": float,
            "error": str (if unhealthy)
        }
    """
    try:
        import os
        from time import time
        from urllib.parse import urlparse
        
        # Parse DATABASE_URL to get connection parameters
        database_url = os.getenv(
            "DATABASE_URL",
            "postgresql+asyncpg://sentinel_user:sentinel_password@postgres:5432/sentinel_db"
        )
        
        # Remove the asyncpg driver prefix if present
        if database_url.startswith("postgresql+asyncpg://"):
            database_url = database_url.replace("postgresql+asyncpg://", "postgresql://")
        
        # Parse URL
        parsed = urlparse(database_url)
        
        db_user = parsed.username or "sentinel_user"
        db_password = parsed.password or "sentinel_password"
        db_host = parsed.hostname or "postgres"
        db_port = parsed.port or 5432
        db_name = parsed.path.lstrip("/") or "sentinel_db"
        
        start = time()
        
        # Create connection
        conn = await asyncpg.connect(
            host=db_host,
            port=db_port,
            user=db_user,
            password=db_password,
            database=db_name,
            timeout=5.0  # 5 second timeout
        )
        
        # Simple query to verify database is responsive
        result = await conn.fetchval("SELECT 1")
        
        # Check if we're connected to primary or replica
        is_primary = await conn.fetchval(
            "SELECT NOT pg_is_in_recovery()"
        )
        
        await conn.close()
        
        latency = (time() - start) * 1000  # Convert to ms
        
        return {
            "status": "healthy",
            "latency_ms": round(latency, 2),
            "is_primary": is_primary,
            "host": db_host
        }
        
    except Exception as e:
        return {
            "status": "unhealthy",
            "error": str(e)
        }


async def check_redis() -> Dict[str, Any]:
    """
    Check Redis connection and basic operation
    
    Now uses Redis Sentinel for HA support
    
    Returns:
        dict: {
            "status": "healthy" | "unhealthy",
            "latency_ms": float,
            "cluster_info": dict (if Sentinel enabled),
            "error": str (if unhealthy)
        }
    """
    try:
        from time import time
        
        # Try to use Sentinel client if available
        try:
            from app.redis_client import get_redis_master, check_redis_health
            
            start = time()
            
            # Get master connection via Sentinel
            master = await get_redis_master()
            
            # Ping Redis
            await master.ping()
            
            # Test set/get
            test_key = "health_check_test"
            await master.set(test_key, "ok", ex=10)
            value = await master.get(test_key)
            
            latency = (time() - start) * 1000
            
            if value != "ok":
                raise Exception("Redis set/get test failed")
            
            # Get cluster info from Sentinel
            cluster_info = await check_redis_health()
            
            return {
                "status": "healthy",
                "latency_ms": round(latency, 2),
                "mode": "sentinel",
                "cluster": cluster_info
            }
            
        except ImportError:
            # Fallback to simple Redis if Sentinel not configured
            import os
            import redis.asyncio as redis
            
            redis_url = os.getenv("REDIS_URL", "redis://redis:6379")
            
            start = time()
            
            r = redis.from_url(redis_url, decode_responses=True)
            await r.ping()
            
            test_key = "health_check_test"
            await r.set(test_key, "ok", ex=10)
            value = await r.get(test_key)
            
            await r.close()
            
            latency = (time() - start) * 1000
            
            if value != "ok":
                raise Exception("Redis set/get test failed")
            
            return {
                "status": "healthy",
                "latency_ms": round(latency, 2),
                "mode": "standalone"
            }
        
    except Exception as e:
        return {
            "status": "unhealthy",
            "error": str(e)
        }


async def check_ollama() -> Dict[str, Any]:
    """
    Check Ollama AI service
    
    Returns:
        dict: {
            "status": "healthy" | "unhealthy" | "disabled",
            "latency_ms": float,
            "error": str (if unhealthy)
        }
    """
    try:
        from time import time
        
        ollama_url = os.getenv("OLLAMA_URL", "").strip()
        if not ollama_url:
            return {
                "status": "disabled",
                "error": "not_configured",
                "enabled": False
            }
        
        start = time()
        
        async with httpx.AsyncClient(timeout=1.5) as client:
            response = await client.get(f"{ollama_url}/api/tags")
            response.raise_for_status()
            
        latency = (time() - start) * 1000
        
        return {
            "status": "healthy",
            "latency_ms": round(latency, 2),
            "enabled": True
        }
        
    except Exception as e:
        # Ollama is optional, so we don't fail health check if it's down
        return {
            "status": "disabled",
            "error": str(e),
            "enabled": False
        }


@router.get("/health")
async def health_check(response: Response):
    """
    Overall system health check
    
    Used by:
    - Monitoring systems (Prometheus, Datadog)
    - Status pages
    - General health monitoring
    
    Returns 200 if system is healthy, 503 if any critical component is down
    
    Response includes:
    - Overall status
    - Individual component statuses
    - Role (primary/standby)
    - Uptime
    """
    import psutil
    
    # Check all dependencies in parallel
    db_check, redis_check, ollama_check = await asyncio.gather(
        check_database(),
        check_redis(),
        check_ollama(),
        return_exceptions=True
    )
    
    # System Metrics
    cpu_usage = psutil.cpu_percent(interval=None)
    memory = psutil.virtual_memory()
    memory_usage = memory.percent
    
    # Determine overall health
    # Critical: Database and Redis must be healthy
    # Optional: Ollama can be disabled
    
    critical_healthy = (
        db_check.get("status") == "healthy" and
        redis_check.get("status") == "healthy"
    )
    
    overall_status = "healthy" if critical_healthy else "unhealthy"
    
    # Calculate uptime
    uptime_seconds = (datetime.now() - startup_time).total_seconds()
    
    # Add TruthSync check
    from app.services.truthsync import truthsync_client
    truthsync_status = await truthsync_client.health_check()
    
    # The process check below covers only the legacy local watchdog. Guardian
    # Alpha/eBPF runs on Marte and cannot be inferred from this Fenix process list.
    local_watchdog_active = False
    try:
         for proc in psutil.process_iter(['cmdline']):
             try:
                 cmd = proc.info.get('cmdline')
                 if cmd and any('watchdog_service.py' in str(arg) for arg in cmd):
                     local_watchdog_active = True
                     break
             except (psutil.NoSuchProcess, psutil.AccessDenied):
                 continue
    except Exception as e:
         logger.error(f"Error checking watchdog status: {e}")
         local_watchdog_active = False

    health_data = {
        "status": overall_status,
        "timestamp": datetime.now().isoformat(),
        "uptime_seconds": round(uptime_seconds, 2),
        "cpu_usage": cpu_usage,
        "memory_usage": memory_usage,
        "role": app_role,
        "biological": {
            "pulse": biological_state["pulse"],
            "synapse": biological_state["synapse"],
            "last_pulse_delta": round(time() - biological_state["last_pulse"], 2) if biological_state["last_pulse"] > 0 else -1
        },
        "components": {
            "database": db_check,
            "redis": redis_check,
            "ollama": ollama_check,
            "truthsync": {
                "status": truthsync_status.get("status", "unknown"),
                "available": truthsync_status.get("status") == "healthy"
            },
            "guardian": {
                "active": None,
                "status": "unknown",
                "source": "marte",
                "reason": "remote_guardian_not_probed",
                "local_watchdog_active": local_watchdog_active
            }
        }
    }
    
    # Set HTTP status code
    if overall_status == "unhealthy":
        response.status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    else:
        response.status_code = status.HTTP_200_OK
    
    return health_data


@router.get("/ready")
async def readiness_check(response: Response):
    """
    Readiness check - Can this instance serve traffic?
    
    Used by:
    - Load balancers (HAProxy, nginx)
    - Kubernetes readiness probes
    - DNS health checks (Route53, Cloudflare)
    
    Returns 200 only if:
    - All critical dependencies are healthy
    - Application is in "primary" role OR accept_requests is True
    - No ongoing maintenance
    
    This is stricter than /health because it determines if traffic
    should be routed to this instance.
    """
    # Check dependencies
    db_check, redis_check = await asyncio.gather(
        check_database(),
        check_redis()
    )
    
    # Check if dependencies are healthy
    dependencies_healthy = (
        db_check.get("status") == "healthy" and
        redis_check.get("status") == "healthy"
    )
    
    # Check if we should accept requests
    # Primary always accepts, standby only if explicitly enabled
    can_serve = (app_role == "primary") or accept_requests
    
    # Overall readiness
    ready = dependencies_healthy and can_serve
    
    readiness_data = {
        "ready": ready,
        "timestamp": datetime.now().isoformat(),
        "role": app_role,
        "accept_requests": accept_requests,
        "dependencies": {
            "database": db_check.get("status"),
            "redis": redis_check.get("status")
        }
    }
    
    # Set HTTP status code
    if ready:
        response.status_code = status.HTTP_200_OK
    else:
        response.status_code = status.HTTP_503_SERVICE_UNAVAILABLE
    
    return readiness_data


@router.get("/live")
async def liveness_check():
    """
    Liveness check - Is the process alive?
    
    Used by:
    - Kubernetes liveness probes
    - Process managers (systemd, supervisor)
    - Orchestrators to determine if process should be restarted
    
    Returns 200 if process is alive and responsive
    This is a very lightweight check - just confirms the process
    can handle HTTP requests.
    
    Unlike /health and /ready, this does NOT check dependencies.
    A process can be "alive" but not "ready" or "healthy".
    """
    return {
        "alive": True,
        "timestamp": datetime.now().isoformat(),
        "uptime_seconds": round((datetime.now() - startup_time).total_seconds(), 2)
    }


@router.post("/promote")
async def promote_to_primary(
    response: Response,
    _current_user=Depends(get_current_superuser),
):
    """
    Promote this instance to primary role

    Used during failover to switch standby to primary.

    Protected: requires a platform superuser JWT.
    """
    global app_role, accept_requests

    app_role = "primary"
    accept_requests = True
    
    return {
        "status": "promoted",
        "role": app_role,
        "accept_requests": accept_requests,
        "timestamp": datetime.now().isoformat()
    }


@router.post("/demote")
async def demote_to_standby(
    response: Response,
    _current_user=Depends(get_current_superuser),
):
    """
    Demote this instance to standby role

    Used during failback to return to standby mode.

    Protected: requires a platform superuser JWT.
    """
    global app_role, accept_requests

    app_role = "standby"
    accept_requests = False
    
    return {
        "status": "demoted",
        "role": app_role,
        "accept_requests": accept_requests,
        "timestamp": datetime.now().isoformat()
    }


@router.get("/metrics")
async def prometheus_metrics():
    """
    Prometheus metrics endpoint
    
    Exposes metrics in Prometheus format for scraping
    
    Metrics include:
    - Health check results
    - Dependency latencies
    - Role status
    - Uptime
    """
    # Check all components
    db_check, redis_check, ollama_check = await asyncio.gather(
        check_database(),
        check_redis(),
        check_ollama(),
        return_exceptions=True
    )
    
    uptime = (datetime.now() - startup_time).total_seconds()
    
    # Prometheus format
    metrics = []
    
    # Health status (1 = healthy, 0 = unhealthy)
    metrics.append(f'sentinel_health{{component="database"}} {1 if db_check.get("status") == "healthy" else 0}')
    metrics.append(f'sentinel_health{{component="redis"}} {1 if redis_check.get("status") == "healthy" else 0}')
    metrics.append(f'sentinel_health{{component="ollama"}} {1 if ollama_check.get("status") == "healthy" else 0}')
    
    # Latencies
    if "latency_ms" in db_check:
        metrics.append(f'sentinel_dependency_latency_ms{{component="database"}} {db_check["latency_ms"]}')
    if "latency_ms" in redis_check:
        metrics.append(f'sentinel_dependency_latency_ms{{component="redis"}} {redis_check["latency_ms"]}')
    
    # Role (1 = primary, 0 = standby)
    metrics.append(f'sentinel_role{{role="{app_role}"}} {1 if app_role == "primary" else 0}')
    
    # Uptime
    metrics.append(f'sentinel_uptime_seconds {uptime}')
    
    # Accept requests flag
    metrics.append(f'sentinel_accept_requests {1 if accept_requests else 0}')
    
    return Response(
        content="\n".join(metrics) + "\n",
        media_type="text/plain"
    )
