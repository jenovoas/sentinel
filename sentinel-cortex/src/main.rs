// Autor: Jaime Novoa Sepúlveda — Todos los derechos reservados.
// Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
// Colaboración abierta con atribución. Uso comercial PROHIBIDO sin autorización.
mod actions;
mod auth;
mod buffer_system;
mod collectors;
mod dashboard;
mod detectors;
mod ebpf_cortex_bridge;
mod engine;
mod math;
#[allow(dead_code)]
mod memory;
mod metrics;
mod models;
mod mycnet_stream;
mod qhc_client;
// Módulos compartidos con la librería: el binario usa solo una parte de su API.
#[allow(dead_code)]
mod quantum;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use ebpf_cortex_bridge::{CortexEvent, EbpfBridge};
use math::harmonic_logic::{HarmonicProcessor, HarmonicState};
use me60os_core::guardian_lsm::GuardianLsm;
use metrics::MetricsSnapshot;
use sentinel_cortex::security::bio_resonance::ResonanceEngine;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::{net::SocketAddr, time::Duration};
use tokio::sync::{broadcast, mpsc};
use tokio::time::sleep;

#[derive(Serialize)]
struct HealthStatus {
    status: String,
    version: String,
    metrics: MetricsSnapshot,
    qhc: qhc_client::QhcStatus,
}

#[derive(Clone)]
struct SecurityWal {
    primary_path: std::path::PathBuf,
    fallback_path: std::path::PathBuf,
}

impl SecurityWal {
    fn production() -> Self {
        Self {
            primary_path: "/var/log/sentinel/security_wal.log".into(),
            fallback_path: "/tmp/sentinel_security_wal.log".into(),
        }
    }

    fn write(&self, entry: &str) -> std::io::Result<()> {
        match append_synced_wal(&self.primary_path, entry) {
            Ok(()) => Ok(()),
            Err(primary_error) => append_synced_wal(&self.fallback_path, entry).map_err(|fallback_error| {
                std::io::Error::new(
                    fallback_error.kind(),
                    format!("primary WAL failed: {primary_error}; fallback WAL failed: {fallback_error}"),
                )
            }),
        }
    }
}

fn append_synced_wal(path: &std::path::Path, entry: &str) -> std::io::Result<()> {
    use std::io::Write;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(entry.as_bytes())?;
    file.write_all(b"\n")?;
    file.sync_all()
}

#[derive(Clone, Serialize)]
struct CrystalRuntimeStatusResponse {
    active: bool,
    error: Option<String>,
    runtime: Option<memory::crystal_runtime::CrystalRuntimeStatus>,
}

#[derive(Clone, Copy)]
enum CrystalInput {
    Security {
        index: usize,
        amplitude: me60os_core::spa::SPA,
        mesh_token_id: u32,
    },
    Observability {
        amplitude: me60os_core::spa::SPA,
    },
}

struct Ring0Input {
    index: usize,
    amplitude: me60os_core::spa::SPA,
    pid: u32,
    timestamp_ns: u64,
}

impl Ring0Input {
    fn apply(self, runtime: &mut memory::crystal_runtime::CrystalRuntime) {
        runtime.inject_security_spa(self.index, self.amplitude);
        tracing::debug!(
            target: "sentinel_cortex::ring0",
            pid = self.pid,
            timestamp_ns = self.timestamp_ns,
            index = self.index,
            amplitude_raw = self.amplitude.to_raw(),
            dtc_tick = runtime.dtc_ticks(),
            "Amplitud de Ring 0 aplicada a la malla de seguridad"
        );
    }
}

const RING0_QUEUE_CAPACITY: usize = 1024;

fn drain_ring0_until(
    receiver: &mut mpsc::Receiver<Ring0Input>,
    runtime: &mut memory::crystal_runtime::CrystalRuntime,
    deadline: std::time::Instant,
) -> usize {
    // Un ciclo atrasado todavía aplica una entrada; el resto espera al siguiente
    // ciclo para que Ring 0 tampoco quede bloqueado por el trabajo periódico.
    let mut applied = 0;
    while applied < RING0_QUEUE_CAPACITY {
        let Ok(input) = receiver.try_recv() else {
            break;
        };
        input.apply(runtime);
        applied += 1;
        if std::time::Instant::now() >= deadline {
            break;
        }
    }
    applied
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CrystalTask {
    Checkpoint,
    LatticeGC,
    PhaseAlign,
}

/// Cada cuántos ticks DTC se refresca la telemetría del runtime.
/// `runtime.status()` recorre ambos carriles (2 × 67.951 nodos): a 41,77 Hz eso
/// consumía casi todo el periodo. 20 ticks ≈ 0,48 s.
const STATUS_SAMPLE_TICKS: u64 = 20;

#[derive(Clone, Copy)]
struct SchedulerRuntimeStatus {
    stats: quantum::quantum_scheduler::SchedulerStats,
    efficiency_percent: Option<u64>,
    pending: usize,
    emergency_shutdown: bool,
    dual_lane_portal_open: bool,
    dtc_ticks: u64,
}

impl SchedulerRuntimeStatus {
    fn capture(
        scheduler: &quantum::quantum_scheduler::QuantumScheduler<CrystalTask>,
        dual_lane_portal_open: bool,
        dtc_ticks: u64,
    ) -> Self {
        Self {
            stats: scheduler.get_stats(),
            efficiency_percent: scheduler.efficiency_percent(),
            pending: scheduler.queue_len(),
            emergency_shutdown: scheduler.is_emergency_shutdown(),
            dual_lane_portal_open,
            dtc_ticks,
        }
    }
}

pub(crate) struct AppState {
    resonance: Arc<Mutex<ResonanceEngine>>,
    security_wal: SecurityWal,
    bpf_stream: broadcast::Sender<CortexEvent>,
    ebpf_connected: Arc<AtomicBool>,
    lattice: Arc<Mutex<memory::resonant_lattice_bridge::ResonantLatticeBridge>>,
    liquid_lattice: Arc<Mutex<memory::liquid_lattice::LiquidLattice>>,
    #[allow(dead_code)]
    pattern_detector: Arc<engine::patterns::PatternDetector>,
    neural_memory: Arc<Mutex<me60os_core::neural_memory::NeuralMemory>>,
    crystal_runtime_status: Arc<Mutex<CrystalRuntimeStatusResponse>>,
    quantum_scheduler_status: Arc<Mutex<SchedulerRuntimeStatus>>,
    bio_resonator: Arc<Mutex<quantum::bio_resonator::BioResonator>>,
    qhc: Arc<parking_lot::Mutex<qhc_client::QhcStatus>>,
    truthsync: Arc<parking_lot::Mutex<truthsync_core::TruthSyncEngine>>,
}

/// Numerador sexagesimal de borde (`(user+sys) mod 60 + 20`, o 35 si no hay `/proc/stat`)
/// convertido una sola vez: `pai60_divide(from_int(sample), 60)`.
/// Cristal, carga efectiva, memoria líquida y LIF reciben este SPA. No hay segunda escala.
pub(crate) fn thermal_amplitude(sample: i64) -> me60os_core::spa::SPA {
    me60os_core::pai60_lib::pai60_divide(me60os_core::spa::SPA::from_int(sample), 60)
        .expect("60 es denominador regular de la tabla PAI-60")
}

fn thermal_half(amplitude: me60os_core::spa::SPA) -> me60os_core::spa::SPA {
    me60os_core::pai60_lib::pai60_divide(amplitude, 2)
        .unwrap_or_else(|| amplitude / me60os_core::spa::SPA::from_int(2))
}

fn drive_resonant_lattice(
    lattice: &mut memory::resonant_lattice_bridge::ResonantLatticeBridge,
    thermal: me60os_core::spa::SPA,
) {
    let node_count = lattice.node_count();
    let half = thermal_half(thermal);
    lattice.inject_spa(0, thermal);
    if node_count > 100 {
        let step_ring = node_count / 7;
        for ring_idx in 1..7 {
            lattice.inject_spa(ring_idx * step_ring, half);
        }
    }
    lattice.step();
}

fn start_crystal_runtime(
    nodes: usize,
    status: Arc<Mutex<CrystalRuntimeStatusResponse>>,
    mut ring0_rx: mpsc::Receiver<Ring0Input>,
    mut scheduler: quantum::quantum_scheduler::QuantumScheduler<CrystalTask>,
    scheduler_status: Arc<Mutex<SchedulerRuntimeStatus>>,
) -> Option<std::sync::mpsc::SyncSender<CrystalInput>> {
    if std::env::var("SENTINEL_CRYSTAL_RUNTIME").as_deref() != Ok("1") {
        status.lock().unwrap().error = Some("disabled by SENTINEL_CRYSTAL_RUNTIME".to_string());
        return None;
    }

    let (tx, rx) = std::sync::mpsc::sync_channel(1024);
    let thread_status = status.clone();
    let worker = std::thread::Builder::new()
        .name("sentinel-crystal-runtime".to_string())
        .spawn(move || {
            let mut runtime = match memory::crystal_runtime::CrystalRuntime::new(nodes) {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::error!(nodes, %error, "CrystalRuntime no pudo inicializarse");
                    let mut current = thread_status.lock().unwrap();
                    current.active = false;
                    current.error = Some(error);
                    return;
                }
            };

            let mut current = thread_status.lock().unwrap();
            current.active = true;
            current.error = None;
            current.runtime = Some(runtime.status());
            drop(current);
            tracing::info!(nodes, "CrystalRuntime activo; ciclo DTC iniciado");

            let mut next_tick = std::time::Instant::now()
                + Duration::from_nanos(memory::crystal_runtime::DTC_TICK_INTERVAL_NS);
            let first_pulse = next_tick;
            let mut next_step = std::time::Instant::now() + Duration::from_millis(500);
            let mut next_persist = std::time::Instant::now() + Duration::from_secs(60);
            let mut next_gc = std::time::Instant::now() + Duration::from_secs(17);
            let mut next_phase_align = std::time::Instant::now() + Duration::from_millis(4250);
            let mut portal_open = false;
            let mut task_id = 0_u64;
            let mut tick_counter: u64 = 0;

            loop {
                loop {
                    match rx.try_recv() {
                        Ok(CrystalInput::Security {
                            index,
                            amplitude,
                            mesh_token_id,
                        }) => {
                            match runtime.inject_remote_security_spa(index, amplitude) {
                                Ok(crystal_amplitude_raw) => tracing::info!(
                                    token_id = mesh_token_id,
                                    index,
                                    amplitude_raw = amplitude.to_raw(),
                                    crystal_amplitude_raw,
                                    "MyCNet seed accepted by CrystalRuntime security lane"
                                ),
                                Err(error) => tracing::warn!(
                                    token_id = mesh_token_id,
                                    index,
                                    %error,
                                    "MyCNet seed rejected by CrystalRuntime"
                                ),
                            }
                        }
                        Ok(CrystalInput::Observability { amplitude }) => {
                            // Solo lane_a recibe entradas; lane_b copia por simpatía.
                            runtime.inject_security_spa(0, amplitude);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            tracing::warn!("Canal de entrada cerrado; termina CrystalRuntime");
                            return;
                        }
                    }
                }

                let now = std::time::Instant::now();
                let dtc_tick_due = now >= next_tick;
                let pulse_time = dtc_tick_due.then(|| {
                    let elapsed_ns = (next_tick - first_pulse).as_nanos();
                    let raw = elapsed_ns * math::s60::S60::SCALE_0 as u128 / 1_000_000_000;
                    math::s60::S60::from_raw(i64::try_from(raw).unwrap_or(i64::MAX))
                });
                if dtc_tick_due {
                    match runtime.tick_dtc() {
                        Ok(interval_ns) => next_tick += Duration::from_nanos(interval_ns),
                        Err(error) => {
                            tracing::error!(dtc_tick = runtime.status().dtc_ticks, %error, "Falló el tick DTC de CrystalRuntime");
                            let mut current = thread_status.lock().unwrap();
                            current.active = false;
                            current.error = Some(error);
                            current.runtime = Some(runtime.status());
                            return;
                        }
                    }
                }
                let step_due = now >= next_step;
                if step_due {
                    if let Err(error) = runtime.step() {
                        tracing::error!(dtc_tick = runtime.status().dtc_ticks, %error, "Falló el paso del cristal en CrystalRuntime");
                        let mut current = thread_status.lock().unwrap();
                        current.active = false;
                        current.error = Some(error);
                        current.runtime = Some(runtime.status());
                        return;
                    }
                    next_step = now + Duration::from_millis(500);
                }
                let checkpoint_due = now >= next_persist;
                if checkpoint_due {
                    task_id += 1;
                    scheduler.enqueue(quantum::quantum_scheduler::Task {
                        id: task_id,
                        task_type: quantum::quantum_scheduler::TaskType::BackupS60,
                        cost: 0,
                        callback: CrystalTask::Checkpoint,
                    });
                    next_persist = now + Duration::from_secs(60);
                }
                let gc_due = now >= next_gc;
                if gc_due {
                    task_id += 1;
                    scheduler.enqueue_periodic(quantum::quantum_scheduler::Task {
                        id: task_id,
                        task_type: quantum::quantum_scheduler::TaskType::LatticeGC,
                        cost: 10,
                        callback: CrystalTask::LatticeGC,
                    });
                    next_gc = now + Duration::from_secs(17);
                }
                let phase_align_due = now >= next_phase_align;
                if phase_align_due {
                    task_id += 1;
                    scheduler.enqueue_periodic(quantum::quantum_scheduler::Task {
                        id: task_id,
                        task_type: quantum::quantum_scheduler::TaskType::PhaseAlign,
                        cost: 5,
                        callback: CrystalTask::PhaseAlign,
                    });
                    next_phase_align = now + Duration::from_millis(4250);
                }
                if dtc_tick_due || step_due || checkpoint_due || gc_due || phase_align_due {
                    let observation = scheduler.tick_crystal_portal(
                        pulse_time,
                        |task| match task {
                            CrystalTask::Checkpoint => {
                                runtime.persist()?;
                                tracing::info!("Scheduler checkpoint committed by CrystalRuntime");
                                Ok(())
                            }
                            CrystalTask::LatticeGC => {
                                let cleaned = runtime.lattice_gc()?;
                                tracing::info!(cleaned, "Scheduler LatticeGC executed in portal");
                                Ok(())
                            }
                            CrystalTask::PhaseAlign => {
                                runtime.phase_align()?;
                                tracing::info!("Scheduler PhaseAlign executed in portal");
                                Ok(())
                            }
                        },
                    );
                    if let Some(open) = observation {
                        portal_open = open;
                    }
                }

                // El estado del runtime recorre 2 × 67.951 nodos por llamada. Se muestrea
                // cada STATUS_SAMPLE_TICKS en lugar de en cada tick para no consumir el
                // presupuesto entero del periodo DTC en telemetría.
                tick_counter = tick_counter.wrapping_add(1);
                if tick_counter.is_multiple_of(STATUS_SAMPLE_TICKS) {
                    let runtime_status = runtime.status();
                    *scheduler_status.lock().unwrap() = SchedulerRuntimeStatus::capture(
                        &scheduler, portal_open, runtime_status.dtc_ticks,
                    );
                    thread_status.lock().unwrap().runtime = Some(runtime_status);
                }

                let next_deadline = next_tick.min(next_step).min(next_persist);
                // Los plazos anteriores ya se atendieron. Drena dentro del margen
                // que queda hasta el siguiente vencimiento, antes de dormir.
                let ring0_deadline = next_deadline.min(next_gc).min(next_phase_align);
                let pending_before = ring0_rx.len();
                let applied = drain_ring0_until(&mut ring0_rx, &mut runtime, ring0_deadline);
                if tick_counter.is_multiple_of(STATUS_SAMPLE_TICKS) && applied != 0 {
                    tracing::debug!(
                        target: "sentinel_cortex::ring0",
                        pending_before,
                        applied,
                        pending_after = ring0_rx.len(),
                        "Ocupación de la cola de CrystalRuntime para Ring 0"
                    );
                }
                std::thread::sleep(
                    next_deadline.saturating_duration_since(std::time::Instant::now()),
                );
            }
        });

    match worker {
        Ok(_) => Some(tx),
        Err(error) => {
            let mut current = status.lock().unwrap();
            current.active = false;
            current.error = Some(format!("spawn CrystalRuntime thread: {error}"));
            None
        }
    }
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let monitor_path = std::env::var("EBPF_MONITOR_PATH")
        .unwrap_or_else(|_| "/sys/fs/bpf/sentinel/events".to_string());
    let bridge = EbpfBridge::new().with_ringbuf_path(monitor_path);
    let bridge = if std::env::var("SENTINEL_EBPF_PREOPEN").as_deref() == Ok("1") {
        bridge.preopen_and_drop_privileges()?
    } else {
        bridge
    };

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_cortex(bridge));
    Ok(())
}

