// Autor: Jaime Novoa Sepulveda — Todos los derechos reservados.
// Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
// Colaboración abierta con atribución. Uso comercial PROHIBIDO sin autorización.
//! # 🕸️ RESONANT LATTICE - Network of Coupled Crystals 🕸️
//!
//! Pure Rust implementation of the Resonant Lattice.
//! Migrated from quantum/resonant_matrix.py with zero functionality loss.
//!
//! Enables energy (data) transfer through sympathetic vibration between nodes.

use crate::isochronous_oscillator::IsochronousOscillator;
use crate::shm_bridge::PySharedBuffer;
use crate::spa::SPA;
#[cfg(feature = "extension-module")]
use pyo3::prelude::*;
use serde::{Deserialize, Serialize};

use std::collections::HashMap;

/// Resonant Lattice: Network of coupled crystals.
/// Implements the Liquid Lattice quantum matrix architecture.
#[cfg_attr(feature = "extension-module", pyclass)]
#[derive(Serialize, Deserialize)]
pub struct ResonantMatrix {
    /// Array of crystal nodes
    pub crystals: Vec<IsochronousOscillator>,

    /// Context Buffer mapping a node index to its context payload
    pub context_data: HashMap<usize, String>,

    /// Coupling Factor: strength of connection between nodes
    /// SPA(0, 10) = 10/60 ≈ 0.167
    pub coupling_factor: SPA,
    /// Time step for evolution
    pub dt: SPA,

    /// Reusable transfer buffer (hoisted out of step() to avoid per-tick alloc)
    transfers_buf: Vec<SPA>,
}

impl ResonantMatrix {
    /// Creates a new lattice with the specified number of nodes.
    pub fn new(size: usize) -> Self {
        let crystals = (0..size)
            .map(|i| IsochronousOscillator::new(&format!("Node-{}", i)))
            .collect();

        Self {
            crystals,
            context_data: HashMap::new(),
            coupling_factor: SPA::new(0, 10, 0, 0, 0), // 10/60
            dt: SPA::new(0, 0, 1, 0, 0),               // 1 second step
            transfers_buf: vec![SPA::zero(); size],
        }
    }

    /// Creates a lattice with custom coupling factor.
    pub fn with_coupling(size: usize, coupling: SPA) -> Self {
        let crystals = (0..size)
            .map(|i| IsochronousOscillator::new(&format!("Node-{}", i)))
            .collect();

        Self {
            crystals,
            context_data: HashMap::new(),
            coupling_factor: coupling,
            dt: SPA::new(0, 0, 1, 0, 0),
            transfers_buf: vec![SPA::zero(); size],
        }
    }

    /// Returns the number of nodes in the lattice.
    pub fn size(&self) -> usize {
        self.crystals.len()
    }

    /// Modo superconductor (P1.6, auditoría 2026-08-23): pone `damping_factor`
    /// en cero en todos los cristales para que las lanes de MEMORIA no sangren
    /// amplitud por cada `step()` (~33%/día a cadencia 500ms con registro 0;0;30).
    /// Opt-in via env `SENTINEL_SUPERCONDUCTOR=1`; el lattice ambiente del bin
    /// standalone permanece disipativo (regla brain #4).
    pub fn set_superconductor(&mut self) {
        for c in self.crystals.iter_mut() {
            c.damping_factor = SPA::zero();
        }
    }

    /// Indica si el lattice está en modo superconductor (damping = 0 global).
    pub fn is_superconductor(&self) -> bool {
        self.crystals.iter().all(|c| c.damping_factor.to_raw() == 0)
    }

