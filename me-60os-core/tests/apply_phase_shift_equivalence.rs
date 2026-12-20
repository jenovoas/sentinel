// Autor: Jaime Novoa Sepúlveda — Todos los derechos reservados.
// Licencia: Apache 2.0 + Cláusula No Comercial (ver LICENSE).
//
// Equivalencia EXACTA del camino rápido de `apply_phase_shift` (suma
// sexagesimal con acarreo) contra la referencia `from_raw(to_raw+to_raw)`.
// Sin floats: todo i64/i128, según sentinel-runtime-verification.

use me60os_core::resonant_matrix::ResonantMatrix;
use me60os_core::spa::SPA;

/// Referencia: semántica original (raw add + from_raw, panic en overflow).
fn reference_shift(phase: SPA, shift: SPA) -> SPA {
    let raw = phase
        .to_raw()
        .checked_add(shift.to_raw())
        .expect("SPA overflow en add");
    SPA::from_raw(raw)
}

fn phases_equal(a: SPA, b: SPA) -> bool {
    a.to_raw() == b.to_raw() && a.components == b.components
}

#[test]
fn fast_path_equivalente_a_raw_para_fases_normalizadas() {
    let shifts = [
        SPA::new(0, 5, 0, 0, 0), // patrón YHWH
        SPA::new(0, 6, 0, 0, 0),
        SPA::new(0, 10, 0, 0, 0),
        SPA::new(0, 59, 59, 59, 59), // carry completo
        SPA::new(2, 0, 0, 0, 0),     // shift de grados
        SPA::new(359, 59, 59, 59, 59),
        SPA::ZERO,
    ];
    let phases = [
        SPA::from_raw(0),
        SPA::new(0, 55, 4, 23, 59),
        SPA::new(0, 59, 59, 59, 59),  // carry en cadena completa
        SPA::new(359, 59, 59, 59, 1), // cruce de 360° (sin wrap: from_raw no envuelve)
        SPA::from_raw(3_600_000),
        SPA::new(1_000_000, 0, 0, 0, 0), // grados altos
    ];
    for phase in &phases {
        for shift in &shifts {
            let mut matrix = ResonantMatrix::new(4);
            matrix.crystals[0].phase = *phase;
            matrix.apply_phase_shift(*shift);
            let esperado = reference_shift(*phase, *shift);
            assert!(
                phases_equal(matrix.crystals[0].phase, esperado),
                "fase {:?} + shift {:?}: {:?} != {:?}",
                phase.components,
                shift.components,
                matrix.crystals[0].phase.components,
                esperado.components
            );
        }
    }
}

#[test]
fn fallback_equivalente_con_fase_no_normalizada() {
    // Componentes negativos / fuera de rango: debe caer al camino por raw.
    let no_normalizadas = [
        SPA {
            components: [-1, 0, 0, 0, 0],
        },
        SPA {
            components: [0, -5, 0, 0, 0],
        },
        SPA {
            components: [0, 61, 0, 0, 0],
        },
        SPA {
            components: [3, 0, 120, 0, 0],
        },
    ];
    let shift = SPA::new(0, 5, 0, 0, 0);
    for phase in &no_normalizadas {
        let mut matrix = ResonantMatrix::new(2);
        matrix.crystals[0].phase = *phase;
        matrix.apply_phase_shift(shift);
        let esperado = reference_shift(*phase, shift);
        assert!(phases_equal(matrix.crystals[0].phase, esperado));
    }
}

#[test]
fn shift_no_normalizado_usa_camino_raw() {
    let shift = SPA {
        components: [0, -10, 0, 0, 0],
    };
    let phase = SPA::new(10, 20, 30, 40, 50);
    let mut matrix = ResonantMatrix::new(2);
    matrix.crystals[0].phase = phase;
    matrix.apply_phase_shift(shift);
    let esperado = reference_shift(phase, shift);
    assert!(phases_equal(matrix.crystals[0].phase, esperado));
}

#[test]
fn aplica_a_todos_los_nodos_y_ambas_condiciones_mezcladas() {
    // Mezcla de nodos normalizados y no normalizados en la misma malla.
    let mut matrix = ResonantMatrix::new(6);
    matrix.crystals[0].phase = SPA::new(1, 2, 3, 4, 5);
    matrix.crystals[1].phase = SPA {
        components: [-2, 10, 0, 0, 0],
    };
    matrix.crystals[2].phase = SPA::from_raw(720_000);
    matrix.crystals[3].phase = SPA::ZERO;
    matrix.crystals[4].phase = SPA::new(0, 59, 59, 59, 59);
    matrix.crystals[5].phase = SPA {
        components: [0, 0, 0, 0, 61],
    };

    let original: Vec<SPA> = (0..6).map(|i| matrix.crystals[i].phase).collect();
    let shift = SPA::new(0, 6, 0, 0, 0);
    matrix.apply_phase_shift(shift);
    for i in 0..6 {
        let esperado = reference_shift(original[i], shift);
        assert!(phases_equal(matrix.crystals[i].phase, esperado), "nodo {i}");
    }
}

#[test]
fn limite_i64_exacto_en_camino_rapido() {
    // Máximo raw representable en i64: debe conservar componentes exactos.
    let max_phase = SPA::from_raw(i64::MAX);
    let mut matrix = ResonantMatrix::new(1);
    matrix.crystals[0].phase = max_phase;
    matrix.apply_phase_shift(SPA::ZERO);
    assert!(phases_equal(matrix.crystals[0].phase, max_phase));

    // Una cuarta más allá del máximo debe detectar overflow (no truncar).
    let over = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut matrix = ResonantMatrix::new(1);
        matrix.crystals[0].phase = max_phase;
        matrix.apply_phase_shift(SPA::new(0, 0, 0, 0, 1));
    }));
    assert!(over.is_err(), "un raw > i64::MAX debe hacer panic");
}

#[test]
fn overflow_i64_paniquiera_en_ambos_caminos() {
    let phase = SPA {
        components: [i64::MAX / SPA::SCALE_0, 0, 0, 0, 0],
    };
    let shift = SPA::new(1, 0, 0, 0, 0);
    let fast_panics = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut matrix = ResonantMatrix::new(1);
        matrix.crystals[0].phase = phase;
        matrix.apply_phase_shift(shift);
    }))
    .is_err();
    let ref_panics = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = reference_shift(phase, shift);
    }))
    .is_err();
    assert!(fast_panics, "el camino rápido debe detectar overflow i64");
    assert!(ref_panics, "la referencia debe detectar overflow i64");
}

#[test]
fn bench_apply_phase_shift_67951() {
    let mut matrix = ResonantMatrix::new(67_951);
    let shift = SPA::new(0, 5, 0, 0, 0);
    for _ in 0..3 {
        matrix.apply_phase_shift(shift);
    }
    let n = 200;
    let t0 = std::time::Instant::now();
    for _ in 0..n {
        matrix.apply_phase_shift(shift);
    }
    println!(
        "apply_phase_shift 67951 nodos (fast path): {:?}/call",
        t0.elapsed() / n
    );
}