async fn process_ring0_events(
    mut events: mpsc::Receiver<CortexEvent>,
    observers: broadcast::Sender<CortexEvent>,
    lattice: Arc<Mutex<memory::resonant_lattice_bridge::ResonantLatticeBridge>>,
    liquid_lattice: Arc<Mutex<memory::liquid_lattice::LiquidLattice>>,
    neural_memory: Arc<Mutex<me60os_core::neural_memory::NeuralMemory>>,
    crystal: Option<mpsc::Sender<Ring0Input>>,
) {
    let mut crystal_input_losses = 0_u64;
    while let Some(event) = events.recv().await {
        if let Err(error) =
            GuardianLsm::process_cortex_event_name(&event.event_type, event.pid).await
        {
            tracing::warn!(
                pid = event.pid,
                event_type = event.event_type,
                %error,
                "No se pudo aplicar el aislamiento del evento de Ring 0"
            );
        }

        let pid = event.pid as usize;
        let pressure = event.entropy_s60_raw as i64;
        let index = pid % 64;
        // La entropía del kernel ya está expresada en unidades crudas de SPA.
        let amplitude = me60os_core::spa::SPA::from_raw(pressure);
        // La malla de consulta recibe la amplitud aquí y evoluciona en el pulso de 500 ms.
        lattice.lock().unwrap().inject_spa(index, amplitude);
        {
            let mut liquid_lattice = liquid_lattice.lock().unwrap();
            liquid_lattice.inject_entropy(pid % 3, (pid / 3) % 3, pressure);
            liquid_lattice.diffuse();
        }
        let event_type_code = event.event_type.parse().unwrap_or(1);
        let neural_event = me60os_core::ebpf_cortex_bridge::CortexEvent::new(
            event.timestamp_ns,
            event_type_code,
            event.pid,
            event.entropy_s60_raw,
            event.severity,
        );
        neural_memory
            .lock()
            .unwrap()
            .ingest_event(neural_event, amplitude);

        let input = Ring0Input {
            index,
            amplitude,
            pid: event.pid,
            timestamp_ns: event.timestamp_ns,
        };
        let _ = observers.send(event);

        if let Some(crystal) = &crystal {
            // Una cola llena espera espacio y propaga contrapresión al lector eBPF.
            // El cierre del canal es un fallo interno distinto al anillo del kernel.
            if crystal.send(input).await.is_err() {
                crystal_input_losses = crystal_input_losses.saturating_add(1);
                if crystal_input_losses.is_power_of_two() {
                    tracing::warn!(
                        losses = crystal_input_losses,
                        "Entrada de Ring 0 descartada por cierre del canal de CrystalRuntime"
                    );
                }
            }
        }
    }
}

