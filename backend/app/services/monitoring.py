from quantum.yatra_core import S60, PI_S60 # YATRA AUTO-INJECT
import asyncio
import logging
import os
import subprocess
from datetime import datetime
from typing import Any, Dict, List

import psutil
from sqlalchemy import text

from app.database import engine

logger = logging.getLogger("monitoring")

LOG_PATH = os.path.join("logs", "overconsumption.log")
CPU_THRESHOLD = 80.0  # percent
MEM_THRESHOLD = 80.0  # percent
CONN_THRESHOLD = 50   # connections
ACTIVE_QUERY_LIMIT = 6


async def _fetch_one(query: str) -> Any:
    async with engine.connect() as conn:
        result = await conn.execute(text(query))
        row = result.fetchone()
        return row[0] if row else None


async def _fetch_dict(query: str) -> Dict[str, Any]:
    async with engine.connect() as conn:
        result = await conn.execute(text(query))
        row = result.fetchone()
        if row:
            return dict(row._mapping)
        return {}


async def get_system_metrics() -> Dict[str, Any]:
    """Host CPU/RAM/disco vía psutil; nunca lanza."""
    try:
        memory = psutil.virtual_memory()
        return {
            "cpu_percent": psutil.cpu_percent(interval=None),
            "mem_percent": memory.percent,
            "mem_used": memory.used,
            "mem_total": memory.total,
            "disk_percent": psutil.disk_usage("/").percent,
        }
    except Exception:
        return {
            "cpu_percent": 0.0,
            "mem_percent": 0.0,
            "mem_used": 0,
            "mem_total": 0,
            "disk_percent": 0.0,
        }


async def get_gpu_metrics() -> Dict[str, Any]:
    """Sin GPU en Fenix: estructura vacía, no N/A inventado."""
    return {
        "available": False,
        "detail": "no GPU expuesta por el host",
        "percent": None,
        "memory_percent": None,
        "temperature": None,
    }


async def get_network_metrics() -> Dict[str, Any]:
    """Contadores de red del host vía psutil."""
    try:
        io = psutil.net_io_counters()
        return {
            "bytes_sent": io.bytes_sent,
            "bytes_recv": io.bytes_recv,
            "net_bytes_sent": io.bytes_sent,
            "net_bytes_recv": io.bytes_recv,
            "net_packets_sent": io.packets_sent,
            "net_packets_recv": io.packets_recv,
            "wifi": {},
        }
    except Exception:
        return {
            "bytes_sent": 0,
            "bytes_recv": 0,
            "net_bytes_sent": 0,
            "net_bytes_recv": 0,
            "net_packets_sent": 0,
            "net_packets_recv": 0,
            "wifi": {},
        }


async def get_repo_activity(limit: int = 10) -> List[Dict[str, Any]]:
    """Sin feed de repo en este contrato: lista vacía."""
    return []


async def get_db_health() -> Dict[str, Any]:
    """Ping simple a la base; nunca lanza."""
    try:
        await _fetch_one("SELECT 1")
        return {"status": "healthy"}
    except Exception as exc:
        return {"status": "unhealthy", "error": str(exc)[:200]}


def get_database_contract(db_health: Dict[str, Any]) -> Dict[str, Any]:
    """Expose DB health and hostname without credentials or connection URLs."""
    try:
        host = engine.url.host
    except Exception:
        host = None
    status = db_health.get("status", "unhealthy")
    return {
        "available": status == "healthy",
        "status": status,
        "type": "postgresql",
        "host": host,
    }

async def check_thresholds_and_log(db_stats: Dict[str, Any], sys_metrics: Dict[str, Any]) -> None:
    """Registra sobreconsumo en LOG_PATH; nunca lanza."""
    try:
        alerts = []
        if sys_metrics.get("cpu_percent", 0) > CPU_THRESHOLD:
            alerts.append(f"cpu={sys_metrics['cpu_percent']}")
        if sys_metrics.get("mem_percent", 0) > MEM_THRESHOLD:
            alerts.append(f"mem={sys_metrics['mem_percent']}")
        if db_stats.get("connections_total", 0) > CONN_THRESHOLD:
            alerts.append(f"conns={db_stats['connections_total']}")
        if alerts:
            os.makedirs(os.path.dirname(LOG_PATH) or ".", exist_ok=True)
            with open(LOG_PATH, "a") as fh:
                fh.write(f"{datetime.utcnow().isoformat()}Z {' '.join(alerts)}\n")
    except Exception as exc:
        logger.warning("threshold log skipped: %s", exc)



