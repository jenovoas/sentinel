/**
 * FailSafeSecurityCard Component
 *
 * Displays fail-safe security layer status and active playbooks.
 * Shows automated response system that triggers when primary systems fail.
 */

"use client";

import { useCallback, useEffect, useState } from 'react';
import { Card, CardHeader, CardTitle, CardDescription, CardContent } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import Link from "next/link";
import { parseFailSafeStatus, type FailSafeStatus } from "@/lib/contracts";

export function FailSafeSecurityCard() {
    const [status, setStatus] = useState<FailSafeStatus | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState<string | null>(null);

    const fetchStatus = useCallback(async () => {
        try {
            const res = await fetch('/api/v1/failsafe/status', { cache: 'no-store' });
            if (!res.ok) throw new Error(`HTTP ${res.status}`);
            const data = parseFailSafeStatus(await res.json());
            setStatus(data);
            setError(null);
        } catch (err) {
            setError(err instanceof Error ? err.message : 'No se pudo cargar el estado');
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void fetchStatus();
        const interval = setInterval(() => void fetchStatus(), 30000);
        return () => clearInterval(interval);
    }, [fetchStatus]);

    if (loading) {
        return (
            <Card className="bg-white/5 backdrop-blur-xl border-white/10">
                <CardContent className="p-6">
                    <div className="flex items-center justify-center">
                        <div className="w-8 h-8 border-4 border-cyan-500 border-t-transparent rounded-full animate-spin" />
                    </div>
                </CardContent>
            </Card>
        );
    }

    if (error) {
        return (
            <Card className="bg-white/5 backdrop-blur-xl border-white/10">
                <CardContent className="p-6">
                    <div className="text-center text-rose-400">
                        <p className="font-semibold mb-2">No se pudo cargar el estado fail-safe</p>
                        <p className="text-sm text-gray-400">{error}</p>
                        <Button variant="outline" className="mt-4" onClick={() => void fetchStatus()}>
                            Reintentar
                        </Button>
                    </div>
                </CardContent>
            </Card>
        );
    }

    if (!status) return null;

    const available = status.available === true;
    const availabilityLabel = available
        ? 'RUNTIME DISPONIBLE'
        : status.available === false
            ? 'NO DISPONIBLE'
            : 'DISPONIBILIDAD NO INFORMADA';
    const availabilityClasses = available
        ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/20'
        : 'bg-amber-500/10 text-amber-300 border-amber-500/20';
    const qhc = status.qhcSync;
    const qhcLabel = !qhc
        ? 'No disponible'
        : qhc.connected && !qhc.stale
            ? 'Sincronizado'
            : qhc.connected
                ? 'Sincronización obsoleta'
                : 'Sin sincronizar';
    const qhcTick = qhc?.tick == null ? 'No disponible' : qhc.tick.toLocaleString();

    return (
        <Card className="bg-white/5 backdrop-blur-xl border-white/10">
            <CardHeader>
                <div className="flex items-center justify-between gap-3">
                    <CardTitle className="flex items-center gap-2">
                        <span className="text-emerald-400">🛡️</span>
                        Fail-Safe Security
                    </CardTitle>
                    <Badge variant="outline" className={availabilityClasses}>
                        {availabilityLabel}
                    </Badge>
                </div>
                <CardDescription>
                    Estado del runtime fail-safe y de la sincronización QHC reportados por el backend.
                    {status.status ? ` Estado: ${status.status}.` : ""}
                </CardDescription>
            </CardHeader>
            <CardContent>
                <div className="space-y-4">
                    <div className="grid grid-cols-3 gap-3">
                        <div className="text-center p-3 rounded bg-slate-800/30">
                            <p className="text-sm font-bold text-cyan-400">{qhcLabel}</p>
                            <p className="text-xs text-gray-400">Estado QHC</p>
                        </div>
                        <div className="text-center p-3 rounded bg-slate-800/30">
                            <p className="text-lg font-bold text-gray-300">{qhcTick}</p>
                            <p className="text-xs text-gray-400">Último tick QHC</p>
                        </div>
                        <div className="text-center p-3 rounded bg-slate-800/30">
                            <p className="text-lg font-bold text-gray-300">
                                {status.activePlaybooks == null ? "No informado" : status.activePlaybooks}
                            </p>
                            <p className="text-xs text-gray-400">Playbooks activos</p>
                        </div>
                    </div>

                    <div className="rounded-lg bg-slate-800/50 p-3 text-sm text-gray-300 space-y-1">
                        <p>
                            {status.playbookMetricsAvailable === true
                                ? status.successRate30d == null
                                    ? "Métricas de playbooks informadas sin tasa de éxito disponible."
                                    : `Tasa de éxito (30 días): ${(status.successRate30d * 100).toFixed(1)}%.`
                                : "El backend no expone métricas históricas de playbooks en esta lectura."}
                        </p>
                        <p>
                            {status.executionHistoryAvailable === true
                                ? status.totalExecutions == null
                                    ? "Historial de ejecuciones disponible sin conteo informado."
                                    : `Ejecuciones registradas: ${status.totalExecutions}.`
                                : "El backend no expone historial de ejecuciones de playbooks."}
                        </p>
                        {status.lastAutoRemediation && (
                            <p>Última remediación automática: {status.lastAutoRemediation}</p>
                        )}
                    </div>

                    <div className="flex gap-2">
                        <Link href="/security/watchdog" className="flex-1">
                            <Button variant="outline" className="w-full">
                                Ver watchdog
                            </Button>
                        </Link>
                        <Link href="/analytics" className="flex-1">
                            <Button variant="outline" className="w-full">
                                Ver métricas
                            </Button>
                        </Link>
                    </div>
                </div>
            </CardContent>
        </Card>
    );
}