    /// Executes one time step on the entire network.
    /// Calculates energy transfer between adjacent nodes.
    pub fn step(&mut self) {
        let size = self.crystals.len();
        if size < 2 {
            return;
        }

        // 1. Reuse transfer buffer (hoisted out of step() to avoid per-tick alloc)
        self.transfers_buf.clear();
        self.transfers_buf.resize(size, SPA::zero());
        let transfers: &mut [SPA] = &mut self.transfers_buf;

        // 2D Hexagonal Ring Radius Approximation
        // integer ceil(sqrt(size)) sin float: binary search en [1, size]
        let side = {
            let mut lo = 1usize;
            let mut hi = size;
            while lo < hi {
                let mid = (lo + hi) >> 1;
                if mid * mid >= size {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            lo
        };

        for i in 0..size {
            let amp_i = self.crystals[i].get_amplitude();

            // Nearest Neighbors in Hexagonal 2D Grid Topology
            // Array en stack (sin alloc por nodo): misma visitación, mismo orden.
            let mut neighbor_indices = [0_usize; 6];
            let mut neighbor_count = 0_usize;
            if i >= side {
                neighbor_indices[neighbor_count] = i - side;
                neighbor_count += 1;
            } // North
            if i + side < size {
                neighbor_indices[neighbor_count] = i + side;
                neighbor_count += 1;
            } // South
            if i % side > 0 {
                neighbor_indices[neighbor_count] = i - 1;
                neighbor_count += 1;
            } // West
            if (i + 1) % side != 0 && i + 1 < size {
                neighbor_indices[neighbor_count] = i + 1;
                neighbor_count += 1;
            } // East
            if i >= side && (i + 1) % side != 0 {
                neighbor_indices[neighbor_count] = i - side + 1;
                neighbor_count += 1;
            } // North-East
            if i + side < size && i % side > 0 {
                neighbor_indices[neighbor_count] = i + side - 1;
                neighbor_count += 1;
            } // South-West

            for &n_idx in &neighbor_indices[..neighbor_count] {
                let amp_neighbor = self.crystals[n_idx].get_amplitude();
                let diff = amp_i - amp_neighbor;
                if diff.to_raw() > 0 {
                    let flow = (diff * self.coupling_factor) / SPA::new(6, 0, 0, 0, 0); // Normalized by 6 hexagonal neighbors
                    transfers[i] = transfers[i] - flow;
                    transfers[n_idx] = transfers[n_idx] + flow;
                }
            }
        }

        // 2. Apply transfers and oscillate
        for (i, transfer) in transfers.iter().enumerate().take(size) {
            self.crystals[i].amplitude = self.crystals[i].amplitude + *transfer;
            self.crystals[i].oscillate(self.dt);
        }
    }

    /// Injects pressure at a specific node index.
    pub fn inject(&mut self, index: usize, pressure: i64) {
        if index < self.crystals.len() {
            self.crystals[index].transduce_pulse(pressure);
        }
    }

    /// Convierte un dato binario (0..denominator-1) a amplitud armónica EXACTA
    /// vía PAI-60 (tabla recíproca base-60) y la inyecta en el nodo.
    ///
    /// Esto es el "conversor binario -> amplitud" que faltaba enchufar: en lugar
    /// de meter `i64` crudo como presión (inject), deriva la amplitud como
    /// `pai60_divide(SPA::from_raw(value), denominator)` -> razón recíproca exacta
    /// en escala 60^4, sin contaminación float.
    ///
    /// Si el denominador no es regular (no está en la tabla PAI-60), cae back al
    /// inject crudo para no perder el pulso.
    pub fn inject_pai(&mut self, index: usize, value: i64, denominator: u32) {
        if index >= self.crystals.len() {
            return;
        }
        let numer = SPA::from_int(value);
        let amp = match crate::pai60_lib::pai60_divide(numer, denominator) {
            Some(a) => a,
            None => {
                if denominator > 0 {
                    let raw = (value as i128 * SPA::SCALE_0 as i128) / (denominator as i128);
                    SPA::from_raw(i64::try_from(raw).expect("amplitud PAI fuera de rango"))
                } else {
                    SPA::from_int(value)
                }
            }
        };
        // Suma la amplitud SPA ya calculada directo al oscilador.
        // NO usar transduce_pulse(amp.to_raw()): ese metodo espera un entero y
        // lo re-escala por SCALE_0 (doble escala -> 8.4e13 en vez de 1/2).
        self.crystals[index].amplitude = self.crystals[index].amplitude + amp;
    }

    /// Adds an SPA amplitude directly to a node's amplitude without re-scaling.
    /// Use this when you already have an SPA value (not an integer pressure).
    /// Mirrors the internal pattern from `inject_pai` line 153.
    pub fn inject_spa(&mut self, index: usize, amp: SPA) {
        if index < self.crystals.len() {
            self.crystals[index].amplitude = self.crystals[index].amplitude + amp;
        }
    }
    /// Inyección dual-channel EXP-012: amplitud (PAI) + fase (grados 0-359).
    /// Canal A: `inject_pai` existente. Canal B: shift de fase proporcional.
    /// Reutiliza la maquinaria, no duplica: la fase entra por `apply_phase_shift`
    /// localizada al nodo (no global como el QHC).
    pub fn inject_dual(&mut self, index: usize, value: i64, denominator: u32, phase_deg: i64) {
        if index >= self.crystals.len() {
            return;
        }
        self.inject_pai(index, value, denominator);
        let shift = crate::spa::SPA::new(0, phase_deg.rem_euclid(360), 0, 0, 0);
        self.crystals[index].phase = self.crystals[index].phase + shift;
    }

    /// Returns the amplitudes of all nodes.
    pub fn get_amplitudes(&self) -> Vec<SPA> {
        self.crystals.iter().map(|c| c.get_amplitude()).collect()
    }

    /// Returns the phases of all nodes.
    pub fn get_phases(&self) -> Vec<SPA> {
        self.crystals.iter().map(|c| c.get_phase()).collect()
    }

    /// Resets all nodes to ground state.
    pub fn reset(&mut self) {
        for crystal in &mut self.crystals {
            crystal.reset();
        }
    }

    /// Calculates total energy in the lattice.
    pub fn total_energy(&self) -> SPA {
        self.crystals
            .iter()
            .fold(SPA::zero(), |acc, c| acc + c.get_amplitude())
    }

    /// Sets the coupling factor dynamically (for bio-resonance integration).
    pub fn set_coupling(&mut self, coupling: SPA) {
        self.coupling_factor = coupling;
    }

    /// Sets the time step.
    pub fn set_dt(&mut self, dt: SPA) {
        self.dt = dt;
    }

    /// Applies a shared QHC phase shift to every crystal in the lattice.
    ///
    /// Camino rápido (equivalencia EXACTA, sin floats): si el shift y la fase
    /// están normalizados (componentes sub-unidad en 0..60 y no negativos),
    /// la suma sexagesimal con acarreo q→t→s→m→d produce los mismos
    /// componentes que `from_raw(to_raw(fase) + to_raw(shift))`, porque
    /// `from_raw` no envuelve módulo 360° y el único carry que sube a grados
    /// es ≤ 1 (cada sumando sub-unidad < 60). El overflow de i64 se detecta
    /// con la misma aritmética exacta en i128 que `to_raw`. Cualquier
    /// componente fuera de rango cae al camino lento por raw (fallback
    /// idéntico al comportamiento original).
    pub fn apply_phase_shift(&mut self, shift: SPA) {
        if self.crystals.is_empty() {
            return;
        }
        let s = shift.components;
        let shift_normalized = s[0] >= 0 && s[1..].iter().all(|&c| (0..60).contains(&c));
        if !shift_normalized {
            let shift_raw = shift.to_raw();
            for crystal in &mut self.crystals {
                let raw = crystal
                    .phase
                    .to_raw()
                    .checked_add(shift_raw)
                    .expect("SPA overflow en add");
                crystal.phase = SPA::from_raw(raw);
            }
            return;
        }
        let shift_raw = shift.to_raw();
        for crystal in &mut self.crystals {
            let p = &mut crystal.phase.components;
            let phase_normalized = p[0] >= 0 && p[1..].iter().all(|&c| (0..60).contains(&c));
            if !phase_normalized {
                let raw = SPA { components: *p }
                    .to_raw()
                    .checked_add(shift_raw)
                    .expect("SPA overflow en add");
                *p = SPA::from_raw(raw).components;
                continue;
            }
            // Suma base-60 con acarreo; cada columna suma < 120 ⇒ carry ∈ {0,1}.
            let mut v = p[4] + s[4];
            let mut carry = 0;
            if v >= 60 {
                v -= 60;
                carry = 1;
            }
            p[4] = v;
            v = p[3] + s[3] + carry;
            carry = 0;
            if v >= 60 {
                v -= 60;
                carry = 1;
            }
            p[3] = v;
            v = p[2] + s[2] + carry;
            carry = 0;
            if v >= 60 {
                v -= 60;
                carry = 1;
            }
            p[2] = v;
            v = p[1] + s[1] + carry;
            carry = 0;
            if v >= 60 {
                v -= 60;
                carry = 1;
            }
            p[1] = v;
            // Grados: comprobación de overflow i64 exacta (resto < SCALE_0).
            let degrees = p[0] as i128 + s[0] as i128 + carry as i128;
            let rest = p[1] as i128 * SPA::SCALE_1 as i128
                + p[2] as i128 * SPA::SCALE_2 as i128
                + p[3] as i128 * SPA::SCALE_3 as i128
                + p[4] as i128 * SPA::SCALE_4 as i128;
            let raw_128 = degrees * SPA::SCALE_0 as i128 + rest;
            if raw_128 > i64::MAX as i128 {
                panic!("SPA overflow en add");
            }
            // `raw_128 <= i64::MAX` y `rest` está en `0..SCALE_0`, así que
            // `degrees <= i64::MAX / SCALE_0` y cabe en i64; se convierte con
            // try_from para no depender de un cast truncante.
            p[0] = i64::try_from(degrees).expect("SPA overflow en add");
        }
    }

    /// Warms up the lattice with its configured damping and coupling.
    ///
    /// This is the supported stabilization path. It deliberately preserves each
    /// crystal's configured damping factor instead of forcing a zero-damping mode.
    pub fn warm_up(&mut self, cycles: usize) {
        for _ in 0..cycles {
            self.step();
        }
    }

    /// Stabilizes the lattice using linear diffusion (fluid dynamics).
    /// Used to smooth out phase differences (Liquid State).
    ///
    /// P1.8: la media local se hace con diffs envueltos módulo 360°, para que
    /// un cruce 0°/360° no promedie linealmente (mal cruce). Para fases dentro
    /// de un rango < 180° el comportamiento es idéntico al anterior.
    pub fn stabilize_py(&mut self, cycles: usize) {
        const PHASE_WRAP_RAW: i64 = 360 * 12_960_000; // una vuelta completa en raw S60
        let wrap_signed = |raw: i64| -> i64 {
            let m = raw.rem_euclid(PHASE_WRAP_RAW);
            if m >= PHASE_WRAP_RAW / 2 {
                m - PHASE_WRAP_RAW
            } else {
                m
            }
        };
        // Simplified Linear Diffusion in Rust
        for _ in 0..cycles {
            let phases: Vec<SPA> = self.crystals.iter().map(|c| c.phase).collect();
            let mut new_phases = phases.clone();
            let size = self.crystals.len();

            for i in 0..size {
                if phases[i] == SPA::zero() {
                    continue;
                }

                let mut diff_sum: i64 = 0;
                let mut count: i64 = 0;

                if i > 0 && phases[i - 1] != SPA::zero() {
                    diff_sum += wrap_signed(phases[i - 1].to_raw() - phases[i].to_raw());
                    count += 1;
                }

                if i < size - 1 && phases[i + 1] != SPA::zero() {
                    diff_sum += wrap_signed(phases[i + 1].to_raw() - phases[i].to_raw());
                    count += 1;
                }

                if count == 0 {
                    continue;
                }

                // Signo floor coherente para diffs negativos (división entera).
                let mean_diff_raw = i64::try_from(i128::from(diff_sum) / i128::from(count))
                    .expect("diferencia media de fase fuera de rango");
                new_phases[i] = phases[i] + SPA::from_raw(mean_diff_raw);
            }

            for (i, new_phase) in new_phases.iter().enumerate().take(size) {
                self.crystals[i].phase = *new_phase;
            }
        }
    }

    /// "Liquid Persistence": Flushes the current lattice state to Shared Memory.
    /// This allows Python or other processes to read the crystal state without copying.
    ///
    /// # Safety
    /// This performs a raw pointer write to the shared memory buffer.
    /// The buffer size must match the lattice size.
    pub fn sync_to_shm(&self, buffer: &mut PySharedBuffer) -> Result<(), String> {
        let crystal_size = std::mem::size_of::<IsochronousOscillator>();
        let total_size = crystal_size * self.crystals.len();

        // This is accessible because we are in the same crate and "ptr" is pub in shm_bridge
        let shm_ptr = buffer.ptr;

        if shm_ptr.is_null() {
            return Err("SHM pointer is null".to_string());
        }

        // Technically we should check buffer.size >= total_size
        // We can't access buffer.size directly if it's private, but it was public in file view.
        // Yes, struct definition had pub fields.
        let buf_size = buffer.size;
        if buf_size < total_size {
            return Err(format!("Buffer too small: {} < {}", buf_size, total_size));
        }

        // SAFETY: buf_size was checked >= total_size on line 256; src/dst are non-overlapping; n is exact byte count
        unsafe {
            let src_ptr = self.crystals.as_ptr() as *const u8;
            std::ptr::copy_nonoverlapping(src_ptr, shm_ptr, total_size);
        }

        Ok(())
    }

    /// "Hot Reload": Restores lattice state from Shared Memory.
    pub fn load_from_shm(&mut self, buffer: &PySharedBuffer) -> Result<(), String> {
        let crystal_size = std::mem::size_of::<IsochronousOscillator>();
        let total_size = crystal_size * self.crystals.len();

        let shm_ptr = buffer.ptr;
        if shm_ptr.is_null() {
            return Err("SHM pointer is null".to_string());
        }

        if buffer.size < total_size {
            return Err(format!(
                "Buffer too small: {} < {}",
                buffer.size, total_size
            ));
        }

        // SAFETY: buffer.size was checked >= total_size on line 278; src/dst are non-overlapping; n is exact byte count
        unsafe {
            let dst_ptr = self.crystals.as_mut_ptr() as *mut u8;
            std::ptr::copy_nonoverlapping(shm_ptr, dst_ptr, total_size);
        }

        Ok(())
    }
}

impl ResonantMatrix {
    pub fn get_node_size() -> usize {
        std::mem::size_of::<IsochronousOscillator>()
    }

    pub fn count_nodes(&self) -> usize {
        self.crystals.len()
    }

    pub fn active_memory_usage(&self) -> usize {
        self.crystals.len() * std::mem::size_of::<IsochronousOscillator>()
    }

    /// S60 phase coherence metric (used by bench and Python bindings)
    ///
    /// P1.8: las desviaciones se miden con envolvimiento módulo 360° para que
    /// un cruce 0°/360° no decoye artificialmente la métrica. La fase cruda del
    /// oscilador NO se toca (EXP-018 lee fases crudas; SPAMath::sin normaliza).
    pub fn measure_coherence_py(&mut self) -> i64 {
        const PHASE_WRAP_RAW: i64 = 360 * 12_960_000; // una vuelta completa en raw S60
        let wrap_signed = |raw: i64| -> i64 {
            let m = raw.rem_euclid(PHASE_WRAP_RAW);
            if m >= PHASE_WRAP_RAW / 2 {
                m - PHASE_WRAP_RAW
            } else {
                m
            }
        };
        let n_nodes = self.crystals.len();
        if n_nodes == 0 {
            return SPA::new(1, 0, 0, 0, 0).to_raw();
        }
        let mut total_phase_val: i128 = 0;
        for c in &self.crystals {
            total_phase_val += c.get_phase().to_raw() as i128;
        }
        let node_count = i128::try_from(n_nodes).expect("cantidad de nodos fuera de i128");
        let mut mean_phase_val =
            i64::try_from(total_phase_val / node_count).expect("fase media fuera de rango");

        // Media circular iterativa (solo enteros, sin float): partimos de la
        // media lineal y entramos el ángulo promediando desvíos envueltos hasta
        // converger (1-2 iteraciones). Evita el mal cruce 0°/360°.
        for _ in 0..4 {
            let mut dev_sum: i128 = 0;
            for c in &self.crystals {
                dev_sum += wrap_signed(c.get_phase().to_raw() - mean_phase_val) as i128;
            }
            let adjust =
                i64::try_from(dev_sum / node_count).expect("ajuste medio de fase fuera de rango");
            if adjust == 0 {
                break;
            }
            mean_phase_val += adjust;
        }

        let mut total_dev_val: i128 = 0;
        for c in &self.crystals {
            // Devolución con envolvimiento: la distancia angular real siempre
            // es <= 180° (cruce 0°/360° cuenta como ~0° de desvío).
            total_dev_val +=
                wrap_signed(c.get_phase().to_raw() - mean_phase_val).unsigned_abs() as i128;
        }
        let mut mean_dev_val = i64::try_from(total_dev_val / node_count)
            .expect("desviación media de fase fuera de rango");
        let max_dev: i64 = 180 * 12_960_000;
        if mean_dev_val > max_dev {
            mean_dev_val = max_dev;
        }
        let coh_val = ((max_dev - mean_dev_val) as i128 * 12_960_000) / max_dev as i128;
        i64::try_from(coh_val).expect("coherencia fuera del rango SPA")
    }
}

#[cfg(feature = "extension-module")]
#[pymethods]
impl ResonantMatrix {
    #[new]
    pub fn __new__(rings: usize) -> Self {
        // Hexagonal number formula: H_n = 3n(n+1) + 1
        // Ring 150 ~= 68,000 nodes
        let size = 3 * rings * (rings + 1) + 1;
        Self::new(size)
    }

    #[pyo3(name = "inject")]
    pub fn inject_py(&mut self, data: &[u8]) {
        for (i, &byte) in data.iter().enumerate() {
            if i >= self.crystals.len() {
                break;
            }
            self.crystals[i].transduce_pulse(i64::from(byte));
        }
    }

    #[pyo3(name = "step")]
    pub fn step_py(&mut self) {
        self.step();
    }

    #[pyo3(name = "stabilize")]
    pub fn stabilize_wrapper(&mut self, cycles: usize) {
        self.stabilize_py(cycles);
    }

    pub fn save_snapshot(&self, buffer: &mut PySharedBuffer) -> PyResult<()> {
        self.sync_to_shm(buffer)
            .map_err(pyo3::exceptions::PyRuntimeError::new_err)
    }

    pub fn load_snapshot(&mut self, buffer: &PySharedBuffer) -> PyResult<()> {
        self.load_from_shm(buffer)
            .map_err(pyo3::exceptions::PyRuntimeError::new_err)
    }

    #[staticmethod]
    pub fn node_size() -> usize {
        std::mem::size_of::<IsochronousOscillator>()
    }

    #[pyo3(name = "set_context")]
    pub fn set_context_py(&mut self, index: usize, payload: String) {
        if index < self.crystals.len() {
            self.context_data.insert(index, payload);
        }
    }

    #[pyo3(name = "get_context")]
    pub fn get_context_py(&self, index: usize) -> Option<String> {
        self.context_data.get(&index).cloned()
    }

    #[pyo3(name = "save_crystal")]
    pub fn save_crystal_py(&self, path: String) -> PyResult<()> {
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::fs::File;
        use std::io::Write;

        let file = File::create(&path).map_err(pyo3::exceptions::PyIOError::new_err)?;
        let mut encoder = GzEncoder::new(file, Compression::default());
        let encoded = serde_json::to_vec(self)
            .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(e.to_string()))?;
        encoder
            .write_all(&encoded)
            .map_err(pyo3::exceptions::PyIOError::new_err)?;
        Ok(())
    }

    #[pyo3(name = "load_crystal")]
    pub fn load_crystal_py(&mut self, path: String) -> PyResult<()> {
        use flate2::read::GzDecoder;
        use std::fs::File;
        use std::io::Read;

        let file = File::open(&path).map_err(pyo3::exceptions::PyIOError::new_err)?;
        let mut decoder = GzDecoder::new(file);
        let mut buffer = Vec::new();
        decoder
            .read_to_end(&mut buffer)
            .map_err(pyo3::exceptions::PyIOError::new_err)?;

        let decoded: ResonantMatrix = serde_json::from_slice(&buffer)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        self.crystals = decoded.crystals;
        self.context_data = decoded.context_data;
        self.coupling_factor = decoded.coupling_factor;
        self.dt = decoded.dt;
        Ok(())
    }

    #[pyo3(name = "set_node_state")]
    pub fn set_node_state_py(&mut self, index: usize, amp: SPA, phase: SPA) {
        if index < self.crystals.len() {
            self.crystals[index].amplitude = amp;
            self.crystals[index].phase = phase;
        }
    }

    #[pyo3(name = "get_node_amp_raw")]
    pub fn get_node_amp_raw_py(&self, index: usize) -> Option<SPA> {
        if index < self.crystals.len() {
            Some(self.crystals[index].amplitude)
        } else {
            None
        }
    }

    #[pyo3(name = "get_node_phase_raw")]
    pub fn get_node_phase_raw_py(&self, index: usize) -> Option<SPA> {
        if index < self.crystals.len() {
            Some(self.crystals[index].phase)
        } else {
            None
        }
    }

    #[pyo3(name = "total_energy")]
    pub fn total_energy_py(&self) -> i64 {
        self.total_energy().to_raw()
    }

    #[pyo3(name = "measure_coherence")]
    pub fn measure_coherence_py_pyo3(&mut self) -> i64 {
        self.measure_coherence_py()
    }

    #[pyo3(name = "get_hologram")]
    pub fn get_hologram_py(&self) -> Vec<(usize, i64, i64)> {
        self.crystals
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.get_amplitude().to_raw(), c.get_phase().to_raw()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_phase_shift_matches_nodewise_qhc_modulation() {
        let qhc = crate::qhc::QhcTensor::new();
        let phases = [
            -SPA::new(0, 55, 0, 0, 2),
            SPA::zero(),
            SPA::new(0, 55, 0, 0, 1),
            SPA::new(359, 55, 0, 0, 0),
        ];
        let mut matrix = ResonantMatrix::new(phases.len());
        for tick in 0..4 {
            for (crystal, phase) in matrix.crystals.iter_mut().zip(phases) {
                crystal.phase = phase;
            }
            matrix.apply_phase_shift(qhc.apply_modulation(SPA::zero(), tick));
            for (crystal, phase) in matrix.crystals.iter().zip(phases) {
                assert_eq!(
                    crystal.phase.components,
                    qhc.apply_modulation(phase, tick).components
                );
            }
        }
    }

    #[test]
    fn test_superconductor_sustains_amplitude_after_step() {
        // P1.6: con damping=0, la amplitud se sostiene tras step() (sin sangrado).
        let mut lattice = ResonantMatrix::new(8);
        lattice.inject_spa(0, SPA::from_raw(SPA::SCALE_0)); // amplitud = 1;0
        lattice.set_superconductor();
        assert!(lattice.is_superconductor());
        for _ in 0..12 {
            lattice.step();
        }
        // Con damping=0, la energía total se conserva (solo se difunde entre nodos).
        let total: i64 = lattice.get_amplitudes().iter().map(|a| a.to_raw()).sum();
        assert_eq!(
            total,
            SPA::SCALE_0,
            "superconductor: energía total debe conservarse tras 12 step()"
        );
    }

    #[test]
    fn test_default_mode_dissipates() {
        // Regla brain #4: por defecto el lattice es disipativo (0;0;30 por paso).
        let mut lattice = ResonantMatrix::new(8);
        lattice.inject_spa(0, SPA::from_raw(SPA::SCALE_0));
        lattice.step();
        assert!(!lattice.is_superconductor());
        // Disipativo: la energía total debe decaer (sangrado ~0;0;30 por paso).
        let total: i64 = lattice.get_amplitudes().iter().map(|a| a.to_raw()).sum();
        assert!(
            total < SPA::SCALE_0,
            "dissipativo: energía total debe decaer tras step()"
        );
    }

    #[test]
    fn test_measure_coherence_wraps_phase_crossing() {
        // P1.8: un cruce 0°/360° NO debe decoy la métrica.
        let mut lattice = ResonantMatrix::new(3);
        // 0°, 0°, y 359° (casi una vuelta): desvío angular real ~1°, no ~180°.
        lattice.crystals[0].phase = SPA::zero();
        lattice.crystals[1].phase = SPA::zero();
        lattice.crystals[2].phase = SPA::from_raw(359 * 12_960_000);

        let coherence = lattice.measure_coherence_py();
        let max_coh = SPA::new(1, 0, 0, 0, 0).to_raw();
        assert!(
            coherence > max_coh * 90 / 100,
            "cruce 0/360 debe dar coherencia alta; obtuvo {} de {}",
            coherence,
            max_coh
        );
    }

    #[test]
    fn test_stabilize_wraps_neighbor_mean() {
        // P1.8: la media de vecinos debe ir por el camino corto alrededor del cruce.
        let mut lattice = ResonantMatrix::new(3);
        lattice.crystals[0].phase = SPA::from_raw(359 * 12_960_000);
        lattice.crystals[1].phase = SPA::zero();
        lattice.crystals[2].phase = SPA::from_raw(12_960_000);

        lattice.stabilize_py(1);

        // Vecino central (fase 0): vecinos a +1° y -1° (envuelto) => media 0°; NO
        // debe arrastrarse a media de ((359+0)/2)=179.5° como el promedio lineal.
        let c = lattice.crystals[1].phase.to_raw();
        assert!(
            c.abs() < 2i64.wrapping_mul(12_960_000),
            "media de vecinos debe cruzar por 0°, obtuvo {} raw (~{}°)",
            c,
            c / 12_960_000
        );
    }

    #[test]
    fn test_inject_pai_derives_exact_reciprocal() {
        // Conversor binario -> amplitud PAI-60: value=30, denom=60 => 30/60 = 0;30 = 1/2
        // Amplitude inyectada debe ser la recíproca EXACTA (SPA raw de 1/2),
        // NO el i64 crudo (que seria 30).
        let mut lattice = ResonantMatrix::new(3);
        lattice.inject_pai(0, 30, 60);

        let amp = lattice.get_amplitudes()[0].to_raw();
        let half = SPA::new(0, 30, 0, 0, 0).to_raw(); // 30/60 = 0;30 = 1/2
        assert_eq!(
            amp, half,
            "inject_pai debe derivar 30/60=1/2 exacto, no 30 crudo"
        );
        assert_ne!(amp, 30, "no debe inyectar el entero crudo");

        let mut lattice2 = ResonantMatrix::new(3);
        lattice2.inject_pai(0, 21, 7);
        assert_eq!(lattice2.get_amplitudes()[0], SPA::from_int(3));
    }

    #[test]
    fn test_inject_spa_no_double_scale() {
        // inject_spa añade el SPA directo sin re-escalar.
        // La landmine anterior era: inject(0, signal.to_raw()) en cortex.rs:92,
        // que re-escalaba por SCALE_0 (doble-escala -> 8.4e13 en vez de 1/2).
        let mut l = ResonantMatrix::new(3);
        l.inject_spa(0, SPA::new(0, 30, 0, 0, 0)); // 1/2
        let amp = l.get_amplitudes()[0];
        assert_eq!(
            amp,
            SPA::new(0, 30, 0, 0, 0),
            "amplitude should be 1/2 exactly"
        );
        assert_ne!(amp.to_raw(), 30, "should NOT be the raw integer 30");
        assert_ne!(
            amp.to_raw(),
            30 * SPA::SCALE_0,
            "should NOT be 30 * SCALE_0 (double-scale)"
        );
    }

    #[test]
    fn test_lattice_creation() {
        let lattice = ResonantMatrix::new(3);
        assert_eq!(lattice.size(), 3);
        assert_eq!(lattice.total_energy(), SPA::zero());
    }

    #[test]
    fn test_energy_propagation() {
        let mut lattice = ResonantMatrix::new(3);

        // Inject at Node-0
        println!("\n--- INJECTION AT NODE-0 (Pressure: 60) ---");
        lattice.inject(0, 60);

        println!("\n--- NETWORK EVOLUTION ---");
        println!("Node-0\t\t| Node-1\t\t| Node-2");
        println!("{}", "-".repeat(60));

        for t in 1..=12 {
            lattice.step();
            let amps = lattice.get_amplitudes();
            println!("T{:02}: {}\t| {}\t| {}", t, amps[0], amps[1], amps[2]);
        }

        let final_amps = lattice.get_amplitudes();

        // Verify that energy has propagated to Node-2
        if final_amps[2] > SPA::zero() {
            println!("\n✅ SUCCESS: Energy resonated to Node-2.");
        } else {
            println!("\n⚠️ Energy did not reach Node-2 (may need more steps).");
        }

        // Energy should have spread across the network
        assert!(final_amps[0] < SPA::new(60, 0, 0, 0, 0));
    }

    #[test]
    fn test_energy_conservation() {
        let mut lattice = ResonantMatrix::new(5);

        // Inject total energy of 100
        lattice.inject(2, 100);
        let initial_energy = lattice.total_energy();

        // Run several steps
        for _ in 0..10 {
            lattice.step();
        }

        let final_energy = lattice.total_energy();

        println!("Initial: {} -> Final: {}", initial_energy, final_energy);

        // Energy should decrease due to damping but not increase
        assert!(final_energy <= initial_energy);
    }
    #[test]
    fn test_warm_up_uses_configured_damping_and_dual_lanes_converge() {
        let mut lane_a = ResonantMatrix::new(9);
        let mut lane_b = ResonantMatrix::new(9);
        lane_a.warm_up(60);
        lane_b.warm_up(60);

        lane_a.inject_pai(0, 89, 1);
        lane_b.inject_pai(0, 89, 1);
        let initial_energy = lane_a.total_energy();

        for _ in 0..10 {
            lane_a.step();
            lane_b.step();
            assert_eq!(lane_a.get_amplitudes(), lane_b.get_amplitudes());
            assert!(lane_a.total_energy() <= initial_energy);
        }

        assert!(lane_a.get_amplitudes()[0] > SPA::zero());
    }

    #[test]
    fn test_inject_pai_non_regular_scaling() {
        let mut matrix = ResonantMatrix::new(3);
        matrix.inject_pai(0, 1, 2);
        assert_eq!(matrix.get_amplitudes()[0].to_raw(), 6_480_000);

        matrix.inject_pai(1, 1, 17);
        assert_eq!(matrix.get_amplitudes()[1].to_raw(), 762_352);
    }
}