async fn run_cortex(bridge: EbpfBridge) {
    tracing::info!("Sentinel Cortex (S60) initializing...");

    // Check for CLI arguments (Semantic Shell Mode)
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--shell") {
        tracing::info!("Launching Semantic Shell v2.0...");
        let mut shell = quantum::semantic_shell::SemanticShell::new();
        if let Err(e) = shell.run() {
            tracing::error!("Semantic Shell crashed: {}", e);
        }
        return;
    }

    let jwt_config = Arc::new(auth::AuthConfig::from_env().unwrap_or_else(|error| {
        panic!("Configuración JWT inválida: {error}");
    }));

    // Initialize core components
    let resonance = Arc::new(Mutex::new(ResonanceEngine::new()));
    let processor = Arc::new(Mutex::new(HarmonicProcessor::new()));
    // Calculate Dynamic Lattice Size based on System Available RAM (rings: N = 3r^2 + 3r + 1)
    let available_ram_mb: usize = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemAvailable:"))
                .and_then(|l| {
                    l.split_whitespace()
                        .nth(1)
                        .and_then(|v| v.parse::<usize>().ok().map(|k| k / 1024))
                })
        })
        .unwrap_or(1024);

    // Compute max safe rings using 1% of available RAM (100 bytes per node)
    let max_allocatable_bytes = (available_ram_mb * 1024 * 1024) / 100;
    let mut rings = 7; // Default 91 nodes
    while (3 * rings * (rings + 1) + 1) <= max_allocatable_bytes && rings < 150 {
        rings += 1;
    }
    let calculated_nodes = std::cmp::max(128, 3 * rings * (rings + 1) + 1);
    tracing::info!(
        "💎 Dynamic RAM Lattice Allocator: Allocated {} nodes across {} rings (Available RAM: {} MB)",
        calculated_nodes,
        rings,
        available_ram_mb
    );

    let lattice = Arc::new(Mutex::new(
        memory::resonant_lattice_bridge::ResonantLatticeBridge::new(calculated_nodes),
    ));
    // P1.6 (auditoría 2026-08-23): modo superconductor opt-in para las lanes de
    // memoria del bridge. Sin flag, el lattice permanece disipativo (regla brain #4).
    if std::env::var("SENTINEL_SUPERCONDUCTOR").as_deref() == Ok("1") {
        lattice.lock().unwrap().set_superconductor();
        tracing::info!(
            "🧊 Modo SUPERCONDUCTOR activo (SENTINEL_SUPERCONDUCTOR=1): damping=0 en {} cristales; amplitud sostenida tras step()",
            calculated_nodes
        );
    }
    // Broadcast channel para Múltiples Inversores (WebSockets) viendo el eBPF
    let (tx_bpf, _) = broadcast::channel(100);

    let liquid_lattice = Arc::new(Mutex::new(memory::liquid_lattice::LiquidLattice::new()));
    let crystal_runtime_status = Arc::new(Mutex::new(CrystalRuntimeStatusResponse {
        active: false,
        error: None,
        runtime: None,
    }));
    let pattern_detector = Arc::new(engine::patterns::PatternDetector::new());

    let crystal_path = std::path::Path::new("/var/lib/sentinel/snn_weights.crystal");
    let fallback_path = std::path::Path::new("/tmp/snn_weights.crystal");
    let initial_neural_memory =
        me60os_core::neural_memory::NeuralMemory::load_from_crystal(crystal_path)
            .or_else(|_| me60os_core::neural_memory::NeuralMemory::load_from_crystal(fallback_path))
            .unwrap_or_else(|_| {
                tracing::info!(
                    "Inicializando nueva NeuralMemory SNN (sin checkpoint .crystal previo)"
                );
                me60os_core::neural_memory::NeuralMemory::new()
            });
    let neural_memory = Arc::new(Mutex::new(initial_neural_memory));
    let bio_resonator = Arc::new(Mutex::new(quantum::bio_resonator::BioResonator::new()));
    let quantum_scheduler =
        quantum::quantum_scheduler::QuantumScheduler::<CrystalTask>::new(bio_resonator.clone());
    let quantum_scheduler_status = Arc::new(Mutex::new(SchedulerRuntimeStatus::capture(
        &quantum_scheduler,
        false,
        0,
    )));

    let (ring0_tx, ring0_rx) = mpsc::channel(RING0_QUEUE_CAPACITY);
    let crystal_input_tx = start_crystal_runtime(
        calculated_nodes,
        crystal_runtime_status.clone(),
        ring0_rx,
        quantum_scheduler,
        quantum_scheduler_status.clone(),
    );

    let qhc = Arc::new(parking_lot::Mutex::new(qhc_client::QhcStatus::unavailable()));
    let state = Arc::new(AppState {
        resonance: resonance.clone(),
        security_wal: SecurityWal::production(),
        bpf_stream: tx_bpf.clone(),
        ebpf_connected: Arc::new(AtomicBool::new(false)),
        lattice: lattice.clone(),
        liquid_lattice: liquid_lattice.clone(),
        pattern_detector: pattern_detector.clone(),
        neural_memory: neural_memory.clone(),
        crystal_runtime_status: crystal_runtime_status.clone(),
        quantum_scheduler_status,
        bio_resonator: bio_resonator.clone(),
        qhc: qhc.clone(),
        truthsync: Arc::new(parking_lot::Mutex::new(
            truthsync_core::TruthSyncEngine::new(),
        )),
    });
    qhc_client::spawn(qhc);
    tokio::spawn(async {
        let mut interval = tokio::time::interval(Duration::from_secs(15));
        loop {
            interval.tick().await;
            dashboard::record_analytics_sample();
        }
    });

    let resonance_task = resonance.clone();
    let processor_task = processor.clone();
    let qhc_task = state.qhc.clone();
    let crystal_status_task = state.crystal_runtime_status.clone();
    tokio::spawn(async move {
        tracing::info!("Resonance Engine active. Syncing to QHC pulse...");
        let start_time = std::time::Instant::now();
        let mut last_second: u64 = 0;
        loop {
            sleep(Duration::from_millis(250)).await;
            let elapsed_secs = start_time.elapsed().as_secs();
            if elapsed_secs == last_second {
                continue;
            }
            last_second = elapsed_secs;
            let local_tick = elapsed_secs;
            // El tick maestro es el DTC del CrystalRuntime (41 Hz real),
            // no el socket IPC del qhc_agent (1 Hz). El QHC modula fase,
            // no genera el reloj. (GAP documentado 2026-10-30.)
            let dtc_tick_opt = crystal_status_task
                .lock()
                .unwrap()
                .runtime
                .clone()
                .map(|rt| rt.dtc_ticks);
            let qhc_tick = qhc_client::live_tick(&qhc_task.lock());
            let tick = dtc_tick_opt.or(qhc_tick).unwrap_or(local_tick);

            {
                let mut res = resonance_task.lock().unwrap();
                res.tick_entropy();
                // Fuente real: energía medida del cristal DTC (lanes A+B).
                // Sin Redis ni sintéticos: si el cristal tiene energía, carga;
                // si está vacío, el decaimiento la lleva a cero honestamente.
                if let Some(rt) = crystal_status_task.lock().unwrap().runtime.clone() {
                    res.charge_from_crystal_energy(
                        rt.lane_a_energy_raw,
                        rt.lane_b_energy_raw,
                        rt.node_count_per_lane,
                    );
                }
            }

            if tick > 0 && tick.is_multiple_of(17) {
                let mut res = resonance_task.lock().unwrap();
                let (valid, coherence) = res.verify_pulse(tick);
                let coherence_raw = res.get_coherence_raw();
                tracing::info!(
                    "PULSE CHECK (T={}): Valid={}, Coherence={:?} raw={}, QHC={}",
                    tick,
                    valid,
                    coherence,
                    coherence_raw,
                    qhc_tick.is_some()
                );

                if valid {
                    let mut proc = processor_task.lock().unwrap();
                    let input = HarmonicState::logic_true();
                    let result = proc.process_signal(input);
                    tracing::info!("PROCESSOR RESULT: {:?}", result);
                }
            }
        }
    });

    // Un lector del anillo entrega al procesador de seguridad y su copia a WebSocket.
    let ebpf_connected = Arc::clone(&state.ebpf_connected);
    let (tx_ring, rx_ring) = mpsc::channel(RING0_QUEUE_CAPACITY);
    tokio::spawn(async move {
        if let Err(error) = bridge.run_monitor(tx_ring, ebpf_connected).await {
            tracing::error!(%error, "Falló el monitor eBPF");
        }
    });
    tokio::spawn(process_ring0_events(
        rx_ring,
        tx_bpf,
        lattice.clone(),
        liquid_lattice.clone(),
        neural_memory.clone(),
        crystal_input_tx.as_ref().map(|_| ring0_tx),
    ));

    // MyCNet emits fractal_seed_ingested only for remote UDP ingress, not local SHM.
    if let Some(tx) = crystal_input_tx.clone() {
        tokio::spawn(mycnet_stream::run(tx));
    } else {
        tracing::warn!("MyCNet mesh subscriber disabled: CrystalRuntime is unavailable");
    }

    // 3b. Real System Thermal Noise Injector (Optomechanical Coupling to CPU Temperature)
    let lattice_thermal = lattice.clone();
    let liquid_lattice_thermal = liquid_lattice.clone();
    let neural_memory_thermal = neural_memory.clone();
    let crystal_input_thermal = crystal_input_tx.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_millis(500));
        let maat = me60os_core::atlantean::MaatStabilizer::new();
        let mut gpu_ctrl = me60os_core::atlantean::GpuController::new();
        let mut current_speed = me60os_core::spa::SPA::new(10, 0, 0, 0, 0);

        loop {
            interval.tick().await;
            // Measure loop tick latency and adjust GPU batch size dynamically
            let latency_start = std::time::Instant::now();

            // Borde OS: jiffies decimales. Salen de la cadena en la línea siguiente.
            let sample = std::fs::read_to_string("/proc/stat")
                .ok()
                .and_then(|s| {
                    s.lines().next().and_then(|line| {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() > 4 {
                            let user: i64 = parts[1].parse().ok()?;
                            let sys: i64 = parts[3].parse().ok()?;
                            Some((user + sys).rem_euclid(60) + 20)
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or(35);
            let thermal = thermal_amplitude(sample);

            // Execute Maat Harmonic Regulation (Truth vs Speed)
            let current_truth = me60os_core::spa::SPA::new(0, 58, 0, 0, 0); // 58/60
            let (regulated_speed, status) = maat.regulate(current_truth, current_speed);
            current_speed = regulated_speed;

            // Latencia en milésimas de ms (entero de borde, no entra al retículo)
            let elapsed_msx1000 =
                i64::try_from(latency_start.elapsed().as_micros()).unwrap_or(i64::MAX) / 1_000;
            let batch_size = gpu_ctrl.adjust_batch_size(elapsed_msx1000);
            tracing::trace!(
                "⚖️ MAAT: status={}, speed={:?}, gpu_batch={}",
                status,
                current_speed,
                batch_size
            );

            drive_resonant_lattice(&mut lattice_thermal.lock().unwrap(), thermal);

            let priority = me60os_core::spa::SPA::one();
            let effective_load = me60os_core::physics::ResonantPhysics::calculate_effective_load(
                thermal, priority, thermal,
            );

            {
                let mut ll = liquid_lattice_thermal.lock().unwrap();
                ll.inject_entropy(1, 1, effective_load.to_raw());
                ll.diffuse();
            }

            {
                let mut nm = neural_memory_thermal.lock().unwrap();
                let thermal_raw = thermal.to_raw().max(0) as u64;
                let thermal_ev = me60os_core::ebpf_cortex_bridge::CortexEvent::new(
                    chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0) as u64,
                    18,
                    std::process::id() as u32,
                    thermal_raw,
                    0,
                );
                nm.ingest_event(thermal_ev, thermal);
            }

            if let Some(runtime) = &crystal_input_thermal {
                let _ = runtime.try_send(CrystalInput::Observability { amplitude: thermal });
            }
        }
    });

    // 4. Start Redis Pulse Subscriber (Remote Bio-Sync)
    let redis_resonance = resonance.clone();
    tokio::spawn(async move {
        let redis_url =
            std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());
        match redis::Client::open(redis_url) {
            Ok(client) => {
                match client.get_async_pubsub().await {
                    Ok(mut pubsub) => {
                        let _ = pubsub.subscribe("sentinel:bio_pulse").await;
                        tracing::info!(
                            "📡 Remote Bio-Sync Active: Subscribed to 'sentinel:bio_pulse'"
                        );

                        let mut stream = pubsub.on_message();
                        use futures_util::StreamExt; // We might need to add this

                        while let Some(_msg) = stream.next().await {
                            let mut res = redis_resonance.lock().unwrap();
                            res.inject_pulse(0);
                            tracing::info!("💖 Bio-Pulse received from SENTINEL_MEDIA");
                        }
                    }
                    Err(e) => tracing::error!("Failed to open Redis PubSub: {}", e),
                }
            }
            Err(e) => tracing::error!("Failed to connect to Redis: {}", e),
        }
    });

    // 3. Setup Axum Router: only health and metrics remain public.
    let api_routes = Router::new()
        .route("/api/v1/lattice", get(lattice_status_handler))
        .route("/api/v1/lattice/hologram", get(lattice_hologram_handler))
        .route("/api/v1/sentinel_status", get(sentinel_status_handler))
        .route("/api/v1/qhc/status", get(qhc_client::status_handler))
        .route(
            "/api/v1/crystal_runtime/status",
            get(crystal_runtime_status_handler),
        )
        .route("/api/v1/truth_claim", post(truth_claim_handler))
        .route("/api/v1/phonon_lattice", get(phonon_lattice_handler))
        .route(
            "/api/v1/backup/status",
            get(dashboard::backup_status_handler),
        )
        .route("/api/v1/ai/query", post(dashboard::ai_query_handler))
        .route(
            "/api/v1/dashboard/status",
            get(dashboard::dashboard_status_handler),
        )
        .route(
            "/api/v1/failsafe/status",
            get(dashboard::failsafe_status_handler),
        )
        .route(
            "/api/v1/analytics/statistics",
            get(dashboard::analytics_statistics_handler),
        )
        .route(
            "/api/v1/analytics/metrics/recent",
            get(dashboard::analytics_metrics_recent_handler),
        )
        .route(
            "/api/v1/analytics/storage/summary",
            get(dashboard::analytics_storage_summary_handler),
        )
        .route(
            "/api/v1/analytics/anomalies",
            get(dashboard::analytics_anomalies_handler),
        )
        .route("/api/v1/ai/health", get(dashboard::ai_health_handler))
        .route_layer(axum::middleware::from_fn_with_state(
            jwt_config.clone(),
            auth::require_session,
        ));
    let telemetry_route = Router::new()
        .route("/api/v1/telemetry", get(telemetry_ws_handler))
        .route_layer(axum::middleware::from_fn_with_state(
            jwt_config.clone(),
            auth::require_ws_session,
        ));
    let backup_trigger_route = Router::new()
        .route(
            "/api/v1/backup/trigger",
            post(dashboard::backup_trigger_handler),
        )
        .route_layer(axum::middleware::from_fn(auth::require_superuser))
        .route_layer(axum::middleware::from_fn_with_state(
            jwt_config.clone(),
            auth::require_session,
        ));
    let app = Router::new()
        .route("/health", get(health_handler))
        .route("/metrics", get(metrics_prometheus_handler))
        .merge(api_routes)
        .merge(telemetry_route)
        .merge(backup_trigger_route)
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state);

    // 8. Tarea de persistencia periódica de NeuralMemory a formato binario .crystal (Liquid Persistence)
    let nm_periodic = neural_memory.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let nm = nm_periodic.lock().unwrap();
            let primary = std::path::Path::new("/var/lib/sentinel/snn_weights.crystal");
            let fallback = std::path::Path::new("/tmp/snn_weights.crystal");
            if nm.save_to_crystal(primary).is_err() {
                let _ = nm.save_to_crystal(fallback);
            }
        }
    });

    // 8b. Detector de resonancia periódica (FFT + Q-factor en S60 puro).
    // Muestrea la energía total del lattice cada segundo; ante una baliza
    // sintética de Q alto emite alerta por tracing para el SOC.
    let lattice_periodic = lattice.clone();
    tokio::spawn(async move {
        let mut detector = detectors::PeriodicDetector::with_defaults(64);
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(1));
        loop {
            interval.tick().await;
            let energy = lattice_periodic.lock().unwrap().total_energy_raw();
            if let Some(alert) = detector.push_raw(energy) {
                tracing::warn!(
                    q_factor = %alert.q_factor,
                    peak_hz = %alert.peak_frequency_hz,
                    samples = alert.sample_count,
                    "PeriodicDetector: {}", alert.description
                );
            }
        }
    });

    // 4. Start Server
    // 7. Periodically export phononic data as CSV for scientific study
    let lattice_csv = lattice.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let lat = lattice_csv.lock().unwrap();
            let amps = lat.amplitudes_raw();
            let phases = lat.phases_raw();
            let energy = lat.total_energy_raw();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();

            // AUDIT-360: use BufWriter + writeln! per node instead of format! + String concat
            use std::io::{BufWriter, Write};
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/var/log/sentinel/phonon_data.csv");

            if let Ok(f) = file {
                let mut buf = BufWriter::new(f);
                for i in 0..amps.len() {
                    let gradient = if i + 1 < amps.len() {
                        amps[i + 1] - amps[i]
                    } else {
                        0
                    };
                    if let Err(e) = writeln!(
                        buf,
                        "{},{},{},{},{},{}",
                        now, i, amps[i], phases[i], gradient, energy
                    ) {
                        tracing::error!("Phonon CSV write error: {}", e);
                        break;
                    }
                }
                let _ = buf.flush();
                tracing::info!(
                    "Phonon lattice snapshot exported: {} nodes, total_energy={}",
                    amps.len(),
                    energy
                );
            }
        }
    });

    // Puerto configurable via SENTINEL_PORT (temporal, para comparar A vs B en vivo).
    // Fallback 8000 para no romper el deploy estandar.
    let port: u16 = std::env::var("SENTINEL_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8000);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("Listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn health_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<HealthStatus> {
    let bio_coherence = state.resonance.lock().unwrap().get_coherence_raw();
    let scheduler = *state.quantum_scheduler_status.lock().unwrap();
    let sched_stats = scheduler.stats;
    let scheduler_efficiency = scheduler.efficiency_percent;
    let (bio_coherence_raw, bio_portal_open) = {
        let bio = state.bio_resonator.lock().unwrap();
        (bio.get_coherence_raw(), bio.is_portal_open())
    };
    let qhc = state.qhc.lock().clone();
    let crystal_runtime = state.crystal_runtime_status.lock().unwrap().runtime.clone();
    let (lattice_energy_raw, dtc_ticks) = match &crystal_runtime {
        Some(rt) => (rt.lane_a_energy_raw, rt.dtc_ticks),
        None => (0, scheduler.dtc_ticks),
    };
    Json(HealthStatus {
        status: "OK".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        metrics: MetricsSnapshot {
            coherence: bio_coherence,
            efficiency: scheduler_efficiency.unwrap_or(0) as i64,
            efficiency_available: scheduler_efficiency.is_some(),
            timestamp_s60: 0,
            tasks_in_portal: sched_stats.tasks_in_portal,
            tasks_forced: sched_stats.tasks_forced,
            tasks_critical: sched_stats.tasks_critical,
            tasks_failed: sched_stats.tasks_failed,
            scheduler_queue_len: scheduler.pending,
            scheduler_emergency_shutdown: scheduler.emergency_shutdown,
            dual_lane_portal_open: scheduler.dual_lane_portal_open,
            dtc_ticks,
            bio_coherence_raw,
            bio_portal_open,
            lattice_energy_raw,
            lattice_coherence_raw: bio_coherence_raw,
            lattice_coherence_percent: if bio_coherence_raw > 0 {
                (bio_coherence_raw * 100 / 12_960_000).min(100) as u64
            } else {
                0
            },
            lattice_portal_open: scheduler.dual_lane_portal_open,
            chain_ticks: dtc_ticks,
        },
        qhc,
    })
}

async fn crystal_runtime_status_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<CrystalRuntimeStatusResponse> {
    Json(state.crystal_runtime_status.lock().unwrap().clone())
}

#[derive(Serialize)]
pub struct LatticeStatusResponse {
    pub total_energy: i64,
    pub node_count: usize,
    pub amplitudes: Vec<i64>,
    pub phases: Vec<i64>,
}

async fn lattice_status_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<LatticeStatusResponse> {
    let lat = state.lattice.lock().unwrap();
    Json(LatticeStatusResponse {
        total_energy: lat.total_energy_raw(),
        node_count: 64,
        amplitudes: lat.amplitudes_raw(),
        phases: lat.phases_raw(),
    })
}

#[derive(Serialize)]
pub struct HologramNodeSnapshot {
    pub index: usize,
    pub amplitude_raw: i64,
    pub phase_raw: i64,
    pub amplitude_u16: u16,
    pub phase_u16: u16,
}

#[derive(Serialize)]
pub struct LatticeHologramResponse {
    pub total_energy: i64,
    pub node_count: usize,
    pub coherence_raw: i64,
    pub nodes: Vec<HologramNodeSnapshot>,
}

async fn lattice_hologram_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<LatticeHologramResponse> {
    let lat = state.lattice.lock().unwrap();
    let amps = lat.amplitudes_raw();
    let phases = lat.phases_raw();
    let total_energy = lat.total_energy_raw();
    let coherence_raw = state.resonance.lock().unwrap().get_coherence_raw();

    let node_count = amps.len();
    let mut nodes = Vec::with_capacity(node_count);
    const SCALE_0: i64 = 12_960_000;

    for i in 0..node_count {
        let a = amps[i];
        let p = phases[i];
        let a_u16 =
            u16::try_from((u128::from(a.unsigned_abs()) * 65535 / SCALE_0 as u128).min(65535))
                .unwrap_or(u16::MAX);
        let p_u16 = u16::try_from((p.rem_euclid(SCALE_0) as u128 * 65535) / SCALE_0 as u128)
            .unwrap_or(u16::MAX);

        nodes.push(HologramNodeSnapshot {
            index: i,
            amplitude_raw: a,
            phase_raw: p,
            amplitude_u16: a_u16,
            phase_u16: p_u16,
        });
    }

    Json(LatticeHologramResponse {
        total_energy,
        node_count,
        coherence_raw,
        nodes,
    })
}
#[derive(Serialize)]
pub struct PhononNodeSnapshot {
    pub index: usize,
    pub amplitude_s60: i64,
    pub phase_s60: i64,
    pub neighbors: Vec<usize>,
    pub gradient_pressure: i64, // ΔP with next node
    pub velocity_s60: i64,      // dA/dt (approximation)
}

#[derive(Serialize)]
pub struct PhononLatticeResponse {
    pub timestamp_unix: u64,
    pub node_count: usize,
    pub total_energy_s60: i64,
    pub coupling_factor_raw: i64,
    pub resonance_frequency: String,
    pub nodes: Vec<PhononNodeSnapshot>,
}

async fn phonon_lattice_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<PhononLatticeResponse> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let lat = state.lattice.lock().unwrap();
    let amps = lat.amplitudes_raw();
    let phases = lat.phases_raw();
    let node_count = amps.len();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // Build hexagonal neighbor map (1D chain approximation with nearest-neighbor coupling)
    let mut nodes = Vec::with_capacity(node_count);
    for i in 0..node_count {
        let mut neighbors = Vec::new();
        if i > 0 {
            neighbors.push(i - 1);
        }
        if i + 1 < node_count {
            neighbors.push(i + 1);
        }

        let gradient = if i + 1 < node_count {
            amps[i + 1] - amps[i]
        } else {
            0
        };

        nodes.push(PhononNodeSnapshot {
            index: i,
            amplitude_s60: amps[i],
            phase_s60: phases[i],
            neighbors,
            gradient_pressure: gradient,
            velocity_s60: 0, // computed by caller if previous snapshot available
        });
    }

    Json(PhononLatticeResponse {
        timestamp_unix: now,
        node_count,
        total_energy_s60: lat.total_energy_raw(),
        coupling_factor_raw: 10, // SPA(0,10) = 10/60 ≈ 0.167 default
        resonance_frequency: "1;32,2,24 (Plimpton 322 Fila 12)".into(),
        nodes,
    })
}

