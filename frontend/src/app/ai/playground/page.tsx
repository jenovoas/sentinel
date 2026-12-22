"use client";

import { useEffect, useState } from "react";
import { Card, CardHeader, CardTitle, CardDescription, CardContent } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import Link from "next/link";
import { csrfTokenFromCookie } from "@/lib/session-client";
import { describeAiError } from "@/lib/contracts";

type AiHealth = {
    status: string | null;
    enabled: boolean | null;
    model: string | null;
};

function parseAiHealth(value: unknown): AiHealth {
    const record = typeof value === "object" && value !== null ? value as Record<string, unknown> : {};
    const status = typeof record.status === "string" ? record.status : null;
    const enabled = typeof record.enabled === "boolean" ? record.enabled : null;
    const model = typeof record.model === "string" ? record.model : null;
    return { status, enabled, model };
}

export default function AIPlaygroundPage() {
    const [prompt, setPrompt] = useState("");
    const [response, setResponse] = useState("");
    const [error, setError] = useState("");
    const [health, setHealth] = useState<AiHealth | null>(null);
    const [healthChecked, setHealthChecked] = useState(false);
    const [loading, setLoading] = useState(false);
    const [history, setHistory] = useState<Array<{
        prompt: string;
        response: string;
        timestamp: Date;
    }>>([]);

    const examplePrompts = [
        "¿Qué es una anomalía de CPU?",
        "Explica qué es Prometheus en 10 palabras",
        "¿Cómo optimizar una base de datos?",
        "¿Qué causa un memory leak?",
        "Explica qué es latencia",
        "¿Cómo funciona Redis?",
    ];

    useEffect(() => {
        let active = true;
        const loadHealth = async () => {
            try {
                const res = await fetch("/api/v1/ai/health", { cache: "no-store" });
                if (!res.ok) throw new Error(`HTTP ${res.status}`);
                const parsed = parseAiHealth(await res.json());
                if (active) setHealth(parsed);
            } catch {
                if (active) setHealth({ status: "unavailable", enabled: false, model: null });
            } finally {
                if (active) setHealthChecked(true);
            }
        };
        void loadHealth();
        return () => { active = false; };
    }, []);

    const handleQuery = async () => {
        if (!prompt.trim() || loading) return;

        setLoading(true);
        setResponse("");
        setError("");

        try {
            const res = await fetch("/api/v1/ai/query", {
                method: "POST",
                headers: {
                    "Content-Type": "application/json",
                    "x-csrf-token": csrfTokenFromCookie(),
                },
                body: JSON.stringify({ prompt }),
            });

            const data: unknown = await res.json().catch(() => null);
            if (!res.ok) {
                throw new Error(describeAiError(res.status, data));
            }

            const record = typeof data === "object" && data !== null ? data as Record<string, unknown> : {};
            const text = typeof record.response === "string" && record.response.trim().length > 0
                ? record.response
                : JSON.stringify(data, null, 2);
            setResponse(text);
            setHistory((previous) => [
                { prompt, response: text, timestamp: new Date() },
                ...previous,
            ]);
            setHealth((current) => current ?? { status: "healthy", enabled: true, model: null });
        } catch (cause) {
            console.error("AI query error:", cause);
            setError(cause instanceof Error ? cause.message : "No se pudo completar la consulta con el servicio de IA.");
        } finally {
            setLoading(false);
        }
    };

    const handleKeyPress = (e: React.KeyboardEvent) => {
        if (e.key === "Enter" && e.ctrlKey) {
            void handleQuery();
        }
    };

    const copyToClipboard = (text: string) => {
        void navigator.clipboard.writeText(text);
    };

    const healthUnavailable = healthChecked && health !== null && (
        health.enabled === false || (health.status !== null && health.status !== "healthy")
    );

    return (
        <main className="min-h-screen bg-gradient-to-br from-slate-950 via-slate-900 to-slate-950 text-gray-100">
            <div
                className="absolute inset-0 opacity-50 blur-3xl bg-[radial-gradient(circle_at_20%_20%,rgba(139,92,246,0.12),transparent_35%),radial-gradient(circle_at_80%_0%,rgba(34,211,238,0.12),transparent_30%)]"
                aria-hidden
            />

            <div className="relative mx-auto max-w-7xl px-6 py-10">
                {/* Header */}
                <header className="mb-8">
                    <div className="flex items-center justify-between gap-4">
                        <div>
                            <p className="text-sm uppercase tracking-[0.25em] text-purple-200/70">Sentinel · Asistente IA</p>
                            <h1 className="text-4xl md:text-5xl font-semibold tracking-tight text-white">
                                Consulta al asistente IA
                            </h1>
                            <p className="text-gray-300 mt-2 max-w-2xl">
                                Envía una consulta al servicio de IA local (Ollama) a través del backend de Sentinel.
                                Las respuestas dependen de que el servicio de IA esté disponible.
                            </p>
                        </div>
                        <Link href="/dashboard">
                            <Button variant="outline">← Volver al panel</Button>
                        </Link>
                    </div>
                </header>

                {healthUnavailable && (
                    <div role="status" className="mb-6 rounded-lg border border-amber-500/30 bg-amber-500/10 p-4 text-sm text-amber-200">
                        <p className="font-semibold">Servicio de IA local no disponible</p>
                        <p className="mt-1">
                            Estado informado por el backend: {health?.status ?? "desconocido"}
                            {health?.model ? ` · modelo configurado: ${health.model}` : ""}.
                            Las consultas fallarán hasta que Ollama esté activo y conectado.
                        </p>
                    </div>
                )}
                {healthChecked && health && !healthUnavailable && health.model && (
                    <p className="mb-6 text-xs text-gray-400">Modelo configurado: <span className="text-gray-200">{health.model}</span></p>
                )}

                <div className="grid gap-6 lg:grid-cols-3">
                    {/* Left: Query Interface (2 columns) */}
                    <div className="lg:col-span-2 space-y-6">
                        {/* Query Input */}
                        <Card className="bg-white/5 backdrop-blur-xl border-white/10">
                            <CardHeader>
                                <CardTitle className="flex items-center gap-2">
                                    <span className="text-purple-400">💬</span>
                                    Consulta
                                </CardTitle>
                                <CardDescription>La consulta se envía como campo prompt al servicio de IA.</CardDescription>
                            </CardHeader>
                            <CardContent className="space-y-4">
                                <div>
                                    <textarea
                                        placeholder="Escribe tu consulta… (Ctrl+Enter para enviar)"
                                        value={prompt}
                                        onChange={(e) => setPrompt(e.target.value)}
                                        onKeyDown={handleKeyPress}
                                        rows={6}
                                        className="w-full resize-none rounded-lg bg-slate-900/50 border border-white/10 p-4 text-gray-100 placeholder:text-gray-500 focus:outline-none focus:ring-2 focus:ring-purple-500/50"
                                    />
                                </div>

                                <p className="rounded-lg border border-white/10 bg-white/5 p-3 text-sm text-gray-300">
                                    El backend exige el campo <code>prompt</code> y puede rechazar la solicitud si el prompt no supera sus controles de seguridad.
                                </p>

                                <Button
                                    onClick={() => void handleQuery()}
                                    disabled={!prompt.trim() || loading}
                                    className="w-full bg-purple-600 hover:bg-purple-700"
                                >
                                    {loading ? (
                                        <>
                                            <span className="animate-spin mr-2">⏳</span>
                                            Consultando…
                                        </>
                                    ) : (
                                        <>
                                            <span className="mr-2">🤖</span>
                                            Enviar consulta
                                        </>
                                    )}
                                </Button>
                            </CardContent>
                        </Card>

                        {error && (
                            <Card className="bg-white/5 backdrop-blur-xl border-rose-500/20">
                                <CardHeader>
                                    <CardTitle className="flex items-center gap-2 text-rose-300">
                                        <span>⚠️</span>
                                        No se pudo completar la consulta
                                    </CardTitle>
                                </CardHeader>
                                <CardContent>
                                    <p role="alert" className="text-sm text-rose-200">{error}</p>
                                </CardContent>
                            </Card>
                        )}

                        {/* Response */}
                        {response && (
                            <Card className="bg-white/5 backdrop-blur-xl border-purple-500/20">
                                <CardHeader>
                                    <div className="flex items-center justify-between">
                                        <CardTitle className="flex items-center gap-2">
                                            <span className="text-purple-400">✨</span>
                                            Respuesta del asistente
                                        </CardTitle>
                                        <div className="flex gap-2">
                                            <Button
                                                variant="outline"
                                                size="sm"
                                                onClick={() => copyToClipboard(response)}
                                            >
                                                📋 Copiar
                                            </Button>
                                        </div>
                                    </div>
                                </CardHeader>
                                <CardContent>
                                    <div className="bg-slate-900/50 rounded-lg p-4 font-mono text-sm whitespace-pre-wrap text-gray-300 border border-white/10">
                                        {response}
                                    </div>
                                </CardContent>
                            </Card>
                        )}
                    </div>

                    {/* Right: Examples & History */}
                    <div className="space-y-6">
                        {/* Example Prompts */}
                        <Card className="bg-white/5 backdrop-blur-xl border-white/10">
                            <CardHeader>
                                <CardTitle className="flex items-center gap-2">
                                    <span className="text-cyan-400">💡</span>
                                    Consultas de ejemplo
                                </CardTitle>
                                <CardDescription>Pulsa para usarla</CardDescription>
                            </CardHeader>
                            <CardContent className="space-y-2">
                                {examplePrompts.map((example, i) => (
                                    <button
                                        key={i}
                                        onClick={() => setPrompt(example)}
                                        className="w-full text-left bg-slate-900/50 hover:bg-slate-800/50 border border-white/10 rounded-lg p-3 text-sm text-gray-300 transition-colors"
                                    >
                                        {example}
                                    </button>
                                ))}
                            </CardContent>
                        </Card>

                        {/* Query History */}
                        <Card className="bg-white/5 backdrop-blur-xl border-white/10">
                            <CardHeader>
                                <div className="flex items-center justify-between">
                                    <CardTitle className="flex items-center gap-2">
                                        <span className="text-emerald-400">📜</span>
                                        Historial de consultas
                                    </CardTitle>
                                    {history.length > 0 && (
                                        <Button
                                            variant="outline"
                                            size="sm"
                                            onClick={() => setHistory([])}
                                        >
                                            Limpiar
                                        </Button>
                                    )}
                                </div>
                            </CardHeader>
                            <CardContent>
                                {history.length === 0 ? (
                                    <p className="text-sm text-gray-400">Aún no hay consultas</p>
                                ) : (
                                    <div className="space-y-3 max-h-96 overflow-y-auto">
                                        {history.map((item, i) => (
                                            <div
                                                key={i}
                                                className="bg-slate-900/50 rounded-lg p-3 border border-white/10 cursor-pointer hover:border-purple-500/30 transition-colors"
                                                onClick={() => setPrompt(item.prompt)}
                                            >
                                                <div className="flex items-center justify-between mb-2">
                                                    <p className="text-xs text-gray-400">
                                                        {item.timestamp.toLocaleTimeString()}
                                                    </p>
                                                    <Badge variant="outline" className="text-xs">
                                                        IA
                                                    </Badge>
                                                </div>
                                                <p className="text-sm font-medium text-purple-400 mb-2 line-clamp-2">
                                                    {item.prompt}
                                                </p>
                                                <p className="text-xs text-gray-300 line-clamp-3">
                                                    {item.response}
                                                </p>
                                            </div>
                                        ))}
                                    </div>
                                )}
                            </CardContent>
                        </Card>
                    </div>
                </div>

                {/* Info Footer */}
                <div className="mt-8 bg-purple-500/10 border border-purple-500/20 rounded-lg p-4">
                    <div className="flex items-start gap-3">
                        <span className="text-2xl">ℹ️</span>
                        <div>
                            <p className="text-purple-400 font-semibold mb-1">Servicio de IA local</p>
                            <p className="text-sm text-gray-300">
                                Esta vista llama a <code>/api/v1/ai/query</code> a través del backend de Sentinel y muestra la respuesta o el error devuelto.
                                No verifica hechos con TruthSync ni garantiza disponibilidad si Ollama no está activo.
                            </p>
                        </div>
                    </div>
                </div>
            </div>
        </main>
    );
}