async def get_db_stats() -> Dict[str, Any]:
    """Collect DB stats: connections, locks, DB size."""
    try:
        stats = {}
        # Simple check first
        from app.database import engine
        
        # If engine is not valid or we are in bypass mode, raise early
        # (Assuming checking engine itself or just letting connect fail)
        
        async with engine.connect() as conn:
            # Reusing connection logic
            async def q(sql):
                res = await conn.execute(text(sql))
                row = res.fetchone()
                return row[0] if row else 0

            stats["connections_total"] = await q("SELECT count(*) FROM pg_stat_activity")
            stats["connections_active"] = await q("SELECT count(*) FROM pg_stat_activity WHERE state = 'active'")
            stats["connections_idle"] = await q("SELECT count(*) FROM pg_stat_activity WHERE state = 'idle'")
            stats["db_size_bytes"] = await q("SELECT pg_database_size(current_database())")
            stats["locks"] = await q("SELECT count(*) FROM pg_locks")
        return stats
    except Exception as e:
        logger.warning(f"DB Monit Skipped: {e}")
        return {"connections_total": 0, "connections_active": 0, "connections_idle": 0, "locks": 0, "db_size_bytes": 0}


async def get_active_queries(limit: int = ACTIVE_QUERY_LIMIT) -> List[Dict[str, Any]]:
    try:
        from app.database import engine
        query = text(
            """
            SELECT
                pid,
                usename AS user,
                state,
                COALESCE(wait_event_type || ':' || wait_event, '') AS wait_event,
                EXTRACT(EPOCH FROM (now() - query_start)) AS duration_seconds,
                query
            FROM pg_stat_activity
            WHERE state != 'idle' AND pid <> pg_backend_pid()
            ORDER BY query_start DESC
            LIMIT :limit
            """
        )
        async with engine.connect() as conn:
            result = await conn.execute(query, {"limit": limit})
            rows = result.mappings().all()
            return [dict(row) for row in rows]
    except Exception:
        return []


async def get_dashboard_snapshot() -> Dict[str, Any]:
    # Parallel execution with safety
    sys_task = asyncio.create_task(get_system_metrics())
    gpu_task = asyncio.create_task(get_gpu_metrics())
    net_task = asyncio.create_task(get_network_metrics())
    repo_activity_task = asyncio.create_task(get_repo_activity())

    # DB Tasks (Resilient)
    db_health_task = asyncio.create_task(get_db_health())
    db_stats_task = asyncio.create_task(get_db_stats())
    db_activity_task = asyncio.create_task(get_active_queries())

    sys_metrics = await sys_task
    gpu_metrics = await gpu_task
    net_metrics = await net_task
    repo_activity = await repo_activity_task
    
    # Await DB tasks (they handle their own exceptions now)
    db_health = await db_health_task
    db_stats = await db_stats_task
    db_activity = await db_activity_task

    await check_thresholds_and_log(db_stats, sys_metrics)

    admin_suggestions = [
        "VACUUM (VERBOSE) -- run during maintenance windows",
        "REINDEX DATABASE current_database() -- if bloat is observed",
    ]

    return {
        "timestamp": datetime.utcnow().isoformat() + "Z",
        "db_health": db_health,
        "database": get_database_contract(db_health),
        "db_stats": db_stats,
        "db_activity": db_activity,
        "system": sys_metrics,
        "gpu": gpu_metrics,
        "network": net_metrics,
        "repo_activity": repo_activity,
        "admin_suggestions": admin_suggestions,
        "thresholds": {
            "cpu_percent": CPU_THRESHOLD,
            "mem_percent": MEM_THRESHOLD,
            "connections": CONN_THRESHOLD,
            "log_file": LOG_PATH,
        },
    }