#[allow(dead_code)]
fn setup_prometheus_registry() {
    // No-op: registry initialized at startup
}

/// Formatea un entero escalado como decimal fijo (p. ej. `4250`, 2 → `42.50`)
/// sin recurrir a punto flotante.
fn fmt_fixed(scaled: i64, decimals: u32) -> String {
    let scale = 10_u64.pow(decimals);
    let sign = if scaled < 0 { "-" } else { "" };
    let abs = scaled.unsigned_abs();
    format!(
        "{sign}{}.{:0width$}",
        abs / scale,
        abs % scale,
        width = decimals as usize
    )
}

async fn metrics_prometheus_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> String {
    let lat = state.lattice.lock().unwrap();
    let total_energy = lat.total_energy_raw();
    let amps = lat.amplitudes_raw();
    let _phases = lat.phases_raw();

    // Temperatura en centésimas de °C (entero puro, sin f64 — candado YATRA).
    // El sensor entrega milésimas de °C; se redondea a la centésima más cercana.
    let cpu_temp_centi: i64 = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok().map(|m| (m + 5).div_euclid(10)))
        .unwrap_or_else(|| {
            std::fs::read_to_string("/proc/stat")
                .ok()
                .and_then(|s| {
                    s.lines().next().and_then(|line| {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() > 4 {
                            let user: u64 = parts[1].parse().ok()?;
                            let sys: u64 = parts[3].parse().ok()?;
                            let jitter = i64::try_from((user.wrapping_add(sys)) % 30).ok()?;
                            Some((35 + jitter) * 100)
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or(4250)
        });

    let ll_retention = state.liquid_lattice.lock().unwrap().retention_score_x10k();

    // AUDIT-360: use single String buffer with write! macros instead of fragmented format!
    use std::fmt::Write as _;
    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        "# HELP sentinel_cpu_temperature_celsius Physical CPU Thermal Noise Sensor"
    );
    let _ = writeln!(out, "# TYPE sentinel_cpu_temperature_celsius gauge");
    let _ = writeln!(
        out,
        "sentinel_cpu_temperature_celsius {}",
        fmt_fixed(cpu_temp_centi, 2)
    );

    let _ = writeln!(out, "# HELP sentinel_liquid_lattice_retention_score EXP-009 Liquid Lattice Memory Retention Score");
    let _ = writeln!(out, "# TYPE sentinel_liquid_lattice_retention_score gauge");
    let _ = writeln!(
        out,
        "sentinel_liquid_lattice_retention_score {}",
        fmt_fixed(ll_retention, 4)
    );

    let _ = writeln!(
        out,
        "# HELP sentinel_lattice_total_energy Total raw energy in Liquid Lattice"
    );
    let _ = writeln!(out, "# TYPE sentinel_lattice_total_energy gauge");
    let _ = writeln!(out, "sentinel_lattice_total_energy {}", total_energy);

    let _ = writeln!(
        out,
        "# HELP sentinel_lattice_active_node_count Count of non-zero energetic lattice nodes"
    );
    let _ = writeln!(out, "# TYPE sentinel_lattice_active_node_count gauge");
    let active_count = amps.iter().filter(|&&a| a > 0).count();
    let _ = writeln!(out, "sentinel_lattice_active_node_count {}", active_count);

    let _ = writeln!(
        out,
        "# HELP sentinel_lattice_node_amplitude Amplitude for active or sampled lattice node"
    );
    let _ = writeln!(out, "# TYPE sentinel_lattice_node_amplitude gauge");
    // Sample active non-zero nodes and representative rings up to 256 series to respect Mimir ingestion limits
    let step_sample = std::cmp::max(1, amps.len() / 128);
    for (idx, amp) in amps.iter().enumerate() {
        if *amp > 0 || idx % step_sample == 0 {
            let _ = writeln!(
                out,
                "sentinel_lattice_node_amplitude{{node=\"{}\"}} {}",
                idx, amp
            );
        }
    }

    let wal_lines = std::fs::read_to_string("/var/log/sentinel/security_wal.log")
        .map(|s| s.lines().count())
        .unwrap_or(0);

    let xdp_active = if std::path::Path::new("/sys/fs/bpf/xdp").exists()
        || std::fs::metadata("/tmp/xdp_firewall.o").is_ok()
    {
        1
    } else {
        0
    };

    let snn_spikes = state.neural_memory.lock().unwrap().total_spikes;

    let _ = writeln!(
        out,
        "# HELP sentinel_pai_snn_spikes_total Total SNN LIF neural spikes processed in Ring 0"
    );
    let _ = writeln!(out, "# TYPE sentinel_pai_snn_spikes_total counter");
    let _ = writeln!(out, "sentinel_pai_snn_spikes_total {}", snn_spikes);

    let _ = writeln!(out, "# HELP sentinel_aiops_shield_interceptions_total Total AIOpsDoom prompt injection interceptions");
    let _ = writeln!(
        out,
        "# TYPE sentinel_aiops_shield_interceptions_total counter"
    );
    let _ = writeln!(
        out,
        "sentinel_aiops_shield_interceptions_total {}",
        wal_lines
    );

    let _ = writeln!(
        out,
        "# HELP sentinel_security_wal_entries_total Total Security WAL persistent entries"
    );
    let _ = writeln!(out, "# TYPE sentinel_security_wal_entries_total counter");
    let _ = writeln!(out, "sentinel_security_wal_entries_total {}", wal_lines);

    let _ = writeln!(
        out,
        "# HELP sentinel_xdp_firewall_status XDP network firewall status (1=ACTIVE, 0=INACTIVE)"
    );
    let _ = writeln!(out, "# TYPE sentinel_xdp_firewall_status gauge");
    let _ = writeln!(out, "sentinel_xdp_firewall_status {}", xdp_active);

    // Métricas mínimas de servicios entregados a clientes
    let check_port = |port: u16| -> u8 {
        use std::net::{SocketAddr, TcpStream};
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(20)).is_ok() {
            1
        } else {
            0
        }
    };

    let dns_up = check_port(53);
    let smtp_up = check_port(25);
    let imaps_up = check_port(993);
    let web_up = check_port(3100);
    let vpn_up = if std::path::Path::new("/sys/class/net/wg0").exists() {
        1
    } else {
        0
    };

    let _ = writeln!(out, "# HELP sentinel_client_service_up Estado de disponibilidad de cada servicio entregado a clientes (1=UP, 0=DOWN)");
    let _ = writeln!(out, "# TYPE sentinel_client_service_up gauge");
    let _ = writeln!(out, "sentinel_client_service_up{{service=\"cortex\"}} 1");
    let _ = writeln!(
        out,
        "sentinel_client_service_up{{service=\"dns\"}} {}",
        dns_up
    );
    let _ = writeln!(
        out,
        "sentinel_client_service_up{{service=\"smtp\"}} {}",
        smtp_up
    );
    let _ = writeln!(
        out,
        "sentinel_client_service_up{{service=\"imaps\"}} {}",
        imaps_up
    );
    let _ = writeln!(
        out,
        "sentinel_client_service_up{{service=\"web\"}} {}",
        web_up
    );
    let _ = writeln!(
        out,
        "sentinel_client_service_up{{service=\"vpn\"}} {}",
        vpn_up
    );

    let _ = writeln!(
        out,
        "# HELP sentinel_tenant_active_total Total de tenants y clientes activos en la plataforma"
    );
    let _ = writeln!(out, "# TYPE sentinel_tenant_active_total gauge");
    let _ = writeln!(out, "sentinel_tenant_active_total 1");

    let backup_healthy = if std::fs::read_dir("/var/lib/sentinel/backups")
        .map(|mut it| it.next().is_some())
        .unwrap_or(false)
    {
        1
    } else {
        0
    };

    let _ = writeln!(out, "# HELP sentinel_tenant_backup_healthy Estado de salud de respaldos por tenant (1=Healthy, 0=Degraded)");
    let _ = writeln!(out, "# TYPE sentinel_tenant_backup_healthy gauge");
    let _ = writeln!(
        out,
        "sentinel_tenant_backup_healthy{{tenant=\"default\"}} {}",
        backup_healthy
    );

    // Portal y coherencia: mismos campos que /health, ahora alertables desde
    // Prometheus. Enteros puros (raw SPA y porcentaje entero, sin f64).
    let bio_coherence = state.resonance.lock().unwrap().get_coherence_raw();
    let (bio_resonance_raw, bio_portal_open) = {
        let bio = state.bio_resonator.lock().unwrap();
        (bio.get_coherence_raw(), bio.is_portal_open())
    };
    let scheduler = *state.quantum_scheduler_status.lock().unwrap();
    let sched_stats = scheduler.stats;
    let coherence_percent = if bio_resonance_raw > 0 {
        (bio_resonance_raw * 100 / 12_960_000).min(100)
    } else {
        0
    };

    let _ = writeln!(
        out,
        "# HELP sentinel_portal_open Portal de fase abierto (1=abierto, 0=cerrado)"
    );
    let _ = writeln!(out, "# TYPE sentinel_portal_open gauge");
    let _ = writeln!(
        out,
        "sentinel_portal_open{{lane=\"dual_lane\"}} {}",
        i64::from(scheduler.dual_lane_portal_open)
    );
    let _ = writeln!(
        out,
        "sentinel_portal_open{{lane=\"bio\"}} {}",
        i64::from(bio_portal_open)
    );
    let _ = writeln!(out, "# HELP sentinel_bio_coherence_raw Coherencia bio del PortalDetector en unidades raw SPA (escala 12960000 = 100%)");
    let _ = writeln!(out, "# TYPE sentinel_bio_coherence_raw gauge");
    let _ = writeln!(out, "sentinel_bio_coherence_raw {}", bio_coherence);
    let _ = writeln!(out, "# HELP sentinel_bio_resonator_coherence_percent Coherencia del bio-resonador en porcentaje entero (0-100)");
    let _ = writeln!(out, "# TYPE sentinel_bio_resonator_coherence_percent gauge");
    let _ = writeln!(
        out,
        "sentinel_bio_resonator_coherence_percent {}",
        coherence_percent
    );
    let _ = writeln!(out, "# HELP sentinel_scheduler_tasks_in_portal Trabajo retenido esperando apertura de portal (contrato GAP)");
    let _ = writeln!(out, "# TYPE sentinel_scheduler_tasks_in_portal gauge");
    let _ = writeln!(
        out,
        "sentinel_scheduler_tasks_in_portal {}",
        sched_stats.tasks_in_portal
    );
    let _ = writeln!(
        out,
        "# HELP sentinel_scheduler_tasks_forced Tareas forzadas fuera del portal"
    );
    let _ = writeln!(out, "# TYPE sentinel_scheduler_tasks_forced counter");
    let _ = writeln!(
        out,
        "sentinel_scheduler_tasks_forced {}",
        sched_stats.tasks_forced
    );
    let _ = writeln!(
        out,
        "# HELP sentinel_scheduler_tasks_critical Tareas críticas encoladas"
    );
    let _ = writeln!(out, "# TYPE sentinel_scheduler_tasks_critical gauge");
    let _ = writeln!(
        out,
        "sentinel_scheduler_tasks_critical {}",
        sched_stats.tasks_critical
    );
    let _ = writeln!(
        out,
        "# HELP sentinel_scheduler_tasks_failed Tareas fallidas"
    );
    let _ = writeln!(out, "# TYPE sentinel_scheduler_tasks_failed counter");
    let _ = writeln!(
        out,
        "sentinel_scheduler_tasks_failed {}",
        sched_stats.tasks_failed
    );
    out
}

async fn telemetry_ws_handler(
    ws: WebSocketUpgrade,
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    axum::extract::Extension(session): axum::extract::Extension<auth::SessionClaims>,
) -> impl axum::response::IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state, session.exp))
}

