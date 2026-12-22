"use client";

import { useEffect, useState } from "react";
import { parseDashboardStatus, type DashboardStatus } from "@/lib/contracts";

const API_PATH = "/api/v1/dashboard/status";

const formatBytes = (bytes: number) => {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = bytes;
  while (v > 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 10 ? 0 : 1)} ${units[i]}`;
};

export default function DatabasesPage() {
  const [data, setData] = useState<DashboardStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | undefined>();
  const [filterUser, setFilterUser] = useState<string>("");
  const [sortByDuration, setSortByDuration] = useState<boolean>(true);

  useEffect(() => {
    const load = async () => {
      try {
        setLoading(true);
        const res = await fetch(API_PATH, { cache: "no-store" });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        setData(parseDashboardStatus(await res.json()));
        setError(undefined);
      } catch (e: unknown) {
        setError(e instanceof Error ? e.message : "Error");
      } finally {
        setLoading(false);
      }
    };
    void load();
  }, []);

  const dbActivity = data?.dbActivity ?? null;
  const database = data?.database ?? null;
  const legacyStatus = data?.dbHealthStatus ?? null;
  const databaseStatus = database?.status ?? legacyStatus ?? "No disponible";
  const databaseAvailable = database?.available ?? (legacyStatus != null && legacyStatus !== "unavailable");
  const dbStats = data?.dbStats ?? null;

  return (
    <div className="p-6 space-y-6">
      <h1 className="text-xl font-semibold text-gray-200">Bases de Datos</h1>
      <p className="text-sm text-gray-400">
        Estado, conexiones, tamaño y consultas activas reportados por el backend; los campos no informados se muestran como «No informado».
      </p>
      {/* Controles */}
      <div className="flex flex-wrap items-center gap-3">
        <input
          value={filterUser}
          onChange={(e) => setFilterUser(e.target.value)}
          disabled={!dbActivity}
          placeholder={dbActivity ? "Filtrar por usuario" : "Consultas no disponibles"}
          className="px-3 py-2 rounded-lg bg-white/5 border border-white/10 text-sm text-gray-200 placeholder:text-gray-500"
        />
        <label className="flex items-center gap-2 text-sm text-gray-300">
          <input type="checkbox" checked={sortByDuration} onChange={(e) => setSortByDuration(e.target.checked)} disabled={!dbActivity} />
          Ordenar por duración
        </label>
        <button
          disabled={!dbActivity || dbActivity.length === 0}
          onClick={() => {
            if (!dbActivity || dbActivity.length === 0) return;
            const rows = dbActivity.map((q) => ({
              pid: q.pid,
              user: q.user,
              state: q.state,
              wait_event: q.wait_event,
              duration_seconds: q.duration_seconds,
              query: q.query.replace(/\n/g, " "),
            }));
            const header = Object.keys(rows[0] || { pid: "", user: "", state: "", wait_event: "", duration_seconds: 0, query: "" });
            const escapeCsv = (value: string) => `"${value.replace(/"/g, '""')}"`;
            const csv = [
              header.map(escapeCsv).join(","),
              ...rows.map((row) => Object.values(row).map((value) => escapeCsv(String(value))).join(",")),
            ].join("\n");
            const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
            const url = URL.createObjectURL(blob);
            const a = document.createElement("a");
            a.href = url;
            a.download = `db_activity_${Date.now()}.csv`;
            a.click();
            URL.revokeObjectURL(url);
          }}
          className="px-3 py-2 rounded-lg bg-cyan-500/20 text-cyan-200 border border-cyan-400/30 text-sm hover:bg-cyan-500/30 disabled:cursor-not-allowed disabled:opacity-50"
        >
          Exportar CSV
        </button>
      </div>
      {loading && (
        <div className="rounded-xl border border-white/5 bg-white/5 p-4">Cargando…</div>
      )}
      {error && (
        <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 p-4 text-rose-300">
          {error}
        </div>
      )}

      {data && (
        <div className="grid gap-6 md:grid-cols-2">
          {/* Estado e instancia actual */}
          <div className="rounded-xl border border-white/5 bg-white/5 p-4">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-medium text-gray-300">Instancia</h2>
              <span
                className={`text-xs px-2 py-1 rounded-full ${databaseAvailable ? "bg-cyan-500/15 text-cyan-300" : "bg-gray-500/15 text-gray-300"}`}
              >
                {databaseStatus}
              </span>
            </div>
            <div className="mt-2 space-y-1 text-xs text-gray-400">
              <p>Motor: {database?.type ?? "No informado"}</p>
              <p>Host: {database?.host ?? "No informado"}</p>
            </div>
            <div className="mt-3 grid grid-cols-2 gap-3 text-sm">
              <div className="rounded-lg bg-white/5 p-3">
                <p className="text-gray-400">Conexiones activas</p>
                <p className="font-mono text-orange-300">{dbStats?.connections_active ?? "No informado"}</p>
              </div>
              <div className="rounded-lg bg-white/5 p-3">
                <p className="text-gray-400">Conexiones totales</p>
                <p className="font-mono text-orange-300">{dbStats?.connections_total ?? "No informado"}</p>
              </div>
              <div className="rounded-lg bg-white/5 p-3">
                <p className="text-gray-400">Conexiones inactivas</p>
                <p className="font-mono text-orange-300">{dbStats?.connections_idle ?? "No informado"}</p>
              </div>
              <div className="rounded-lg bg-white/5 p-3">
                <p className="text-gray-400">Locks</p>
                <p className="font-mono text-orange-300">{dbStats?.locks ?? "No informado"}</p>
              </div>
              <div className="rounded-lg bg-white/5 p-3">
                <p className="text-gray-400">Tamaño DB</p>
                <p className="font-mono text-orange-300">
                  {dbStats?.db_size_bytes == null ? "No informado" : formatBytes(dbStats.db_size_bytes)}
                </p>
              </div>
            </div>
          </div>

          {/* Consultas activas */}
          <div className="rounded-xl border border-white/5 bg-white/5 p-4">
            <div className="flex items-center justify-between">
              <h2 className="text-sm font-medium text-gray-300">Consultas activas</h2>
              <span className="text-xs text-gray-400">{dbActivity === null ? "No disponible" : dbActivity.length}</span>
            </div>
            <div className="mt-3 space-y-3">
              {dbActivity === null && (
                <p className="text-sm text-gray-500">El backend no expone el feed de consultas activas en esta lectura.</p>
              )}
              {dbActivity?.length === 0 && (
                <p className="text-sm text-gray-500">Sin consultas activas</p>
              )}
              {dbActivity && dbActivity
                .filter((q) => (filterUser ? q.user.toLowerCase().includes(filterUser.toLowerCase()) : true))
                .sort((a, b) => (sortByDuration ? b.duration_seconds - a.duration_seconds : 0))
                .map((q) => (
                  <div key={q.pid} className="rounded-lg bg-white/5 p-3">
                    <div className="flex items-center justify-between">
                      <div className="text-xs text-gray-300">
                        <span className="font-mono">PID {q.pid}</span> · {q.user} · {q.state}
                      </div>
                      <div className="text-xs text-gray-400">{Math.round(q.duration_seconds)}s</div>
                    </div>
                    {q.wait_event && (
                      <p className="mt-1 text-xs text-amber-300">{q.wait_event}</p>
                    )}
                    <pre className="mt-2 whitespace-pre-wrap break-words text-xs text-gray-400">{q.query}</pre>
                  </div>
                ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
