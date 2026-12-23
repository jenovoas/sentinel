/**
 * DetailModal Component
 * Modal displaying detailed info for storage metrics
 * Follows Open/Closed Principle - open for extension via content variants
 */

import React from "react";
import { StorageSummary, AnomalyPoint } from "@/lib/types";
import type { DashboardStatus } from "@/lib/contracts";

interface DetailModalProps {
  isOpen: boolean;
  onClose: () => void;
  type: "metrics" | "anomalies" | "database" | null;
  storage: StorageSummary | null;
  anomalies: AnomalyPoint[];
  anomaliesAvailable: boolean;
  dashboard?: DashboardStatus | null;
}

const formatBytes = (bytes: number | null): string => {
  if (bytes == null || !Number.isFinite(bytes)) return "No informado";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index++;
  }
  return `${value.toFixed(value >= 10 ? 0 : 1)} ${units[index]}`;
};

const DetailContent: React.FC<{
  type: "metrics" | "anomalies" | "database";
  storage: StorageSummary | null;
  anomalies: AnomalyPoint[];
  anomaliesAvailable: boolean;
  dashboard?: DashboardStatus | null;
}> = ({ type, storage, anomalies, anomaliesAvailable, dashboard }) => {
  switch (type) {
    case "metrics":
      return (
        <>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Muestras almacenadas</span>
              <span className="text-2xl font-bold text-cyan-400">
                {storage?.available
                  ? storage.metrics_count != null ? storage.metrics_count.toLocaleString() : "No informado"
                  : "No disponible"}
              </span>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Última muestra</span>
              <span className="text-sm text-gray-200">
                {storage?.available && storage.latest_metric_at ? new Date(storage.latest_metric_at).toLocaleString() : "No informado"}
              </span>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Estado</span>
              <span className={`text-sm font-semibold ${storage?.available ? "text-emerald-400" : "text-gray-400"}`}>
                {!storage?.available ? "No disponible" : storage.status === "no_data" ? "Sin muestras" : "Disponible"}
              </span>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4 text-xs text-gray-400 space-y-1">
            <p>
              • Almacenamiento: {storage?.storage_type ?? "tipo no informado"}; persistencia:{" "}
              {storage?.persisted === true ? "activa" : storage?.persisted === false ? "no persistente" : "no informada"}.
            </p>
            <p>
              • Capacidad de retención:{" "}
              {storage?.retention_capacity != null ? `${storage.retention_capacity.toLocaleString()} muestras` : "no informada"}.
            </p>
            <p>
              • {storage?.persisted === true
                ? "El backend confirma que las muestras se persisten."
                : storage?.persisted === false
                  ? "El backend informa que las muestras solo se mantienen en memoria."
                  : "El backend no informó la persistencia en esta lectura."}
            </p>
          </div>
        </>
      );

    case "anomalies":
      return (
        <>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Anomalías en la lectura actual</span>
              <span className="text-2xl font-bold text-amber-400">{anomaliesAvailable ? anomalies.length : "No disponible"}</span>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <p className="text-gray-300 text-sm font-semibold mb-3">Anomalías del snapshot actual:</p>
            <div className="space-y-2 max-h-48 overflow-y-auto">
              {!anomaliesAvailable ? (
                <p className="text-xs text-gray-500">El backend no proporcionó un snapshot de anomalías.</p>
              ) : anomalies.length === 0 ? (
                <p className="text-xs text-gray-500">No se detectaron anomalías en el snapshot actual.</p>
              ) : (
                anomalies.slice(0, 10).map((a) => (
                  <div key={a.id} className="text-xs border border-white/5 rounded p-2 flex items-center justify-between">
                    <span className="text-gray-200">{a.title}</span>
                    <span
                      className={`px-2 py-1 rounded text-xs font-semibold ${
                        a.severity === "critical"
                          ? "bg-rose-500/20 text-rose-300"
                          : a.severity === "warning"
                          ? "bg-amber-500/20 text-amber-300"
                          : "bg-cyan-500/20 text-cyan-300"
                      }`}
                    >
                      {a.severity}
                    </span>
                  </div>
                ))
              )}
            </div>
          </div>
        </>
      );

    case "database": {
      const database = dashboard?.database ?? null;
      const stats = dashboard?.dbStats ?? null;
      const activity = dashboard?.dbActivity ?? null;
      const status = database?.status ?? dashboard?.dbHealthStatus ?? null;
      return (
        <>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Estado de base de datos</span>
              <span className="text-sm font-semibold text-emerald-300">{status ?? "No informado"}</span>
            </div>
            <p className="mt-2 text-xs text-gray-400">
              Motor: {database?.type ?? "No informado"} · Host: {database?.host ?? "No informado"}
            </p>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="flex items-center justify-between">
              <span className="text-gray-300">Tamaño de base de datos</span>
              <span className="text-2xl font-bold text-gray-300">{formatBytes(stats?.db_size_bytes ?? null)}</span>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4">
            <div className="grid grid-cols-2 gap-4">
              <div>
                <p className="text-xs text-gray-400">Conexiones activas / totales</p>
                <p className="text-xl font-semibold text-gray-300">
                  {stats?.connections_active != null && stats.connections_total != null
                    ? `${stats.connections_active} / ${stats.connections_total}`
                    : "No informado"}
                </p>
              </div>
              <div>
                <p className="text-xs text-gray-400">Consultas activas</p>
                <p className="text-xl font-semibold text-gray-300">
                  {activity != null ? activity.length : "No informado"}
                </p>
              </div>
            </div>
          </div>
          <div className="rounded-lg border border-white/5 bg-black/40 p-4 text-xs text-gray-400">
            {dashboard
              ? "Datos reportados por el endpoint de estado del backend; los campos ausentes se muestran como «No informado»."
              : "No se recibió el estado de base de datos en la última lectura."}
          </div>
        </>
      );
    }
  }
};

const getTitleAndColor = (
  type: "metrics" | "anomalies" | "database"
): { title: string; color: string } => {
  switch (type) {
    case "metrics":
      return { title: "Métricas Guardadas", color: "#22d3ee" };
    case "anomalies":
      return { title: "Anomalías Detectadas", color: "#fbbf24" };
    case "database":
      return { title: "Base de Datos", color: "#10b981" };
  }
};

export const DetailModal: React.FC<DetailModalProps> = ({
  isOpen,
  onClose,
  type,
  storage,
  anomalies,
  anomaliesAvailable,
  dashboard,
}) => {
  if (!isOpen || !type) return null;

  const { title } = getTitleAndColor(type);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 backdrop-blur-sm p-4"
      onClick={onClose}
    >
      <div
        className="relative bg-slate-900 border border-white/10 rounded-2xl shadow-[0_40px_100px_-20px_rgba(0,0,0,0.8)] max-w-2xl w-full p-6 animate-[fadeIn_0.2s_ease-out]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between mb-6">
          <div>
            <h2 className="text-2xl font-bold text-white">{title}</h2>
            <p className="text-sm text-gray-400">Detalle del almacenamiento y estado reportado</p>
          </div>
          <button
            onClick={onClose}
            className="text-gray-400 hover:text-white transition-colors p-2 hover:bg-white/10 rounded-lg"
          >
            <svg className="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </div>

        <div className="space-y-4">
          <DetailContent type={type} storage={storage} anomalies={anomalies} anomaliesAvailable={anomaliesAvailable} dashboard={dashboard} />
        </div>
      </div>
    </div>
  );
};