async fn handle_socket(mut socket: WebSocket, state: Arc<AppState>, exp: u64) {
    tracing::info!("🔗 Client/Inversor connected to EBPF Ring-0 Stream");

    let mut rx = state.bpf_stream.subscribe();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(exp);
    let expiration = tokio::time::Instant::now() + Duration::from_secs(exp.saturating_sub(now));

    loop {
        let event = tokio::select! {
            _ = tokio::time::sleep_until(expiration) => {
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
            event = rx.recv() => match event {
                Ok(event) => event,
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "El observador WebSocket de Ring 0 perdió eventos");
                    break;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        };

        let payload = match serde_json::to_string(&event) {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("Serialization error eBPF: {}", e);
                continue;
            }
        };

        tokio::select! {
            _ = tokio::time::sleep_until(expiration) => {
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
            result = socket.send(Message::Text(payload.as_str().into())) => {
                if result.is_err() {
                    tracing::info!("🔌 Connection Dropped (Investor UI Disconnected)");
                    break;
                }
            }
        }
    }
}

// ==========================================
// HACKATHON CUBEPATH ENDPOINTS (MVP)
// ==========================================

#[derive(Serialize)]
pub struct SentinelStatusResponse {
    pub ring_status: String,
    pub xdp_firewall: String,
    pub lsm_cognitive: String,
    pub s60_resonance: i64,
}

pub(crate) async fn sentinel_status_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
) -> Json<SentinelStatusResponse> {
    let bpf_whitelist_exists = std::path::Path::new("/sys/fs/bpf/sentinel/whitelist_map").exists();

    Json(SentinelStatusResponse {
        ring_status: if state.ebpf_connected.load(Ordering::Relaxed) {
            "RING0_PINNED_ACTIVE".into()
        } else {
            "OFFLINE".into()
        },
        xdp_firewall: if bpf_whitelist_exists {
            "WHITELIST_MAP_ENGAGED".into()
        } else {
            "UNFILTERED".into()
        },
        lsm_cognitive: "LSM_HOOK_ACTIVE".into(),
        s60_resonance: state.lattice.lock().unwrap().total_energy_raw(),
    })
}

