"use client";

import { Card, CardHeader, CardTitle, CardDescription, CardContent } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import Link from "next/link";

const unavailableSources = [
  {
    title: "Auditd",
    badge: "No expuesto",
    description: "No hay un endpoint conectado que exponga eventos de auditoría del kernel para esta vista.",
  },
  {
    title: "Detección de exploits",
    badge: "No expuesto",
    description: "El backend no publica métricas de exploits, escalada de privilegios ni ejecuciones sospechosas.",
  },
  {
    title: "Cumplimiento",
    badge: "Sin evaluación",
    description: "No existe una evaluación de cumplimiento disponible para mostrar en esta instalación.",
  },
  {
    title: "Análisis de seguridad IA",
    badge: "No disponible",
    description: "El servicio de IA no publica resultados de análisis de seguridad para esta pantalla.",
  },
];

export default function SecurityWatchdogPage() {
    return (
        <main className="min-h-screen bg-gradient-to-br from-slate-950 via-slate-900 to-slate-950 text-gray-100">
            <div
                className="absolute inset-0 opacity-50 blur-3xl bg-[radial-gradient(circle_at_20%_20%,rgba(239,68,68,0.12),transparent_35%),radial-gradient(circle_at_80%_0%,rgba(249,115,22,0.12),transparent_30%)]"
                aria-hidden
            />

            <div className="relative mx-auto max-w-7xl px-6 py-10">
                {/* Header */}
                <header className="mb-8">
                    <div className="flex items-center justify-between gap-4">
                        <div>
                            <p className="text-sm uppercase tracking-[0.25em] text-rose-200/70">Sentinel Security</p>
                            <h1 className="text-4xl md:text-5xl font-semibold tracking-tight text-white">
                                Auditd Watchdog
                            </h1>
                            <p className="text-gray-300 mt-2 max-w-2xl">
                                El feed de auditd y las métricas de exploits no están expuestos por la API actual del backend.
                            </p>
                        </div>
                        <Link href="/dashboard">
                            <Button variant="outline">← Volver al panel</Button>
                        </Link>
                    </div>
                </header>

                {/* Security Status Hero */}
                <div className="mb-8 rounded-2xl border p-6 text-gray-300 bg-gray-500/10 border-gray-500/20">
                    <div className="flex items-start gap-3">
                        <span className="text-4xl">🔒</span>
                        <div>
                            <h2 className="text-2xl font-semibold text-white">Estado de seguridad no disponible</h2>
                            <p className="mt-2 text-sm opacity-80">
                                Esta vista no recibe eventos auditd ni resultados de detección de exploits desde el backend.
                                No se muestran contadores ni métricas porque no hay una fuente conectada que los proporcione,
                                y la ausencia de datos no confirma ni descarta actividad de seguridad.
                            </p>
                        </div>
                    </div>
                </div>

                {/* Honest unavailable sources */}
                <div className="grid gap-4 md:grid-cols-2">
                    {unavailableSources.map((source) => (
                        <Card key={source.title} className="bg-white/5 backdrop-blur-xl border-white/10">
                            <CardHeader>
                                <div className="flex items-center justify-between gap-2">
                                    <CardTitle className="text-lg text-white">{source.title}</CardTitle>
                                    <Badge variant="outline" className="bg-gray-500/10 text-gray-300 border-gray-500/20">
                                        {source.badge}
                                    </Badge>
                                </div>
                                <CardDescription>Fuente no conectada en esta instalación</CardDescription>
                            </CardHeader>
                            <CardContent>
                                <p className="text-sm text-gray-400">{source.description}</p>
                            </CardContent>
                        </Card>
                    ))}
                </div>

                {/* Info Footer */}
                <div className="mt-8 bg-rose-500/10 border border-rose-500/20 rounded-lg p-4">
                    <div className="flex items-start gap-3">
                        <span className="text-2xl">ℹ️</span>
                        <div>
                            <p className="text-rose-400 font-semibold mb-1">Auditd Watchdog</p>
                            <p className="text-sm text-gray-300">
                                Cuando el backend exponga un feed real de auditoría o detección, esta vista podrá mostrar sus datos.
                                Hasta entonces permanece como estado vacío honesto, sin valores simulados.
                            </p>
                        </div>
                    </div>
                </div>
            </div>
        </main>
    );
}