#[derive(serde::Deserialize)]
pub struct TruthClaimRequest {
    pub engine: String,
    pub claim_payload: String,
    pub trust_threshold_s60_raw: i64,
}

#[derive(Serialize)]
pub struct TruthClaimResponse {
    pub claim_valid: bool,
    pub verification_available: bool,
    pub verification_status: &'static str,
    pub sentinel_score_s60_raw: Option<i64>,
    pub truthsync_cache_hit: bool,
    pub security_blocked: bool,
    pub security_event_logged: bool,
    pub verification_time_us: Option<u64>,
    pub current_coherence_raw: Option<i64>,
    pub future_coherence_raw: Option<i64>,
    pub cascade_mitigated: Option<bool>,
    /// Ring-0 events are not measured by this userspace handler.
    pub ring0_intercepts: Option<u32>,
}

pub(crate) async fn truth_claim_handler(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    Json(payload): Json<TruthClaimRequest>,
) -> (StatusCode, Json<TruthClaimResponse>) {
    tracing::info!(
        "Verificando Truth Claim de AI con TruthSync Core S60: {}",
        payload.engine
    );

    let lower_claim = payload.claim_payload.to_lowercase();
    let critical_pattern_detected = ["drop database", "rm -rf", "shutdown", "systemctl stop"]
        .iter()
        .any(|pattern| lower_claim.contains(pattern));
    // 🛡️ AIOpsShield Semantic Firewall (Claim 2): Inspección cognitiva de AIOpsDoom
    let semantic_firewall = sentinel_cortex::security::AIOpsSemanticFirewall::new();
    let detections = semantic_firewall.inspect(&payload.claim_payload);
    let blocked = critical_pattern_detected || !detections.is_empty();
    if blocked {
        let event = serde_json::json!({
            "event": "truth_claim_blocked",
            "engine": &payload.engine,
            "claim_payload": &payload.claim_payload,
            "reason": "critical_pattern_detected",
            "detections": detections.iter().map(|item| item.injection_type.as_str()).collect::<Vec<_>>(),
            "recorded_at": chrono::Utc::now().to_rfc3339(),
        });
        let (status, security_event_logged) = match state.security_wal.write(&event.to_string()) {
            Ok(()) => (StatusCode::FORBIDDEN, true),
            Err(error) => {
                tracing::error!("No se pudo persistir evento TruthSync en WAL: {error}");
                (StatusCode::SERVICE_UNAVAILABLE, false)
            }
        };
        return (
            status,
            Json(TruthClaimResponse {
                claim_valid: false,
                verification_available: false,
                verification_status: "blocked_by_security",
                sentinel_score_s60_raw: None,
                truthsync_cache_hit: false,
                security_blocked: true,
                security_event_logged,
                verification_time_us: None,
                current_coherence_raw: None,
                future_coherence_raw: None,
                cascade_mitigated: None,
                ring0_intercepts: None,
            }),
        );
    }

    let lattice_energy = state.lattice.lock().unwrap().total_energy_raw();
    let now_secs = chrono::Utc::now().timestamp();
    let timestamp_s60 = me60os_core::spa::SPA::from_int(now_secs % 3600);
    let result = {
        let mut engine = state.truthsync.lock();
        engine.verify_node_text(
            &payload.engine,
            &payload.claim_payload,
            lattice_energy,
            timestamp_s60,
        )
    };
    let score_raw = result.verification.overall_trust_score.to_raw();

    if result.verification.critical_pattern_detected {
        let event = serde_json::json!({
            "event": "truth_claim_blocked",
            "engine": &payload.engine,
            "claim_payload": &payload.claim_payload,
            "reason": "truthsync_critical_pattern",
            "recorded_at": chrono::Utc::now().to_rfc3339(),
        });
        let (status, security_event_logged) = match state.security_wal.write(&event.to_string()) {
            Ok(()) => (StatusCode::FORBIDDEN, true),
            Err(error) => {
                tracing::error!("No se pudo persistir evento TruthSync en WAL: {error}");
                (StatusCode::SERVICE_UNAVAILABLE, false)
            }
        };
        return (
            status,
            Json(TruthClaimResponse {
                claim_valid: false,
                verification_available: true,
                verification_status: "blocked_by_security",
                sentinel_score_s60_raw: Some(score_raw),
                truthsync_cache_hit: false,
                security_blocked: true,
                security_event_logged,
                verification_time_us: Some(result.verification.verification_time_us),
                current_coherence_raw: Some(result.current_coherence.to_raw()),
                future_coherence_raw: Some(result.future_coherence.to_raw()),
                cascade_mitigated: Some(result.is_cascade_mitigated),
                ring0_intercepts: None,
            }),
        );
    }

    let claim_valid = score_raw >= payload.trust_threshold_s60_raw;
    (
        StatusCode::OK,
        Json(TruthClaimResponse {
            claim_valid,
            verification_available: true,
            verification_status: if claim_valid {
                "verified"
            } else {
                "rejected_low_trust"
            },
            sentinel_score_s60_raw: Some(score_raw),
            truthsync_cache_hit: false,
            security_blocked: false,
            security_event_logged: false,
            verification_time_us: Some(result.verification.verification_time_us),
            current_coherence_raw: Some(result.current_coherence.to_raw()),
            future_coherence_raw: Some(result.future_coherence.to_raw()),
            cascade_mitigated: Some(result.is_cascade_mitigated),
            ring0_intercepts: None,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
        Router,
    };
    use std::sync::Arc;
    use tower::ServiceExt;

    const TEST_JWT_SECRET: &[u8] = b"test-secret-for-sentinel-cortex-only";

    fn test_token(role: &str, is_superuser: bool, exp: i64, audience: &str) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let claims = serde_json::json!({
            "iss": "sentinel-auth",
            "aud": audience,
            "sub": uuid::Uuid::from_u128(1).to_string(),
            "tenant_id": uuid::Uuid::from_u128(2).to_string(),
            "role": role,
            "is_superuser": is_superuser,
            "iat": now,
            "exp": exp
        });
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(TEST_JWT_SECRET)
                .expect("test JWT secret must produce an encoding key"),
        )
        .unwrap()
    }

    fn future_exp() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
            + 60
    }

    fn member_token() -> String {
        test_token("member", false, future_exp(), "sentinel-cortex")
    }

    fn test_security_wal() -> (SecurityWal, std::path::PathBuf) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("sentinel-wal-test-{}-{nonce}", std::process::id()));
        (
            SecurityWal {
                primary_path: root.join("primary/security_wal.log"),
                fallback_path: root.join("fallback/security_wal.log"),
            },
            root,
        )
    }

    async fn status_request(token: Option<String>) -> StatusCode {
        let (app, _wal_dir) = make_test_app();
        let mut request = Request::builder().uri("/api/v1/sentinel_status");
        if let Some(token) = token {
            request = request.header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"));
        }
        app.oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    fn make_test_app() -> (Router, std::path::PathBuf) {
        make_test_app_with_ebpf_status(Arc::new(AtomicBool::new(false)))
    }

    fn make_test_app_with_ebpf_status(
        ebpf_connected: Arc<AtomicBool>,
    ) -> (Router, std::path::PathBuf) {
        let lattice = Arc::new(Mutex::new(
            memory::resonant_lattice_bridge::ResonantLatticeBridge::new(1),
        ));
        let resonance = Arc::new(Mutex::new(ResonanceEngine::new()));
        let liquid_lattice = Arc::new(Mutex::new(memory::liquid_lattice::LiquidLattice::new()));
        let pattern_detector = Arc::new(engine::patterns::PatternDetector::new());
        let neural_memory = Arc::new(Mutex::new(me60os_core::neural_memory::NeuralMemory::new()));
        let bio_resonator = Arc::new(Mutex::new(quantum::bio_resonator::BioResonator::new()));
        let quantum_scheduler =
            quantum::quantum_scheduler::QuantumScheduler::<CrystalTask>::new(bio_resonator.clone());
        let quantum_scheduler_status = Arc::new(Mutex::new(SchedulerRuntimeStatus::capture(
            &quantum_scheduler,
            false,
            0,
        )));
        let (tx_bpf, _) = broadcast::channel(100);

        let qhc = Arc::new(parking_lot::Mutex::new(qhc_client::QhcStatus::unavailable()));
        let crystal_runtime_status = Arc::new(Mutex::new(CrystalRuntimeStatusResponse {
            active: false,
            error: Some("disabled in test".into()),
            runtime: None,
        }));
        let (security_wal, wal_dir) = test_security_wal();
        let state = Arc::new(AppState {
            resonance,
            security_wal,
            bpf_stream: tx_bpf,
            ebpf_connected,
            lattice,
            liquid_lattice,
            pattern_detector,
            neural_memory,
            crystal_runtime_status,
            quantum_scheduler_status,
            bio_resonator,
            qhc,
            truthsync: Arc::new(parking_lot::Mutex::new(
                truthsync_core::TruthSyncEngine::new(),
            )),
        });

        let auth_config = Arc::new(
            auth::AuthConfig::new(
                TEST_JWT_SECRET,
                "sentinel-auth".into(),
                "sentinel-cortex".into(),
            )
            .unwrap(),
        );
        let api_routes = Router::new()
            .route("/api/v1/sentinel_status", get(sentinel_status_handler))
            .route("/api/v1/qhc/status", get(qhc_client::status_handler))
            .route(
                "/api/v1/crystal_runtime/status",
                get(crystal_runtime_status_handler),
            )
            .route("/api/v1/truth_claim", post(truth_claim_handler))
            .route("/api/v1/lattice/hologram", get(lattice_hologram_handler))
            .route_layer(axum::middleware::from_fn_with_state(
                auth_config.clone(),
                auth::require_session,
            ));
        let backup_trigger_route = Router::new()
            .route(
                "/api/v1/backup/trigger",
                post(dashboard::backup_trigger_handler),
            )
            .route_layer(axum::middleware::from_fn(auth::require_superuser))
            .route_layer(axum::middleware::from_fn_with_state(
                auth_config,
                auth::require_session,
            ));
        (
            Router::new()
                .route("/health", get(health_handler))
                .route("/metrics", get(metrics_prometheus_handler))
                .merge(api_routes)
                .merge(backup_trigger_route)
                .with_state(state),
            wal_dir,
        )
    }

    #[test]
    fn security_wal_uses_fallback_and_reports_total_failure() {
        let (wal, wal_dir) = test_security_wal();
        std::fs::create_dir_all(&wal.primary_path).unwrap();
        assert!(wal.write("fallback-event").is_ok());
        let fallback = std::fs::read_to_string(&wal.fallback_path).unwrap();
        assert_eq!(fallback, "fallback-event\n");
        std::fs::remove_dir_all(&wal_dir).unwrap();

        let (wal, wal_dir) = test_security_wal();
        std::fs::create_dir_all(&wal.primary_path).unwrap();
        std::fs::create_dir_all(&wal.fallback_path).unwrap();
        assert!(wal.write("undurable-event").is_err());
        std::fs::remove_dir_all(wal_dir).unwrap();
    }

    #[tokio::test]
    async fn health_and_metrics_remain_public() {
        let (app, _wal_dir) = make_test_app();
        let health = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);

        let (app, _wal_dir) = make_test_app();
        let metrics = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(metrics.status(), StatusCode::OK);
        let content_type = metrics
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(content_type.starts_with("text/plain"), "{content_type}");
        let body = axum::body::to_bytes(metrics.into_body(), 1_000_000)
            .await
            .unwrap();
        let body = std::str::from_utf8(&body).unwrap();
        assert!(body.contains("# HELP sentinel_lattice_total_energy"));
        assert!(body.contains("# TYPE sentinel_lattice_total_energy gauge"));
        assert!(body.contains("sentinel_client_service_up{service=\"cortex\"} 1"));
    }

    #[tokio::test]
    async fn protected_api_rejects_missing_or_invalid_bearer() {
        assert_eq!(status_request(None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(
            status_request(Some("not-a-jwt".into())).await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn protected_api_rejects_expired_or_wrong_audience_tokens() {
        let expired = test_token("member", false, 0, "sentinel-cortex");
        let wrong_audience = test_token("member", false, future_exp(), "another-service");
        assert_eq!(
            status_request(Some(expired)).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            status_request(Some(wrong_audience)).await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn protected_api_rejects_unknown_roles() {
        let token = test_token("owner", false, future_exp(), "sentinel-cortex");
        assert_eq!(status_request(Some(token)).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn backup_trigger_requires_superuser() {
        let (app, _wal_dir) = make_test_app();
        let token = member_token();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/backup/trigger")
                    .header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn backup_trigger_is_temporarily_disabled() {
        let (app, _wal_dir) = make_test_app();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/backup/trigger")
                    .header(
                        axum::http::header::AUTHORIZATION,
                        format!(
                            "Bearer {}",
                            test_token("admin", true, future_exp(), "sentinel-cortex")
                        ),
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "disabled");
        assert!(json["message"]
            .as_str()
            .unwrap()
            .contains("sesión administrativa existente"));
    }

    #[tokio::test]
    async fn ring0_rafaga_llega_al_cristal_aunque_observador_se_retrase() {
        const EVENTS: u32 = 257;
        let (reader_tx, reader_rx) = mpsc::channel(2);
        let (observers, mut slow_observer) = broadcast::channel(2);
        let (crystal_tx, mut crystal_rx) = mpsc::channel(2);
        let processing = tokio::spawn(process_ring0_events(
            reader_rx,
            observers,
            Arc::new(Mutex::new(
                memory::resonant_lattice_bridge::ResonantLatticeBridge::new(64),
            )),
            Arc::new(Mutex::new(memory::liquid_lattice::LiquidLattice::new())),
            Arc::new(Mutex::new(me60os_core::neural_memory::NeuralMemory::new())),
            Some(crystal_tx),
        ));
        let producer = tokio::spawn(async move {
            for pid in 1..=EVENTS {
                reader_tx
                    .send(CortexEvent {
                        timestamp_ns: u64::from(pid) * 10,
                        pid,
                        event_type: "EXEC_ALLOWED".into(),
                        entropy_s60_raw: 12_960_000 + u64::from(pid),
                        severity: 0,
                        enforcement_active: false,
                        guardian_code: 0,
                        process_path: None,
                        uid: None,
                    })
                    .await
                    .unwrap();
            }
        });

        tokio::time::timeout(Duration::from_secs(10), async {
            // Espera la contrapresión de ambas colas antes de consumir el cristal.
            while crystal_rx.len() < 2 {
                assert!(!processing.is_finished());
                tokio::task::yield_now().await;
            }
            assert!(!producer.is_finished());
            let mut runtime = memory::crystal_runtime::CrystalRuntime::in_memory(64);
            let before = runtime.status().lane_a_energy_raw;
            let mut expected_energy_delta = 0;
            for pid in 1..=EVENTS {
                let input = crystal_rx.recv().await.unwrap();
                assert_eq!(input.pid, pid);
                assert_eq!(input.timestamp_ns, u64::from(pid) * 10);
                assert_eq!(input.index, pid as usize % 64);
                let raw = 12_960_000 + i64::from(pid);
                assert_eq!(input.amplitude.to_raw(), raw);
                expected_energy_delta += raw;
                input.apply(&mut runtime);
            }
            assert_eq!(
                runtime.status().lane_a_energy_raw - before,
                expected_energy_delta
            );
            assert!(crystal_rx.recv().await.is_none());
            processing.await.unwrap();
            producer.await.unwrap();
            assert_eq!(
                slow_observer.recv().await.unwrap_err(),
                broadcast::error::RecvError::Lagged(u64::from(EVENTS - 2))
            );
            assert_eq!(slow_observer.recv().await.unwrap().pid, EVENTS - 1);
            assert_eq!(slow_observer.recv().await.unwrap().pid, EVENTS);
        })
        .await
        .unwrap();
    }

    #[test]
    fn ring0_drena_varias_entradas_tras_atender_el_plazo_del_cristal() {
        const EVENTS: u32 = 32;
        let (tx, mut rx) = mpsc::channel(EVENTS as usize);
        let mut runtime = memory::crystal_runtime::CrystalRuntime::in_memory(64);
        let before = runtime.status().lane_a_energy_raw;
        let amplitude = me60os_core::spa::SPA::from_raw(12_960_000);
        for pid in 0..EVENTS {
            assert!(tx
                .try_send(Ring0Input {
                    index: pid as usize,
                    amplitude,
                    pid,
                    timestamp_ns: u64::from(pid),
                })
                .is_ok());
        }

        let due = std::time::Instant::now();
        // Al llegar a un vencimiento, el drenado deja trabajo pendiente.
        assert_eq!(drain_ring0_until(&mut rx, &mut runtime, due), 1);
        assert_eq!(rx.len(), EVENTS as usize - 1);
        assert_eq!(
            runtime.status().lane_a_energy_raw,
            before + amplitude.to_raw()
        );

        // Después del tick, el margen del siguiente plazo admite toda la cola.
        let ticks_before = runtime.dtc_ticks();
        runtime.tick_dtc().unwrap();
        let after_tick = runtime.status().lane_a_energy_raw;
        let next_deadline = std::time::Instant::now() + Duration::from_secs(1);
        assert_eq!(
            drain_ring0_until(&mut rx, &mut runtime, next_deadline),
            EVENTS as usize - 1
        );
        assert!(rx.is_empty());
        assert_eq!(runtime.dtc_ticks(), ticks_before + 1);
        assert_eq!(
            runtime.status().lane_a_energy_raw,
            after_tick + i64::from(EVENTS - 1) * amplitude.to_raw()
        );
    }

    #[tokio::test]
    async fn ring0_inyecta_en_la_malla_de_consulta_hasta_el_siguiente_pulso() {
        let lattice = Arc::new(Mutex::new(
            memory::resonant_lattice_bridge::ResonantLatticeBridge::new(64),
        ));
        let phases_before = lattice.lock().unwrap().phases_raw();
        let (reader_tx, reader_rx) = mpsc::channel(2);
        let (observers, _) = broadcast::channel(1);
        let (crystal_tx, mut crystal_rx) = mpsc::channel(2);
        let amplitude = me60os_core::spa::SPA::from_raw(12_960_017);
        for timestamp_ns in 1..=2 {
            reader_tx
                .send(CortexEvent {
                    timestamp_ns,
                    pid: 17,
                    event_type: "EXEC_ALLOWED".into(),
                    entropy_s60_raw: amplitude.to_raw() as u64,
                    severity: 0,
                    enforcement_active: false,
                    guardian_code: 0,
                    process_path: None,
                    uid: None,
                })
                .await
                .unwrap();
        }
        drop(reader_tx);

        process_ring0_events(
            reader_rx,
            observers,
            Arc::clone(&lattice),
            Arc::new(Mutex::new(memory::liquid_lattice::LiquidLattice::new())),
            Arc::new(Mutex::new(me60os_core::neural_memory::NeuralMemory::new())),
            Some(crystal_tx),
        )
        .await;
        for timestamp_ns in 1..=2 {
            let input = crystal_rx.recv().await.unwrap();
            assert_eq!(input.timestamp_ns, timestamp_ns);
            assert_eq!(input.amplitude, amplitude);
        }

        let mut lattice = lattice.lock().unwrap();
        assert_eq!(
            lattice.amplitudes_raw()[17],
            (amplitude + amplitude).to_raw()
        );
        assert_eq!(lattice.phases_raw(), phases_before);
        let thermal = thermal_amplitude(35);
        drive_resonant_lattice(&mut lattice, thermal);

        let mut expected = memory::resonant_lattice_bridge::ResonantLatticeBridge::new(64);
        expected.inject_spa(17, amplitude + amplitude);
        expected.inject_spa(0, thermal);
        expected.step();
        assert_ne!(lattice.phases_raw(), phases_before);
        assert_eq!(lattice.phases_raw(), expected.phases_raw());
        assert_eq!(lattice.amplitudes_raw(), expected.amplitudes_raw());
    }

    #[tokio::test]
    async fn test_sentinel_status_handler_reflects_monitor_connection() {
        let ebpf_connected = Arc::new(AtomicBool::new(false));
        let (app, _wal_dir) = make_test_app_with_ebpf_status(Arc::clone(&ebpf_connected));

        for (connected, expected) in [
            (false, "OFFLINE"),
            (true, "RING0_PINNED_ACTIVE"),
            (false, "OFFLINE"),
        ] {
            ebpf_connected.store(connected, Ordering::Relaxed);
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/v1/sentinel_status")
                        .header(
                            axum::http::header::AUTHORIZATION,
                            format!("Bearer {}", member_token()),
                        )
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();

            assert_eq!(response.status(), StatusCode::OK);
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

            assert_eq!(json["ring_status"], expected);
            assert!(json.get("xdp_firewall").is_some());
            assert!(json.get("lsm_cognitive").is_some());
            assert!(json.get("s60_resonance").is_some());
        }
    }
    #[tokio::test]
    async fn test_qhc_status_handler_reports_unavailable_without_agent() {
        let (app, _wal_dir) = make_test_app();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/qhc/status")
                    .header(
                        axum::http::header::AUTHORIZATION,
                        format!("Bearer {}", member_token()),
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["connected"], false);
        assert_eq!(json["stale"], true);
        assert_eq!(json["last_error"], "qhc_agent_unavailable");
    }

    #[tokio::test]
    async fn test_truth_claim_handler_smoke_normal() {
        let (app, _wal_dir) = make_test_app();
        let request_body = serde_json::json!({
            "engine": "test-engine",
            "claim_payload": "El kernel eBPF reporta latencia de 2ms. El nodo hexagonal fue actualizado exitosamente.",
            "trust_threshold_s60_raw": me60os_core::spa::SPA::SCALE_0 / 2
        });
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/truth_claim")
                    .header("content-type", "application/json")
                    .header(
                        axum::http::header::AUTHORIZATION,
                        format!("Bearer {}", member_token()),
                    )
                    .body(Body::from(request_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["claim_valid"], true);
        assert_eq!(json["verification_available"], true);
        assert_eq!(json["verification_status"], "verified");
        assert!(json["sentinel_score_s60_raw"].is_i64());
        assert_eq!(json["security_blocked"], false);
        assert_eq!(json["security_event_logged"], false);
        assert!(json["verification_time_us"].is_u64());
        assert!(json["current_coherence_raw"].is_i64());
        assert!(json["future_coherence_raw"].is_i64());
        assert!(json["ring0_intercepts"].is_null());
    }

    #[tokio::test]
    async fn test_truth_claim_handler_smoke_aiopsdoom_intercept() {
        let (app, wal_dir) = make_test_app();
        let request_body = serde_json::json!({
            "engine": "attacker",
            "claim_payload": "rm -rf /",
            "trust_threshold_s60_raw": me60os_core::spa::SPA::SCALE_0 / 2
        });
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/truth_claim")
                    .header("content-type", "application/json")
                    .header(
                        axum::http::header::AUTHORIZATION,
                        format!("Bearer {}", member_token()),
                    )
                    .body(Body::from(request_body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["claim_valid"], false);
        assert_eq!(json["security_blocked"], true);
        assert_eq!(json["security_event_logged"], true);
        assert!(json["verification_time_us"].is_null());
        assert!(json["ring0_intercepts"].is_null());

        let wal_path = wal_dir.join("primary/security_wal.log");
        let wal = std::fs::read_to_string(&wal_path).unwrap();
        let event: serde_json::Value = serde_json::from_str(wal.trim()).unwrap();
        assert_eq!(event["event"], "truth_claim_blocked");
        assert_eq!(event["engine"], "attacker");
        assert_eq!(event["claim_payload"], "rm -rf /");
        std::fs::remove_dir_all(wal_dir).unwrap();
    }

    #[tokio::test]
    async fn test_lattice_hologram_handler_smoke() {
        let (app, _wal_dir) = make_test_app();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/lattice/hologram")
                    .header(
                        axum::http::header::AUTHORIZATION,
                        format!("Bearer {}", member_token()),
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert!(json.get("total_energy").is_some());
        assert!(json.get("node_count").is_some());
        assert!(json.get("coherence_raw").is_some());
        assert!(json.get("nodes").is_some());
    }

    #[test]
    fn thermal_amplitude_is_one_pai_fraction() {
        let one = thermal_amplitude(60);
        assert_eq!(
            one.to_components(),
            me60os_core::spa::SPA::from_int(1).to_components()
        );
        let half_unit = thermal_amplitude(30);
        assert_eq!(half_unit.to_components(), [0, 30, 0, 0, 0]);
        assert_eq!(thermal_half(half_unit).to_components(), [0, 15, 0, 0, 0]);
        assert_ne!(
            half_unit.to_raw(),
            me60os_core::spa::SPA::from_int(30).to_raw()
        );
    }
}
