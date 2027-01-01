use super::formula::{compile_formula, eval_compiled};
use super::*;
use crate::db::{self, InstrumentScale, PracticeQuantity, PracticeResult};
use crate::practices::{PracticeAggregate, PracticeIntermediate, PracticePointResult};
use crate::uncertainty::BModel;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::str::FromStr;
use tempfile::TempDir;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() < tol
}

pub(crate) async fn drop_parts(pool: &SqlitePool, practice_id: &str) {
    sqlx::query("DELETE FROM practice_parts WHERE practice_id = ?1")
        .bind(practice_id)
        .execute(pool)
        .await
        .unwrap();
}

pub(crate) fn flattened(mut analysis: FormAnalysis) -> FormAnalysis {
    for part in std::mem::take(&mut analysis.parts) {
        let a = part.analysis;
        analysis.quantities.extend(a.quantities);
        analysis.derived.extend(a.derived);
        analysis.scatters.extend(a.scatters);
        analysis.intermediates.extend(a.intermediates);
        analysis.point_results.extend(a.point_results);
        analysis.aggregates.extend(a.aggregates);
        analysis.warnings.extend(a.warnings);
        analysis.regression = analysis.regression.or(a.regression);
    }
    analysis
}

fn by_determination(analysis: &FormAnalysis) -> HashMap<String, f64> {
    let mut found = HashMap::new();
    let views = std::iter::once(analysis).chain(analysis.parts.iter().map(|p| &p.analysis));
    for view in views {
        for d in &view.derived {
            found.insert(d.symbol.clone(), d.value);
        }
        for (k, det) in view.determinations.iter().enumerate() {
            for d in &det.derived {
                found.insert(format!("{}{}", d.symbol, k + 1), d.value);
            }
        }
    }
    found
}

fn hidrostatica_input(
    def: &crate::practices::PracticeDefinition,
    value: impl Fn(&str, usize) -> f64,
) -> Vec<MeasurementInput> {
    def.quantities
        .iter()
        .map(|q| MeasurementInput {
            quantity_id: q.id.clone(),
            instrument_id: None,
            scale_id: None,
            values: if q.per_determination {
                vec![]
            } else {
                vec![value(&q.symbol, 0)]
            },
            given_u: None,
            point_replicas: None,
            operator_replicas: q
                .per_determination
                .then(|| (1..=3).map(|k| vec![value(&q.symbol, k)]).collect()),
            operator_instruments: None,
            ..Default::default()
        })
        .collect()
}

pub(crate) async fn p1_partes(pool: &SqlitePool) {
    crate::practices::seed_fixture(
        pool,
        include_str!("../../tests/fixtures/p1-partes.json"),
        "p1-partes",
    )
    .await;
}

pub(crate) async fn setup() -> (SqlitePool, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite:{}", dir.path().join("t.db").to_string_lossy());
    let opts = SqliteConnectOptions::from_str(&url)
        .unwrap()
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(opts)
        .await
        .unwrap();
    db::migrate(&pool).await.unwrap();
    crate::practices::seed_library(&pool).await.unwrap();
    db::seed_users(&pool).await.unwrap();
    (pool, dir)
}

async fn setup_with_course_teacher() -> (SqlitePool, TempDir) {
    let (pool, dir) = setup().await;
    sqlx::query(
        "CREATE TRIGGER teacher_joins_new_courses AFTER INSERT ON courses BEGIN \
         INSERT INTO course_staff (course_id, user_id, manager, created_at) \
         SELECT NEW.id, id, 0, '2026-01-01T00:00:00Z' FROM users \
         WHERE email = 'docente@quantify.local'; END",
    )
    .execute(&pool)
    .await
    .unwrap();
    (pool, dir)
}

#[tokio::test]
async fn validate_student_results_accepts_final_aggregates() {
    let (pool, _dir) = setup().await;
    validate_student_results(
        &crate::practices::definition(&pool, "fluidos-2")
            .await
            .unwrap()
            .unwrap(),
        &[
            db::StudentResultInput {
                symbol: "Re_max".into(),
                value: 55000.0,
                u_expanded: None,
            },
            db::StudentResultInput {
                symbol: "M_teorico".into(),
                value: 0.86,
                u_expanded: None,
            },
        ],
    )
    .unwrap();

    let err = validate_student_results(
        &crate::practices::definition(&pool, "fluidos-2")
            .await
            .unwrap()
            .unwrap(),
        &[db::StudentResultInput {
            symbol: "no_existe".into(),
            value: 1.0,
            u_expanded: None,
        }],
    )
    .unwrap_err();
    assert!(err.to_string().contains("no_existe"));
}

#[tokio::test]
async fn validate_student_results_accepts_point_results_per_run() {
    let (pool, _dir) = setup().await;
    validate_student_results(
        &crate::practices::definition(&pool, "viscosidad")
            .await
            .unwrap()
            .unwrap(),
        &[
            db::StudentResultInput {
                symbol: "Re#0".into(),
                value: 0.4,
                u_expanded: None,
            },
            db::StudentResultInput {
                symbol: "Re#3".into(),
                value: 0.9,
                u_expanded: None,
            },
        ],
    )
    .unwrap();

    for bad in ["Re#x", "Re#-0", "Re#01", "Nope#0"] {
        let err = validate_student_results(
            &crate::practices::definition(&pool, "viscosidad")
                .await
                .unwrap()
                .unwrap(),
            &[db::StudentResultInput {
                symbol: bad.into(),
                value: 1.0,
                u_expanded: None,
            }],
        )
        .unwrap_err();
        assert!(err.to_string().contains(bad));
    }
}

#[test]
fn check_student_result_symbols_accepts_finals_and_per_run() {
    use crate::practices::{PracticeAggregate, PracticeDefinition, PracticePointResult};
    let aggregate = |symbol: &str, is_final: bool| PracticeAggregate {
        id: symbol.into(),
        practice_id: "viscosidad".into(),
        position: 0,
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "".into(),
        formula: "slope".into(),
        is_final,
        has_uncertainty: true,
    };
    let definition = PracticeDefinition {
        description: String::new(),
        practice_id: "viscosidad".into(),
        status: "borrador".into(),
        analysis_kind: Some("regresion_lineal".into()),
        x_formula: None,
        y_formula: None,
        quantities: vec![],
        results: vec![db::PracticeResult {
            id: "mu".into(),
            practice_id: "viscosidad".into(),
            symbol: "mu".into(),
            name: "Viscosidad".into(),
            unit: "Pa.s".into(),
            formula: "slope".into(),
            position: 0,
            tolerance: None,
            is_final: true,
            has_uncertainty: true,
            ..Default::default()
        }],
        curves: vec![],
        intermediates: vec![],
        point_results: vec![PracticePointResult {
            id: "Re".into(),
            practice_id: "viscosidad".into(),
            position: 0,
            symbol: "Re".into(),
            name: "Reynolds".into(),
            unit: "".into(),
            formula: "rho_f*(dx/t)*2*R/mu".into(),
        }],
        aggregates: vec![aggregate("Re_medio", true), aggregate("Re_min", false)],
        parts: vec![],
        sections: vec![],
        display_symbols: Default::default(),
        current_version: None,
        determinations: None,
        expansion: None,
        compatibility: None,
        regression: None,
    };
    let sr = |symbol: &str| db::StudentResultInput {
        symbol: symbol.into(),
        value: 1.0,
        u_expanded: None,
    };

    assert!(check_student_result_symbols(
        &definition,
        &[sr("mu"), sr("Re_medio"), sr("Re#0"), sr("Re#12")],
    )
    .is_ok());
    assert!(check_student_result_symbols(&definition, &[]).is_ok());
    for bad in ["Re_min", "nope", "Q#0", "Re#x"] {
        let err = check_student_result_symbols(&definition, &[sr(bad)]).unwrap_err();
        assert!(err.contains(bad), "{bad} debe rechazarse");
    }
}

fn quantity(symbol: &str) -> PracticeQuantity {
    PracticeQuantity {
        id: format!("q-{symbol}"),
        practice_id: "p1-estadistica".into(),
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "mm".into(),
        repeated: true,
        quantity: None,
        position: 0,
        is_given: false,
        replicas_per_point: None,
        per_point: true,
        has_uncertainty: true,
        optional: false,
        default_value: None,
        slot_count: None,
        ..Default::default()
    }
}

fn measurement(symbol: &str, values: &[f64]) -> MeasurementInput {
    MeasurementInput {
        quantity_id: format!("q-{symbol}"),
        instrument_id: None,
        scale_id: None,
        values: values.to_vec(),
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }
}

fn reg(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    results: &[PracticeResult],
    x: &str,
    y: &str,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    compute_regresion(
        quantities,
        intermediates,
        results,
        &[],
        &[],
        &HashMap::new(),
        x,
        y,
        measurements,
        crate::uncertainty::DEFAULT_K,
    )
}

fn curve<'a>(x_formula: &'a str, y_formula: &'a str, x_log: bool) -> CurveSpec<'a> {
    CurveSpec {
        x_formula,
        y_formula,
        x_log,
    }
}

fn fab_scale() -> InstrumentScale {
    InstrumentScale {
        id: "s1".into(),
        instrument_id: "i1".into(),
        label: "x".into(),
        full_scale: None,
        step: 1.0,
        appreciation: None,
        internal_res: None,
        internal_res_u: None,
        b_model: "fabricante".into(),
        spec_pct_reading: Some(1.0),
        spec_step_coeff: Some(5.0),
        spec_fixed: Some(0.0),
        u_cal_pct: 0.0,
        u_cal_fixed: 0.0,
        unit: "A".into(),
        position: 1,
    }
}

fn type_b_in(scale: &InstrumentScale, unit: &str, value: f64) -> (f64, Vec<String>) {
    let q = PracticeQuantity {
        unit: unit.into(),
        ..quantity("x")
    };
    let m = MeasurementInput {
        instrument_id: Some("i1".into()),
        scale_id: Some("s1".into()),
        ..measurement("x", &[value])
    };
    let scales = HashMap::from([("s1".to_string(), scale.clone())]);
    let analysis = compute(
        &[q],
        &[],
        &scales,
        &[m],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    (analysis.quantities[0].result.u_b, analysis.warnings)
}

#[test]
fn the_type_b_is_converted_to_the_unit_of_the_quantity() {
    let rule = InstrumentScale {
        b_model: "resolucion".into(),
        step: 1.0,
        spec_pct_reading: None,
        spec_step_coeff: None,
        unit: "mm".into(),
        label: "regla".into(),
        ..fab_scale()
    };
    let rect = 2.0 * 3f64.sqrt();
    for (unit, step) in [("mm", 1.0), ("cm", 0.1), ("m", 0.001)] {
        let (u_b, _) = type_b_in(&rule, unit, 1.0);
        assert!(close(u_b, step / rect, 1e-15), "{unit}: {u_b}");
    }

    let densimeter = InstrumentScale {
        b_model: "apreciacion".into(),
        step: 0.001,
        appreciation: Some(0.001),
        u_cal_fixed: 0.001,
        spec_pct_reading: None,
        spec_step_coeff: None,
        unit: "g/cm3".into(),
        ..fab_scale()
    };
    let (in_g_cm3, _) = type_b_in(&densimeter, "g/cm3", 1.0);
    let (in_kg_m3, _) = type_b_in(&densimeter, "kg/m3", 1000.0);
    let expected = ((0.001f64 / 6f64.sqrt()).powi(2) + 0.001f64.powi(2)).sqrt();
    assert!(close(in_g_cm3, expected, 1e-15));
    assert!(close(in_kg_m3, 1000.0 * expected, 1e-12));

    let clock = InstrumentScale {
        unit: "s".into(),
        label: "milesimas".into(),
        ..rule.clone()
    };
    let (u_b, warnings) = type_b_in(&clock, "g", 1.0);
    assert!(close(u_b, 1.0 / rect, 1e-15), "sin convertir, como antes");
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("mide en s y la magnitud está en g")
                && w.contains("\"milesimas\" no se convirtió")),
        "{warnings:?}"
    );

    let thermometer = InstrumentScale {
        b_model: "fabricante".into(),
        step: 0.1,
        spec_pct_reading: Some(1.0),
        spec_step_coeff: Some(0.0),
        spec_fixed: Some(0.0),
        unit: "°C".into(),
        ..fab_scale()
    };
    let at = |unit: &str, value: f64| type_b_in(&thermometer, unit, value).0;
    assert!(close(at("K", 273.15), at("°C", 0.0), 1e-12));
    assert!(close(at("K", 373.15), at("°C", 100.0), 1e-12));
    let kelvin = InstrumentScale {
        unit: "K".into(),
        ..thermometer.clone()
    };
    let (in_celsius, _) = type_b_in(&kelvin, "°C", 0.0);
    let (in_kelvin, _) = type_b_in(&kelvin, "K", 273.15);
    assert!(close(in_celsius, in_kelvin, 1e-12));

    let divisions = InstrumentScale {
        unit: "div".into(),
        ..rule
    };
    let (u_b, warnings) = type_b_in(&divisions, "mm", 1.0);
    assert!(close(u_b, 1.0 / rect, 1e-15));
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("no se reconoce la unidad div") && w.contains("no se convirtió")),
        "{warnings:?}"
    );
    assert!(type_b_in(&divisions, "div", 1.0).1.is_empty());
    let empty = compute(
        &[PracticeQuantity {
            unit: "mm".into(),
            ..quantity("x")
        }],
        &[],
        &HashMap::from([("s1".to_string(), divisions)]),
        &[MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("x", &[])
        }],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        !empty.warnings.iter().any(|w| w.contains("no se convirtió")),
        "sin lecturas no hay incertidumbre que convertir: {:?}",
        empty.warnings
    );
}

#[test]
fn scale_spec_maps_models_and_options() {
    let spec = scale_spec(&fab_scale()).unwrap();
    assert_eq!(spec.b_model, BModel::Fabricante);
    assert_eq!(spec.spec_pct_reading, 1.0);
    assert_eq!(spec.spec_step_coeff, 5.0);
    assert_eq!(spec.spec_fixed, 0.0);

    let with = |a: f64| InstrumentScale {
        b_model: "apreciacion".into(),
        step: 0.5,
        appreciation: Some(a),
        ..fab_scale()
    };
    let u_b = |a: f64| crate::uncertainty::type_b(&scale_spec(&with(a)).unwrap(), 1.0);
    assert_eq!(scale_spec(&with(0.2)).unwrap().appreciation, Some(0.2));
    for ignored in [0.0, -0.2, f64::NAN, f64::INFINITY] {
        assert_eq!(scale_spec(&with(ignored)).unwrap().appreciation, None);
        assert_eq!(u_b(ignored), u_b(0.5));
    }

    let mut bad = fab_scale();
    bad.b_model = "otro".into();
    assert!(scale_spec(&bad).is_err());
}

#[test]
fn compile_formula_rejects_unknown_symbol() {
    let symbols = vec!["l".to_string(), "a".to_string()];
    assert!(compile_formula("l*a", &symbols).is_ok());
    assert!(compile_formula("l*z", &symbols).is_err());
    assert!(compile_formula("(l*a", &symbols).is_err());
}

#[test]
fn an_integer_result_counts_as_a_number() {
    let symbols = vec!["L".to_string()];
    let tree = compile_formula("max(L, 0)", &symbols).unwrap();
    assert_eq!(eval_compiled(&tree, &HashMap::from([("L", -2.0)])), 0.0);
    assert_eq!(eval_compiled(&tree, &HashMap::from([("L", 3.5)])), 3.5);
    let tree = compile_formula("min(L, 5)", &symbols).unwrap();
    assert_eq!(eval_compiled(&tree, &HashMap::from([("L", 9.0)])), 5.0);
}

#[test]
fn integer_literals_divide_as_decimals() {
    let symbols = vec!["L".to_string(), "T1".to_string()];
    let eval = |formula: &str| {
        let tree = compile_formula(formula, &symbols).unwrap();
        eval_compiled(&tree, &HashMap::from([("L", 4.0), ("T1", 3.0)]))
    };
    assert_eq!(eval("1/2"), 0.5);
    assert_eq!(eval("math::pow(L, 1/2)"), 2.0);
    assert_eq!(eval("T1/2"), 1.5);
    assert_eq!(eval("2.5*2"), 5.0);
    assert!((eval("1e-3*2") - 0.002).abs() < 1e-15);
    assert!((eval("2.5E-3*L") - 0.01).abs() < 1e-15);
    assert_eq!(eval("6e+2/L"), 150.0);
    assert!((eval("2*e-1") - (2.0 * std::f64::consts::E - 1.0)).abs() < 1e-12);
    assert!((eval("math::log10(100)") - 2.0).abs() < 1e-12);
}

#[test]
fn compute_propagates_q_l_a_b() {
    let quantities = vec![quantity("l"), quantity("a"), quantity("b")];
    let results = vec![PracticeResult {
        id: "r1".into(),
        practice_id: "p1-estadistica".into(),
        symbol: "Q".into(),
        name: "Area".into(),
        unit: "mm2".into(),
        formula: "l*a + l*b".into(),
        position: 0,
        tolerance: None,
        is_final: false,
        has_uncertainty: true,
        ..Default::default()
    }];
    let measurements = vec![
        measurement("l", &[2.0]),
        measurement("a", &[3.0]),
        measurement("b", &[4.0]),
    ];
    let analysis = compute(
        &quantities,
        &results,
        &HashMap::new(),
        &measurements,
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(analysis.quantities.len(), 3);
    let q_l = &analysis.quantities[0];
    assert_eq!(q_l.symbol, "l");
    assert!(close(q_l.result.mean, 2.0, 1e-12));
    assert!(close(q_l.result.u_c, 0.0, 1e-12));
    assert_eq!(analysis.derived.len(), 1);
    assert!(close(analysis.derived[0].value, 14.0, 1e-9));
    assert!(close(analysis.derived[0].u, 0.0, 1e-9));
}

#[test]
fn compute_propagates_uncertainty_to_measurand() {
    let quantities = vec![quantity("l"), quantity("a"), quantity("b")];
    let results = vec![PracticeResult {
        id: "r1".into(),
        practice_id: "p1-estadistica".into(),
        symbol: "Q".into(),
        name: "Area".into(),
        unit: "mm2".into(),
        formula: "l*a + l*b".into(),
        position: 0,
        tolerance: None,
        is_final: false,
        has_uncertainty: true,
        ..Default::default()
    }];
    let measurements = vec![
        measurement("l", &[9.0, 11.0]),
        measurement("a", &[2.0]),
        measurement("b", &[3.0]),
    ];
    let analysis = compute(
        &quantities,
        &results,
        &HashMap::new(),
        &measurements,
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let q_l = &analysis.quantities[0];
    assert!(close(q_l.result.u_a, 1.0, 1e-12));
    let q = &analysis.derived[0];
    assert!(close(q.value, 50.0, 1e-9));
    assert!(close(q.u, 5.0, 1e-6));
    assert!(close(q.u_expanded, 10.0, 1e-6));
}

#[test]
fn compute_warns_on_missing_readings() {
    let quantities = vec![quantity("l")];
    let analysis = compute(
        &quantities,
        &[],
        &HashMap::new(),
        &[],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(analysis.warnings.len(), 1);
    assert!(analysis.warnings[0].contains("no tiene lecturas"));
}

#[tokio::test]
async fn analyze_uses_type_a_with_replicas() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let measurements = vec![MeasurementInput {
        quantity_id: t_id,
        instrument_id: None,
        scale_id: None,
        values: vec![10.0, 12.0, 11.0],
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }];
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    let q_t = analysis
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap();
    assert_eq!(q_t.result.n, 3);
    assert!(close(q_t.result.mean, 11.0, 1e-12));
    assert!(q_t.result.u_a > 0.0);
}

#[tokio::test]
async fn create_form_submission_persists_and_reads_back() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id,
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: Some(serde_json::json!({ "q1": { "bins": 8, "discarded": [9.9] } })),
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    assert_eq!(detail.entry_mode, "form");
    assert!(detail.analysis.get("quantities").is_some());
    let meta = detail.measurement_meta.expect("meta persistida");
    assert_eq!(meta["q1"]["bins"], 8);
    assert_eq!(meta["q1"]["discarded"][0], 9.9);
}

#[tokio::test]
async fn create_form_submission_trims_and_persists_student_comment() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let mk = |comment: Option<&str>| FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: comment.map(String::from),
        practice_version: None,
    };

    let detail = create_form_submission(&pool, &user, mk(Some("  anduvo mal el generador  ")))
        .await
        .unwrap();
    assert_eq!(
        detail.student_comment.as_deref(),
        Some("anduvo mal el generador")
    );

    let blank = create_form_submission(&pool, &user, mk(Some("   ")))
        .await
        .unwrap();
    assert_eq!(blank.student_comment, None);

    let absent = create_form_submission(&pool, &user, mk(None))
        .await
        .unwrap();
    assert_eq!(absent.student_comment, None);
}

#[tokio::test]
async fn create_form_submission_persists_optional_student_result() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id,
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![db::StudentResultInput {
            symbol: "g1".into(),
            value: 9.8,
            u_expanded: Some(0.1),
        }],
        student_comment: None,
        practice_version: None,
    };
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    assert_eq!(detail.student_results.len(), 1);
    assert_eq!(detail.student_results[0].symbol, "g1");
    assert_eq!(detail.student_results[0].value, 9.8);
}

#[tokio::test]
async fn create_form_submission_rejects_unknown_student_result_symbol() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id,
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![db::StudentResultInput {
            symbol: "no-existe".into(),
            value: 1.0,
            u_expanded: None,
        }],
        student_comment: None,
        practice_version: None,
    };
    let err = create_form_submission(&pool, &user, input)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no-existe"));
}

#[tokio::test]
async fn determination_submission_stores_each_determination_with_its_instrument() {
    let (pool, _dir) = setup_with_course_teacher().await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    crate::instruments::seed_instruments(&pool, &course.id)
        .await
        .unwrap();
    let (instrument_id, scale_id): (String, String) = sqlx::query_as(
        "SELECT s.instrument_id, s.id FROM instrument_scales s \
         JOIN instruments i ON i.id = s.instrument_id \
         WHERE i.quantity = 'tiempo' AND s.unit = 's' LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-estadistica".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vec![],
            given_u: None,
            point_replicas: None,
            operator_replicas: Some(vec![vec![1.0, 1.1], vec![2.0, 2.1, 2.2]]),
            operator_instruments: Some(vec![
                Default::default(),
                crate::computation::InstrumentChoice {
                    instrument_id: Some(instrument_id),
                    scale_id: Some(scale_id.clone()),
                    ..Default::default()
                },
            ]),
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    let rows = db::measurements_for(&pool, &detail.id).await.unwrap();
    let t_rows: Vec<_> = rows.iter().filter(|m| m.quantity_id == t_id).collect();

    assert_eq!(t_rows.len(), 5);
    for (op, expected_n) in [(0i64, 2usize), (1, 3)] {
        let mut reps: Vec<i64> = t_rows
            .iter()
            .filter(|m| m.operator_index == op)
            .map(|m| m.replicate_index)
            .collect();
        reps.sort_unstable();
        assert_eq!(reps, (0..expected_n as i64).collect::<Vec<_>>());
    }
    for m in &t_rows {
        let expected = (m.operator_index == 1).then_some(scale_id.as_str());
        assert_eq!(
            m.scale_id.as_deref(),
            expected,
            "operador {}",
            m.operator_index
        );
    }

    let determinations = detail.analysis["determinations"].as_array().unwrap();
    assert_eq!(determinations.len(), 3);
    let t_of = |k: usize| {
        determinations[k]["quantities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["symbol"] == "T")
            .unwrap()
            .clone()
    };
    assert_eq!(t_of(0)["scale_id"], serde_json::Value::Null);
    assert_eq!(t_of(0)["result"]["u_b"], 0.0);
    assert_eq!(t_of(1)["scale_id"], scale_id.as_str());
    assert!(t_of(1)["result"]["u_b"].as_f64().unwrap() > 0.0);
}

#[tokio::test]
async fn instruments_are_checked_by_quantity_even_without_a_course() {
    let (pool, _dir) = setup_with_course_teacher().await;
    let new_course = |name: &str| {
        db::create_course(
            &pool,
            db::CreateCourse {
                name: name.into(),
                term: "2026".into(),
                institute_id: None,
            },
        )
    };
    let course = new_course("Curso").await.unwrap();
    let other = new_course("Otro").await.unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    for c in [&course.id, &other.id] {
        crate::instruments::seed_instruments(&pool, c)
            .await
            .unwrap();
    }
    let instrument = |course_id: &str, tiempo: bool| {
        let pool = &pool;
        let course_id = course_id.to_string();
        async move {
            let row: (String, String) = sqlx::query_as(
                "SELECT s.instrument_id, s.id FROM instrument_scales s \
                 JOIN instruments i ON i.id = s.instrument_id \
                 WHERE i.course_id = ?1 AND (i.quantity = 'tiempo') = ?2 LIMIT 1",
            )
            .bind(course_id)
            .bind(tiempo)
            .fetch_one(pool)
            .await
            .unwrap();
            row
        }
    };
    let mut def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    let t = def.quantities.iter().position(|q| q.symbol == "T").unwrap();
    let t_id = def.quantities[t].id.clone();
    let measurement = |choice: Option<(String, String)>| {
        let (instrument_id, scale_id) = choice.unzip();
        vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id,
            scale_id,
            values: vec![],
            given_u: None,
            point_replicas: None,
            operator_replicas: Some(vec![vec![1.0, 1.1], vec![2.0, 2.1, 2.2]]),
            operator_instruments: None,
            ..Default::default()
        }]
    };
    let detail = create_form_submission(
        &pool,
        &user,
        FormSubmissionInput {
            course_id: course.id.clone(),
            group_id: group.id.clone(),
            practice_id: "p1-estadistica".into(),
            measurements: measurement(None),
            meta: None,
            subgroup_number: None,
            student_results: vec![],
            student_comment: None,
            practice_version: None,
        },
    )
    .await
    .unwrap();
    sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
        .bind(&detail.id)
        .execute(&pool)
        .await
        .unwrap();
    let edit = |m: Vec<MeasurementInput>| {
        let pool = &pool;
        let id = detail.id.clone();
        async move { update_form_submission(pool, &id, &m, None, None, false).await }
    };
    let name = def.quantities[t].name.clone();
    let foreign_clock = instrument(&other.id, true).await;
    assert_eq!(
        edit(measurement(Some(foreign_clock.clone())))
            .await
            .unwrap_err()
            .to_string(),
        format!("\"{name}\" (T): el instrumento elegido no es de este curso.")
    );
    submission::check_instruments(&pool, None, &def, &measurement(Some(foreign_clock.clone())))
        .await
        .unwrap();
    let wrong = edit(measurement(Some(instrument(&course.id, false).await)))
        .await
        .unwrap_err();
    assert_eq!(
        wrong.to_string(),
        format!("\"{name}\" (T): el instrumento elegido no mide esa magnitud.")
    );

    let mut per_operator = measurement(None);
    per_operator[0].operator_instruments = Some(
        [
            instrument(&course.id, true).await,
            instrument(&course.id, false).await,
        ]
        .map(
            |(instrument_id, scale_id)| crate::computation::InstrumentChoice {
                instrument_id: Some(instrument_id),
                scale_id: Some(scale_id),
                ..Default::default()
            },
        )
        .into(),
    );
    assert_eq!(
        edit(per_operator.clone()).await.unwrap_err().to_string(),
        format!("\"{name}\" (T), Operador 2: el instrumento elegido no mide esa magnitud.")
    );
    let mut unlabeled = def.clone();
    unlabeled.determinations.as_mut().unwrap().label = " ".into();
    assert_eq!(
        submission::check_instruments(&pool, Some(&course.id), &unlabeled, &per_operator)
            .await
            .unwrap_err()
            .to_string(),
        format!("\"{name}\" (T), determinación 2: el instrumento elegido no mide esa magnitud.")
    );

    let (clock, clock_scale) = instrument(&course.id, true).await;
    let mut covered = measurement(Some(instrument(&course.id, false).await));
    covered[0].operator_instruments = Some(vec![
        crate::computation::InstrumentChoice {
            instrument_id: Some(clock),
            scale_id: Some(clock_scale),
            ..Default::default()
        };
        3
    ]);
    submission::check_instruments(&pool, Some(&course.id), &def, &covered)
        .await
        .unwrap();
    covered[0].operator_instruments.as_mut().unwrap().pop();
    submission::check_instruments(&pool, Some(&course.id), &def, &covered)
        .await
        .unwrap();
    covered[0].operator_instruments.as_mut().unwrap().pop();
    assert_eq!(
        submission::check_instruments(&pool, Some(&course.id), &def, &covered)
            .await
            .unwrap_err()
            .to_string(),
        wrong.to_string()
    );
    let choice =
        |(instrument_id, scale_id): (String, String)| crate::computation::InstrumentChoice {
            instrument_id: Some(instrument_id),
            scale_id: Some(scale_id),
            ..Default::default()
        };
    let mut one_empty = measurement(None);
    one_empty[0].operator_replicas = Some(vec![vec![1.0, 1.1], vec![]]);
    one_empty[0].operator_instruments = Some(vec![
        choice(instrument(&course.id, true).await),
        choice(instrument(&course.id, false).await),
    ]);
    submission::check_instruments(&pool, Some(&course.id), &def, &one_empty)
        .await
        .unwrap();

    def.quantities[t].quantity = Some(" Tiempo ".into());
    submission::check_instruments(
        &pool,
        Some(&course.id),
        &def,
        &measurement(Some(instrument(&course.id, true).await)),
    )
    .await
    .unwrap();
    assert_eq!(
        submission::check_instruments(
            &pool,
            Some(&course.id),
            &def,
            &measurement(Some(instrument(&course.id, false).await)),
        )
        .await
        .unwrap_err()
        .to_string(),
        wrong.to_string()
    );
    let stored_clock = measurement(Some(instrument(&course.id, true).await));
    let rename = |from: &'static str, to: &'static str| {
        let pool = &pool;
        let course_id = course.id.clone();
        async move {
            sqlx::query(
                "UPDATE instruments SET quantity = ?1 WHERE quantity = ?2 AND course_id = ?3",
            )
            .bind(to)
            .bind(from)
            .bind(course_id)
            .execute(pool)
            .await
            .unwrap();
        }
    };
    rename("tiempo", "Tiempo").await;
    submission::check_instruments(&pool, Some(&course.id), &def, &stored_clock)
        .await
        .unwrap();
    rename("Tiempo", "tiempo").await;

    let mut no_rows = measurement(Some(instrument(&course.id, false).await));
    no_rows[0].operator_replicas = None;
    submission::check_instruments(&pool, Some(&course.id), &def, &no_rows)
        .await
        .unwrap();
    no_rows[0].values = vec![1.0];
    assert_eq!(
        submission::check_instruments(&pool, Some(&course.id), &def, &no_rows)
            .await
            .unwrap_err()
            .to_string(),
        wrong.to_string()
    );

    for magnitude in [None, Some(String::new())] {
        def.quantities[t].quantity = magnitude;
        submission::check_instruments(
            &pool,
            Some(&course.id),
            &def,
            &measurement(Some(instrument(&course.id, false).await)),
        )
        .await
        .unwrap();
    }
    let err = submission::check_instruments(
        &pool,
        Some(&course.id),
        &def,
        &measurement(Some(foreign_clock)),
    )
    .await
    .unwrap_err();
    assert!(
        err.to_string()
            .ends_with("el instrumento elegido no es de este curso."),
        "{err}"
    );
}

#[tokio::test]
async fn point_based_submission_stores_point_index_per_point() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    crate::practices::set_analysis_kind(&pool, "p1-partes", "curva")
        .await
        .unwrap();
    crate::practices::create_curve(
        &pool,
        "p1-partes",
        crate::practices::CurveInput {
            x_formula: "T1".into(),
            y_formula: "T2".into(),
            x_log: false,
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE practice_quantities SET per_point = 0 \
         WHERE practice_id = 'p1-partes' AND symbol = 'T3'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let qid = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![
            MeasurementInput {
                quantity_id: qid("T1"),
                instrument_id: None,
                scale_id: None,
                values: vec![1.0, 2.0, 3.0],
                given_u: None,
                point_replicas: None,
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            },
            MeasurementInput {
                quantity_id: qid("T3"),
                instrument_id: None,
                scale_id: None,
                values: vec![7.0, 7.1, 7.2, 7.3],
                given_u: None,
                point_replicas: None,
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            },
            MeasurementInput {
                quantity_id: qid("T2"),
                instrument_id: None,
                scale_id: None,
                values: vec![],
                given_u: None,
                point_replicas: Some(vec![vec![4.0, 4.2], vec![5.0, 5.1], vec![6.0, 5.9]]),
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            },
        ],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap();
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    let rows = db::measurements_for(&pool, &detail.id).await.unwrap();

    let mut t_rows: Vec<_> = rows.iter().filter(|m| m.quantity_id == qid("T1")).collect();
    t_rows.sort_by_key(|m| m.point_index);
    assert_eq!(t_rows.len(), 3);
    for (i, m) in t_rows.iter().enumerate() {
        assert_eq!(m.point_index, i as i64);
        assert_eq!(m.replicate_index, 0);
        assert!(close(m.value, (i + 1) as f64, 1e-9));
    }

    let tmed_rows: Vec<_> = rows.iter().filter(|m| m.quantity_id == qid("T2")).collect();
    assert_eq!(tmed_rows.len(), 6);
    assert!(tmed_rows
        .iter()
        .any(|m| m.point_index == 0 && m.replicate_index == 1 && close(m.value, 4.2, 1e-9)));
    assert!(tmed_rows
        .iter()
        .any(|m| m.point_index == 2 && m.replicate_index == 0 && close(m.value, 6.0, 1e-9)));

    let shared: Vec<_> = rows.iter().filter(|m| m.quantity_id == qid("T3")).collect();
    assert_eq!(shared.len(), 4);
    assert!(shared.iter().all(|m| m.point_index == 0));
    let mut reps: Vec<_> = shared.iter().map(|m| m.replicate_index).collect();
    reps.sort();
    assert_eq!(
        reps,
        vec![0, 1, 2, 3],
        "las réplicas de una compartida no son puntos"
    );
}

#[tokio::test]
async fn point_based_submission_stores_variable_replicas_per_point() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    crate::practices::set_analysis_kind(&pool, "p1-partes", "curva")
        .await
        .unwrap();
    crate::practices::create_curve(
        &pool,
        "p1-partes",
        crate::practices::CurveInput {
            x_formula: "T1".into(),
            y_formula: "T2".into(),
            x_log: false,
        },
    )
    .await
    .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let qid = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![
            MeasurementInput {
                quantity_id: qid("T1"),
                instrument_id: None,
                scale_id: None,
                values: vec![1.0, 2.0, 3.0],
                given_u: None,
                point_replicas: None,
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            },
            MeasurementInput {
                quantity_id: qid("T2"),
                instrument_id: None,
                scale_id: None,
                values: vec![],
                given_u: None,
                point_replicas: Some(vec![vec![4.0], vec![5.0, 5.1, 5.2], vec![6.0, 6.1]]),
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            },
        ],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap();
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    let rows = db::measurements_for(&pool, &detail.id).await.unwrap();

    let tmed_rows: Vec<_> = rows.iter().filter(|m| m.quantity_id == qid("T2")).collect();
    assert_eq!(tmed_rows.len(), 6);
    for (point, expected_n) in [(0i64, 1usize), (1, 3), (2, 2)] {
        let mut reps: Vec<i64> = tmed_rows
            .iter()
            .filter(|m| m.point_index == point)
            .map(|m| m.replicate_index)
            .collect();
        reps.sort_unstable();
        assert_eq!(reps.len(), expected_n, "réplicas del punto {point}");
        assert_eq!(reps, (0..expected_n as i64).collect::<Vec<_>>());
    }

    let points = detail.analysis["scatters"][0]["points"].as_array().unwrap();
    assert_eq!(points.len(), 3);
    let y = |i: usize| points[i][1].as_f64().unwrap();
    assert!(close(y(0), 4.0, 1e-9));
    assert!(close(y(1), 5.1, 1e-9));
    assert!(close(y(2), 6.05, 1e-9));
}

#[tokio::test]
async fn update_form_submission_replaces_measurements_and_is_editable() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let mk = |vals: Vec<f64>| FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vals,
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap();
    let created = create_form_submission(&pool, &user, mk(vec![5.0, 5.2, 4.9]))
        .await
        .unwrap();
    assert!(created.can_edit);
    assert!(created.editable_until.is_some());

    let edited = update_form_submission(
        &pool,
        &created.id,
        &mk(vec![10.0, 12.0, 11.0]).measurements,
        None,
        None,
        false,
    )
    .await
    .unwrap();
    let vals: Vec<f64> = edited.measurements.iter().map(|m| m.value).collect();
    assert_eq!(vals, vec![10.0, 12.0, 11.0]);
    let q_t = edited.analysis["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "T1")
        .unwrap();
    assert!((q_t["result"]["mean"].as_f64().unwrap() - 11.0).abs() < 1e-9);
}

#[tokio::test]
async fn cancel_submission_deletes_and_frees_subgroup() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let mk = || FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: Some(1),
        student_results: vec![db::StudentResultInput {
            symbol: "g1".into(),
            value: 9.8,
            u_expanded: Some(0.1),
        }],
        student_comment: Some("un comentario".into()),
        practice_version: None,
    };
    let created = create_form_submission(&pool, &user, mk()).await.unwrap();

    assert_eq!(created.student_results.len(), 1);
    assert_eq!(created.members.len(), 1);

    assert!(db::find_existing_report(&pool, "p1-partes", &group.id, 1)
        .await
        .unwrap()
        .is_some());

    db::delete_submission(&pool, _dir.path(), &created.id, Some(vec![]), None)
        .await
        .unwrap();

    assert!(db::submission_detail(&pool, &created.id)
        .await
        .unwrap()
        .is_none());

    assert!(db::find_existing_report(&pool, "p1-partes", &group.id, 1)
        .await
        .unwrap()
        .is_none());

    let gone = db::delete_submission(&pool, _dir.path(), &created.id, None, None)
        .await
        .unwrap_err();
    assert_eq!(
        gone.downcast_ref::<db::SubmissionConflict>(),
        Some(&db::SubmissionConflict::Gone)
    );

    let recreated = create_form_submission(&pool, &user, mk()).await.unwrap();
    assert_ne!(recreated.id, created.id);
    assert_eq!(recreated.subgroup_number, Some(1));
}

#[tokio::test]
async fn update_form_submission_replaces_student_comment() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let measurements = vec![MeasurementInput {
        quantity_id: t_id,
        instrument_id: None,
        scale_id: None,
        values: vec![5.0, 5.2, 4.9],
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }];
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: measurements.clone(),
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let created = create_form_submission(&pool, &user, input).await.unwrap();
    assert_eq!(created.student_comment, None);

    let edited = update_form_submission(
        &pool,
        &created.id,
        &measurements,
        None,
        Some("faltó una réplica por corte de luz"),
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        edited.student_comment.as_deref(),
        Some("faltó una réplica por corte de luz")
    );

    let cleared = update_form_submission(&pool, &created.id, &measurements, None, None, false)
        .await
        .unwrap();
    assert_eq!(cleared.student_comment, None);
}

#[tokio::test]
async fn analyze_rejects_foreign_quantity_id() {
    let (pool, _dir) = setup().await;
    let measurements = vec![MeasurementInput {
        quantity_id: "no-pertenece".into(),
        instrument_id: None,
        scale_id: None,
        values: vec![1.0],
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }];
    assert!(analyze(&pool, "p1-estadistica", &measurements)
        .await
        .is_err());
}

#[tokio::test]
async fn create_form_submission_rejects_unknown_course_and_rolls_back() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: "curso-fantasma".into(),
        group_id: "grupo-fantasma".into(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id,
            instrument_id: None,
            scale_id: None,
            values: vec![1.0],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let err = create_form_submission(&pool, &user, input)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("el curso o el grupo"), "{err}");
    let subs: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(subs.0, 0);
}

#[tokio::test]
async fn a_student_submits_only_at_their_assigned_subgroup() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let users = db::users(&pool).await.unwrap();
    let by_email = |email: &str| {
        users
            .iter()
            .find(|u| u.email.as_deref() == Some(email))
            .unwrap()
            .clone()
    };
    let student = by_email("estudiante@quantify.local");
    let teacher = by_email("docente@quantify.local");
    db::enroll_course_member(&pool, &course.id, &student.id, &Default::default())
        .await
        .unwrap();
    db::add_group_member(
        &pool,
        &group.id,
        db::AddGroupMember {
            user_id: student.id.clone(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let t_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "T1")
        .unwrap()
        .id
        .clone();
    let mk = |subgroup_number| FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: t_id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vec![5.0, 5.2, 4.9],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }],
        meta: None,
        subgroup_number,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    for table in [0, 5] {
        let err = create_form_submission(&pool, &teacher, mk(Some(table)))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no es válido"), "{err}");
    }
    for table in [None, Some(4)] {
        let err = create_form_submission(&pool, &student, mk(table))
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "No tenés un subgrupo asignado para esta práctica. Pedile al docente que te asigne un subgrupo."
        );
    }
    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(&course.id)
        .execute(&pool)
        .await
        .unwrap();
    let err = db::set_user_default_subgroup(
        &mut pool.acquire().await.unwrap(),
        &student.id,
        &group.id,
        Some(4),
    )
    .await
    .unwrap_err();
    assert_eq!(err.to_string(), db::ARCHIVED_COURSE_STUDENT);
    sqlx::query("UPDATE courses SET active = 1 WHERE id = ?1")
        .bind(&course.id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        db::set_user_default_subgroup(
            &mut pool.acquire().await.unwrap(),
            &student.id,
            &group.id,
            Some(4),
        )
        .await
        .unwrap(),
        db::SubgroupChoice::Saved
    );
    let err = create_form_submission(&pool, &student, mk(Some(3)))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Tu subgrupo asignado para esta práctica es el 4, no el 3. Revisá el subgrupo del formulario y volvé a entregar: lo que cargaste queda guardado como borrador."
    );
    let set_active = |active: bool| {
        sqlx::query("UPDATE courses SET active = ?1 WHERE id = ?2")
            .bind(active)
            .bind(course.id.clone())
            .execute(&pool)
    };
    set_active(false).await.unwrap();
    let err = create_form_submission(&pool, &student, mk(Some(4)))
        .await
        .unwrap_err();
    assert!(
        err.to_string().starts_with("El curso está archivado"),
        "{err}"
    );
    set_active(true).await.unwrap();
    let partner = db::create_user(
        &pool,
        db::CreateUser {
            email: "compa@quantify.local".into(),
            display_name: "Compa".into(),
            role: "estudiante".into(),
            password: "clave-segura".into(),
        },
    )
    .await
    .unwrap();
    db::enroll_course_member(&pool, &course.id, &partner.id, &Default::default())
        .await
        .unwrap();
    db::add_group_member(
        &pool,
        &group.id,
        db::AddGroupMember {
            user_id: partner.id.clone(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        db::set_user_default_subgroup(
            &mut pool.acquire().await.unwrap(),
            &partner.id,
            &group.id,
            Some(4),
        )
        .await
        .unwrap(),
        db::SubgroupChoice::Saved
    );
    sqlx::query(
        "CREATE TRIGGER no_invites BEFORE INSERT ON report_members WHEN NEW.role = 'member' \
         BEGIN SELECT RAISE(ABORT, 'sin invitaciones'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let err = create_form_submission(&pool, &student, mk(Some(4)))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "No se pudo invitar a los integrantes de tu subgrupo, así que la entrega no se guardó. Lo que cargaste queda guardado como borrador: volvé a entregar en un momento."
    );
    let subs: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(subs.0, 0);
    sqlx::query("DROP TRIGGER no_invites")
        .execute(&pool)
        .await
        .unwrap();
    let detail = create_form_submission(&pool, &student, mk(Some(4)))
        .await
        .unwrap();
    assert_eq!(detail.subgroup_number, Some(4));
    let invitations = db::pending_invitations_for(&pool, &partner.id)
        .await
        .unwrap();
    assert_eq!(invitations.len(), 1);
    let err = create_form_submission(&pool, &student, mk(None))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Ya estás en otro informe de esta práctica en el curso: no podés entregarla de nuevo. Lo que cargaste queda guardado como borrador."
    );
    let err = create_form_submission(&pool, &partner, mk(None))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Ya existe un informe para el subgrupo 4 en esta práctica. Si sos parte de ese subgrupo, aceptá la invitación desde tus notificaciones."
    );
}

fn result(symbol: &str, formula: &str) -> PracticeResult {
    PracticeResult {
        id: format!("r-{symbol}"),
        practice_id: "p".into(),
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "u".into(),
        formula: formula.into(),
        position: 0,
        tolerance: None,
        is_final: false,
        has_uncertainty: true,
        ..Default::default()
    }
}

const CAL_X: [f64; 5] = [1.0, 2.0, 3.0, 4.0, 5.0];
const CAL_Y: [f64; 5] = [0.21, 0.39, 0.62, 0.79, 1.02];

fn check_inverse_interpolation(xs: [f64; 5], ys: [f64; 5], sample_readings: &[f64], u_sample: f64) {
    let mut sample = quantity("A_m");
    sample.per_point = false;
    let quantities = vec![quantity("c"), quantity("A"), sample];
    let results = vec![
        result("c_m", "(A_m - intercept)/slope"),
        result("y0", "A_m"),
    ];
    let measurements = vec![
        measurement("c", &xs),
        measurement("A", &ys),
        measurement("A_m", sample_readings),
    ];
    let a = reg(&quantities, &[], &results, "c", "A", &measurements).unwrap();
    let fit = a.regression.unwrap();
    let y0_u = a.derived.iter().find(|d| d.symbol == "y0").unwrap().u;
    assert!(close(y0_u, u_sample, 1e-9));
    let c_m = a.derived.iter().find(|d| d.symbol == "c_m").unwrap();

    let n = xs.len() as f64;
    let mean_x = xs.iter().sum::<f64>() / n;
    let mean_y = ys.iter().sum::<f64>() / n;
    let ss_xx = xs.iter().map(|x| (x - mean_x).powi(2)).sum::<f64>();
    let m = fit.slope;
    let s2 = xs
        .iter()
        .zip(ys)
        .map(|(x, y)| (y - mean_y - m * (x - mean_x)).powi(2))
        .sum::<f64>()
        / (n - 2.0);
    let y0 = sample_readings.iter().sum::<f64>() / sample_readings.len() as f64;
    let textbook = ((u_sample / m).powi(2)
        + s2 / m.powi(2) * (1.0 / n + (y0 - mean_y).powi(2) / (m * m * ss_xx)))
        .sqrt();

    assert!(close(
        c_m.value,
        mean_x + (y0 - mean_y) / m,
        1e-9 * mean_x.max(1.0)
    ));
    assert!(
        close(c_m.u, textbook, 1e-6 * textbook),
        "{} vs {textbook}",
        c_m.u
    );
    if mean_x.abs() > 1.0 {
        let independent = ((u_sample / m).powi(2)
            + (fit.u_intercept / m).powi(2)
            + ((y0 - fit.intercept) / (m * m) * fit.u_slope).powi(2))
        .sqrt();
        assert!((independent - textbook).abs() > 0.1 * textbook);
    }
}

#[test]
fn a_finite_value_with_no_uncertainty_gets_its_own_warning() {
    let mut zero = quantity("z");
    zero.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), zero];
    let results = vec![result("r", "math::sqrt(z)")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("z", &[-0.1, 0.1]),
    ];
    let a = reg(&quantities, &[], &results, "px", "py", &measurements).unwrap();
    let r = a.derived.iter().find(|d| d.symbol == "r").unwrap();
    assert_eq!(r.value, 0.0);
    assert!(!r.u.is_finite());
    assert!(r.nu.is_nan());
    let json = serde_json::to_value(r).unwrap();
    assert!(json["u"].is_null() && json["nu"].is_null());
    let warning = a.warnings.iter().find(|w| w.contains("\"r\"")).unwrap();
    assert!(warning.contains("no se puede calcular"), "{warning}");
    assert!(!warning.contains("division por cero"), "{warning}");
}

#[test]
fn a_tied_maximum_takes_the_uncertainty_of_one_branch_and_warns() {
    let mut d1 = quantity("d1");
    d1.per_point = false;
    let mut d2 = quantity("d2");
    d2.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), d1, d2];
    let results = vec![
        result("r", "max(d1, d2)"),
        result("r2", "max(d2, d1)"),
        result("u2", "d2"),
    ];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("d1", &[12.4, 12.6]),
        measurement("d2", &[12.0, 13.0]),
    ];
    let a = reg(&quantities, &[], &results, "px", "py", &measurements).unwrap();
    let u = |s: &str| a.derived.iter().find(|d| d.symbol == s).unwrap().u;
    assert!(close(u("r"), u("u2"), 1e-12));
    assert!(close(u("r2"), u("u2"), 1e-12));
    let warning = a.warnings.iter().find(|w| w.contains("\"r\"")).unwrap();
    assert!(warning.contains("quiebre"), "{warning}");
}

#[test]
fn a_result_without_uncertainty_does_not_warn_about_it() {
    let mut zero = quantity("z");
    zero.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), zero];
    let mut r = result("r", "math::sqrt(z)");
    r.has_uncertainty = false;
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("z", &[-0.1, 0.1]),
    ];
    let a = reg(&quantities, &[], &[r], "px", "py", &measurements).unwrap();
    assert!(
        a.warnings.iter().all(|w| !w.contains("\"r\"")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn inverse_interpolation_matches_textbook_uncertainty() {
    check_inverse_interpolation(CAL_X, CAL_Y, &[0.55, 0.57, 0.56], 0.01 / 3.0_f64.sqrt());
}

#[test]
fn inverse_interpolation_survives_a_large_x_offset() {
    let xs = CAL_X.map(|x| x + 1e8);
    check_inverse_interpolation(xs, CAL_Y, &[0.55, 0.57, 0.56], 0.01 / 3.0_f64.sqrt());
    check_inverse_interpolation(xs, CAL_Y, &[0.56], 0.0);
}

#[test]
fn inverse_interpolation_with_x_centered_near_zero() {
    let xs = [-2.0, -1.0, 0.0, 1.0, 2.0].map(|x| x + 1e-10);
    let ys = [-0.98, -0.01, 1.02, 1.98, 3.01];
    check_inverse_interpolation(xs, ys, &[2.0], 0.0);
}

#[test]
fn compute_regresion_fits_known_line() {
    let quantities = vec![quantity("px"), quantity("py")];
    let results = vec![result("m", "slope"), result("b0", "intercept")];
    let measurements = vec![
        measurement("px", &[0.0, 1.0, 2.0, 3.0]),
        measurement("py", &[1.0, 3.0, 5.0, 7.0]),
    ];
    let a = reg(&quantities, &[], &results, "px", "py", &measurements).unwrap();
    let reg = a.regression.unwrap();
    assert!(close(reg.slope, 2.0, 1e-9));
    assert!(close(reg.intercept, 1.0, 1e-9));
    assert!(close(reg.r_squared, 1.0, 1e-9));
    assert_eq!(reg.points.len(), 4);
    assert!(close(
        a.derived.iter().find(|d| d.symbol == "m").unwrap().value,
        2.0,
        1e-9
    ));
    assert!(close(
        a.derived.iter().find(|d| d.symbol == "b0").unwrap().value,
        1.0,
        1e-9
    ));
}

#[test]
fn compute_regresion_uses_per_point_intermediate_averaged_over_replicas() {
    let quantities = vec![quantity("V"), quantity("t"), quantity("py")];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p1-estadistica".into(),
        position: 0,
        symbol: "Q".into(),
        name: "Caudal".into(),
        unit: "u".into(),
        formula: "V/t".into(),
        show_live: false,
        on_means: false,
    }];
    let rep = |groups: Vec<Vec<f64>>, id: &str| MeasurementInput {
        quantity_id: id.into(),
        instrument_id: None,
        scale_id: None,
        values: vec![],
        given_u: None,
        point_replicas: Some(groups),
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    };
    let measurements = vec![
        rep(vec![vec![10.0, 10.0], vec![20.0, 20.0]], "q-V"),
        rep(vec![vec![1.0, 2.0], vec![1.0, 2.0]], "q-t"),
        measurement("py", &[100.0, 200.0]),
    ];
    let a = reg(&quantities, &intermediates, &[], "Q", "py", &measurements).unwrap();
    let reg = a.regression.unwrap();
    assert_eq!(reg.points, vec![(7.5, 100.0), (15.0, 200.0)]);
}

fn point_rep(id: &str, groups: Vec<Vec<f64>>) -> MeasurementInput {
    MeasurementInput {
        quantity_id: id.into(),
        instrument_id: None,
        scale_id: None,
        values: vec![],
        given_u: None,
        point_replicas: Some(groups),
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }
}

#[test]
fn intermediate_broadcasts_single_value_magnitudes_over_replicas() {
    let quantities = vec![quantity("h"), quantity("V"), quantity("t"), quantity("py")];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p1-estadistica".into(),
        position: 0,
        symbol: "D".into(),
        name: "D".into(),
        unit: "u".into(),
        formula: "h*V/t".into(),
        show_live: false,
        on_means: false,
    }];
    let measurements = vec![
        measurement("h", &[2.0, 3.0]),
        point_rep("q-V", vec![vec![10.0, 10.0], vec![20.0, 20.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0], vec![1.0, 2.0]]),
        measurement("py", &[100.0, 200.0]),
    ];
    let a = reg(&quantities, &intermediates, &[], "D", "py", &measurements).unwrap();
    assert_eq!(
        a.regression.unwrap().points,
        vec![(15.0, 100.0), (45.0, 200.0)]
    );
}

#[test]
fn intermediate_formula_can_use_constants() {
    let quantities = vec![quantity("r"), quantity("py")];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p1-estadistica".into(),
        position: 0,
        symbol: "A".into(),
        name: "Area".into(),
        unit: "u".into(),
        formula: "pi*r*r".into(),
        show_live: false,
        on_means: false,
    }];
    let measurements = vec![
        measurement("r", &[2.0, 3.0]),
        measurement("py", &[10.0, 20.0]),
    ];
    let a = reg(&quantities, &intermediates, &[], "A", "py", &measurements).unwrap();
    let points = a.regression.unwrap().points;
    assert!(close(points[0].0, std::f64::consts::PI * 4.0, 1e-9));
    assert!(close(points[1].0, std::f64::consts::PI * 9.0, 1e-9));
}

#[test]
fn intermediate_rejects_mismatched_replica_counts() {
    let quantities = vec![quantity("V"), quantity("t"), quantity("py")];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p1-estadistica".into(),
        position: 0,
        symbol: "Q".into(),
        name: "Q".into(),
        unit: "u".into(),
        formula: "V/t".into(),
        show_live: false,
        on_means: false,
    }];
    let measurements = vec![
        point_rep("q-V", vec![vec![10.0, 20.0], vec![10.0, 20.0]]),
        point_rep("q-t", vec![vec![1.0], vec![1.0]]),
        measurement("py", &[100.0, 200.0]),
    ];
    assert!(reg(&quantities, &intermediates, &[], "Q", "py", &measurements).is_err());
}

#[test]
fn intermediate_can_reference_an_earlier_intermediate() {
    let quantities = vec![quantity("V"), quantity("t"), quantity("py")];
    let intermediates = vec![
        PracticeIntermediate {
            id: "i1".into(),
            practice_id: "p1-estadistica".into(),
            position: 0,
            symbol: "Q".into(),
            name: "Q".into(),
            unit: "u".into(),
            formula: "V/t".into(),
            show_live: false,
            on_means: false,
        },
        PracticeIntermediate {
            id: "i2".into(),
            practice_id: "p1-estadistica".into(),
            position: 1,
            symbol: "R".into(),
            name: "R".into(),
            unit: "u".into(),
            formula: "Q*2".into(),
            show_live: false,
            on_means: false,
        },
    ];
    let measurements = vec![
        point_rep("q-V", vec![vec![10.0, 10.0], vec![20.0, 20.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0], vec![1.0, 2.0]]),
        measurement("py", &[100.0, 200.0]),
    ];
    let a = reg(&quantities, &intermediates, &[], "R", "py", &measurements).unwrap();
    assert_eq!(
        a.regression.unwrap().points,
        vec![(15.0, 100.0), (30.0, 200.0)]
    );
}

#[test]
fn compute_regresion_uses_pi_and_sqrt_in_axis_formulas() {
    let quantities = vec![quantity("f"), quantity("a")];
    let results = vec![result("tau", "slope")];
    let measurements = vec![
        measurement("f", &[1.0, 2.0, 3.0]),
        measurement("a", &[4.0, 9.0, 16.0]),
    ];
    let analysis = compute_regresion(
        &quantities,
        &[],
        &results,
        &[],
        &[],
        &HashMap::new(),
        "2*pi*f",
        "math::sqrt(a)",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let reg = analysis.regression.unwrap();
    assert!(close(reg.slope, 1.0 / (2.0 * std::f64::consts::PI), 1e-9));
    assert!(close(reg.intercept, 1.0, 1e-9));
    assert_eq!(reg.x_label, "2*pi*f");
    assert_eq!(reg.y_label, "math::sqrt(a)");
    assert!(close(
        analysis
            .derived
            .iter()
            .find(|d| d.symbol == "tau")
            .unwrap()
            .value,
        1.0 / (2.0 * std::f64::consts::PI),
        1e-9
    ));
}

#[test]
fn compute_regresion_shared_scalar_measurand_and_point_result() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let results = vec![result("m", "slope * c")];
    let point_results = vec![PracticePointResult {
        id: "pr1".into(),
        practice_id: "p".into(),
        position: 0,
        symbol: "Re".into(),
        name: "Reynolds".into(),
        unit: "".into(),
        formula: "px * m".into(),
    }];
    let measurements = vec![
        measurement("px", &[1.0, 2.0]),
        measurement("py", &[2.0, 4.0]),
        measurement("c", &[10.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &results,
        &point_results,
        &[],
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(close(
        a.derived.iter().find(|d| d.symbol == "m").unwrap().value,
        20.0,
        1e-9
    ));
    let re = a.point_results.iter().find(|p| p.symbol == "Re").unwrap();
    assert_eq!(re.values.len(), 2);
    assert!(close(re.values[0], 20.0, 1e-9));
    assert!(close(re.values[1], 40.0, 1e-9));
}

#[test]
fn compute_regresion_aggregates_use_endpoints_measurands_and_chain() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let results = vec![result("m", "slope * c")];
    let agg = |symbol: &str, formula: &str| PracticeAggregate {
        id: format!("a-{symbol}"),
        practice_id: "p".into(),
        position: 0,
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "".into(),
        formula: formula.into(),
        is_final: false,
        has_uncertainty: true,
    };
    let aggregates = vec![
        agg("ep", "px_first + px_last"),
        agg("mid", "px_first2 + px_last2"),
        agg("g", "m + slope"),
        agg("chained", "ep + g"),
    ];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.0, 6.0]),
        measurement("c", &[10.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &results,
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let val = |sym: &str| {
        a.aggregates
            .iter()
            .find(|x| x.symbol == sym)
            .unwrap_or_else(|| panic!("falta agregado {sym}"))
            .value
    };
    assert!(close(val("ep"), 4.0, 1e-9));
    assert!(close(val("mid"), 4.0, 1e-9));
    assert!(close(val("g"), 22.0, 1e-9));
    assert!(close(val("chained"), 26.0, 1e-9));
}

#[test]
fn compute_regresion_aggregate_non_finite_warns() {
    let quantities = vec![quantity("px"), quantity("py")];
    let aggregates = vec![PracticeAggregate {
        id: "a-bad".into(),
        practice_id: "p".into(),
        position: 0,
        symbol: "bad".into(),
        name: "Agregado roto".into(),
        unit: "".into(),
        formula: "1 / (px_first - px_first)".into(),
        is_final: false,
        has_uncertainty: true,
    }];
    let measurements = vec![
        measurement("px", &[1.0, 2.0]),
        measurement("py", &[2.0, 4.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(!a.aggregates[0].value.is_finite());
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("bad") && w.contains("no dio un valor finito")),
        "debe avisar del agregado no finito: {:?}",
        a.warnings
    );
}

#[test]
fn compute_regresion_aggregate_endpoints_use_own_series_not_contexts() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("z")];
    let agg = |symbol: &str, formula: &str| PracticeAggregate {
        id: format!("a-{symbol}"),
        practice_id: "p".into(),
        position: 0,
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "".into(),
        formula: formula.into(),
        is_final: false,
        has_uncertainty: true,
    };
    let aggregates = vec![
        agg("z_end", "z_last"),
        agg("z_end2", "z_last2"),
        agg("z_beg", "z_first"),
        agg("z_beg2", "z_first2"),
    ];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.0, 6.0]),
        measurement("z", &[10.0, 20.0, 30.0, 40.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let val = |sym: &str| {
        a.aggregates
            .iter()
            .find(|x| x.symbol == sym)
            .unwrap_or_else(|| panic!("falta agregado {sym}"))
            .value
    };
    assert!(
        close(val("z_end"), 40.0, 1e-9),
        "z_last debe ser el último de la serie de z"
    );
    assert!(
        close(val("z_end2"), 30.0, 1e-9),
        "z_last2 debe ser el penúltimo de la serie de z"
    );
    assert!(close(val("z_beg"), 10.0, 1e-9));
    assert!(close(val("z_beg2"), 20.0, 1e-9));
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("\"z\"") && w.contains("4 punto") && w.contains("3 del ajuste")),
        "debe avisar del desalineamiento de z: {:?}",
        a.warnings
    );
}

#[test]
fn compute_regresion_aggregate_endpoint_misalignment_warns_only_if_referenced() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("z")];
    let aggregates = vec![PracticeAggregate {
        id: "a-s".into(),
        practice_id: "p".into(),
        position: 0,
        symbol: "s".into(),
        name: "s".into(),
        unit: "".into(),
        formula: "slope".into(),
        is_final: false,
        has_uncertainty: true,
    }];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.0, 6.0]),
        measurement("z", &[10.0, 20.0, 30.0, 40.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        !a.warnings.iter().any(|w| w.contains("\"z\"")),
        "no debe avisar de z si ningún extremo de z se usa: {:?}",
        a.warnings
    );
}

#[test]
fn intermediate_can_use_shared_scalar_across_points() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p".into(),
        position: 0,
        symbol: "D".into(),
        name: "D".into(),
        unit: "u".into(),
        formula: "px/c".into(),
        show_live: false,
        on_means: false,
    }];
    let measurements = vec![
        measurement("px", &[1.0, 2.0]),
        measurement("py", &[1.0, 2.0]),
        measurement("c", &[10.0]),
    ];
    let a = compute_regresion(
        &quantities,
        &intermediates,
        &[],
        &[],
        &[],
        &HashMap::new(),
        "D",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(a.regression.unwrap().points, vec![(0.1, 1.0), (0.2, 2.0)]);
}

#[test]
fn shared_scalar_with_multiple_readings_collapses_to_one_value() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let intermediates = vec![PracticeIntermediate {
        id: "i1".into(),
        practice_id: "p".into(),
        position: 0,
        symbol: "D".into(),
        name: "D".into(),
        unit: "u".into(),
        formula: "px/c".into(),
        show_live: false,
        on_means: false,
    }];
    let measurements = vec![
        measurement("px", &[1.0, 2.0]),
        measurement("py", &[1.0, 2.0]),
        measurement("c", &[10.0, 20.0]),
    ];
    let pts = compute_regresion(
        &quantities,
        &intermediates,
        &[],
        &[],
        &[],
        &HashMap::new(),
        "D",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap()
    .regression
    .unwrap()
    .points;
    assert!(close(pts[0].0, 1.0 / 15.0, 1e-9));
    assert!(close(pts[1].0, 2.0 / 15.0, 1e-9));
}

#[test]
fn compute_regresion_needs_at_least_two_points() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![measurement("px", &[1.0]), measurement("py", &[2.0])];
    assert!(reg(&quantities, &[], &[], "px", "py", &measurements).is_err());
}

#[test]
fn compute_curva_builds_scatter_without_fit() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[4.0, 9.0, 16.0]),
    ];
    let (a, contexts) = compute_curva(
        &quantities,
        &[],
        &[curve("px", "py", false)],
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(contexts.len(), 3);
    assert!(a.regression.is_none());
    assert!(a.derived.is_empty());
    assert_eq!(a.scatters.len(), 1);
    let scatter = &a.scatters[0];
    assert_eq!(scatter.points, vec![(1.0, 4.0), (2.0, 9.0), (3.0, 16.0)]);
    assert_eq!(scatter.x_label, "px");
    assert_eq!(scatter.y_label, "py");
    assert!(!scatter.x_log);
}

#[test]
fn compute_curva_builds_one_scatter_per_curve() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[4.0, 9.0, 16.0]),
    ];
    let (a, _) = compute_curva(
        &quantities,
        &[],
        &[curve("px", "py", false), curve("py", "px", false)],
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(a.scatters.len(), 2);
    assert_eq!(
        a.scatters[0].points,
        vec![(1.0, 4.0), (2.0, 9.0), (3.0, 16.0)]
    );
    assert_eq!(a.scatters[0].x_label, "px");
    assert_eq!(
        a.scatters[1].points,
        vec![(4.0, 1.0), (9.0, 2.0), (16.0, 3.0)]
    );
    assert_eq!(a.scatters[1].x_label, "py");
}

#[test]
fn compute_curva_needs_at_least_two_points() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![measurement("px", &[1.0]), measurement("py", &[2.0])];
    assert!(compute_curva(
        &quantities,
        &[],
        &[curve("px", "py", false)],
        &measurements,
        crate::uncertainty::DEFAULT_K
    )
    .is_err());
}

#[test]
fn compute_curva_rejects_non_positive_x_when_log() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[0.0, 10.0]),
        measurement("py", &[1.0, 2.0]),
    ];
    assert!(compute_curva(
        &quantities,
        &[],
        &[curve("px", "py", true)],
        &measurements,
        crate::uncertainty::DEFAULT_K
    )
    .is_err());
}

#[test]
fn build_points_ignores_quantities_not_in_axes() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("aux")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[4.0, 5.0, 6.0]),
    ];
    let (a, _) = compute_curva(
        &quantities,
        &[],
        &[curve("px", "py", false)],
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(
        a.scatters[0].points,
        vec![(1.0, 4.0), (2.0, 5.0), (3.0, 6.0)]
    );
}

#[test]
fn build_points_averages_per_point_replicas() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0]),
        MeasurementInput {
            quantity_id: "q-py".into(),
            instrument_id: None,
            scale_id: None,
            values: vec![],
            given_u: None,
            point_replicas: Some(vec![vec![3.0, 5.0], vec![8.0, 10.0, 12.0]]),
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        },
    ];
    let a = reg(&quantities, &[], &[], "px", "py", &measurements).unwrap();
    let reg = a.regression.unwrap();
    assert_eq!(reg.points, vec![(1.0, 4.0), (2.0, 10.0)]);
    assert!(close(reg.slope, 6.0, 1e-9));
}

fn measurement_for(
    def: &crate::practices::PracticeDefinition,
    symbol: &str,
    values: &[f64],
) -> MeasurementInput {
    let id = def
        .quantities
        .iter()
        .find(|q| q.symbol == symbol)
        .unwrap()
        .id
        .clone();
    MeasurementInput {
        quantity_id: id,
        instrument_id: None,
        scale_id: None,
        values: values.to_vec(),
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    }
}

#[tokio::test]
async fn seeded_fluidos_1_computes_regression_mu_and_reynolds() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "fluidos-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(def.analysis_kind.as_deref(), Some("regresion_lineal"));
    assert_eq!(def.intermediates.len(), 1, "Q");
    assert_eq!(def.point_results.len(), 1, "Re");
    let id = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let mk = |sym: &str,
              values: Vec<f64>,
              given_u: Option<f64>,
              point_replicas: Option<Vec<Vec<f64>>>| {
        MeasurementInput {
            quantity_id: id(sym),
            instrument_id: None,
            scale_id: None,
            values,
            given_u,
            point_replicas,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }
    };
    let measurements = vec![
        mk("h", vec![0.30, 0.10], None, None),
        mk(
            "V",
            vec![],
            None,
            Some(vec![vec![1e-4, 1e-4], vec![1e-4, 1e-4]]),
        ),
        mk(
            "t",
            vec![],
            None,
            Some(vec![vec![10.0, 10.0], vec![20.0, 20.0]]),
        ),
        mk("R", vec![5e-4], Some(1e-6), None),
        mk("L", vec![0.10], Some(1e-4), None),
        mk("g", vec![9.8], Some(0.01), None),
        mk("rho", vec![1000.0], None, None),
        mk("Temp", vec![20.0], None, None),
    ];
    let a = analyze(&pool, "fluidos-1", &measurements).await.unwrap();
    let reg = a.regression.expect("hay ajuste");
    assert_eq!(reg.points.len(), 2);
    let mu = a.derived.iter().find(|d| d.symbol == "mu").expect("mu");
    assert!(mu.value.is_finite() && mu.value > 0.0);
    let re = a
        .point_results
        .iter()
        .find(|p| p.symbol == "Re")
        .expect("Re");
    assert_eq!(re.values.len(), 2);
    assert!(re.values.iter().all(|v| v.is_finite()));
}

#[tokio::test]
async fn seeded_viscosidad_computes_regression_mu_and_reynolds() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "viscosidad")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(def.analysis_kind.as_deref(), Some("regresion_lineal"));
    let symbols: Vec<&str> = def
        .intermediates
        .iter()
        .map(|i| i.symbol.as_str())
        .collect();
    assert_eq!(symbols, ["v"], "solo la columna en vivo");
    assert!(
        def.intermediates[0].on_means,
        "v = dx/t sobre el tiempo medio, como el eje"
    );
    assert_eq!(def.y_formula.as_deref(), Some("dx/t"));
    assert_eq!(def.point_results.len(), 1, "Re");
    let id = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let mk = |sym: &str,
              values: Vec<f64>,
              given_u: Option<f64>,
              point_replicas: Option<Vec<Vec<f64>>>| {
        MeasurementInput {
            quantity_id: id(sym),
            instrument_id: None,
            scale_id: None,
            values,
            given_u,
            point_replicas,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        }
    };
    let measurements = vec![
        mk("R", vec![1e-3, 2e-3], None, None),
        mk(
            "t",
            vec![],
            None,
            Some(vec![vec![20.0, 20.0, 20.0], vec![5.0, 5.0, 5.0]]),
        ),
        mk("dx", vec![0.20], Some(1e-3), None),
        mk("rho_e", vec![7800.0], None, None),
        mk("rho_f", vec![1260.0], None, None),
        mk("g", vec![9.8], Some(0.01), None),
        mk("Temp", vec![20.0], None, None),
    ];
    let a = analyze(&pool, "viscosidad", &measurements).await.unwrap();
    let reg = a.regression.expect("hay ajuste");
    assert_eq!(reg.points.len(), 2);
    assert!(close(reg.points[0].0, 1e-6, 1e-12));
    assert!(close(reg.points[0].1, 0.01, 1e-9));
    let mu = a.derived.iter().find(|d| d.symbol == "mu").expect("mu");
    assert!(mu.value.is_finite());
    let re = a
        .point_results
        .iter()
        .find(|p| p.symbol == "Re")
        .expect("Re");
    assert_eq!(re.values.len(), 2);
    assert!(re.values.iter().all(|v| v.is_finite()));
}

#[tokio::test]
async fn analyze_routes_curva_to_scatter() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    crate::practices::set_analysis_kind(&pool, "p1-partes", "curva")
        .await
        .unwrap();
    crate::practices::create_curve(
        &pool,
        "p1-partes",
        crate::practices::CurveInput {
            x_formula: "T1".into(),
            y_formula: "T2".into(),
            x_log: false,
        },
    )
    .await
    .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let measurements = vec![
        measurement_for(&def, "T1", &[1.0, 2.0, 3.0]),
        measurement_for(&def, "T2", &[4.0, 5.0, 6.0]),
    ];
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert!(analysis.regression.is_none());
    assert_eq!(analysis.scatters.len(), 1);
    assert_eq!(
        analysis.scatters[0].points,
        vec![(1.0, 4.0), (2.0, 5.0), (3.0, 6.0)]
    );
}

#[tokio::test]
async fn analyze_curva_graphs_each_curve_in_the_list() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    crate::practices::set_analysis_kind(&pool, "p1-partes", "curva")
        .await
        .unwrap();
    crate::practices::create_curve(
        &pool,
        "p1-partes",
        crate::practices::CurveInput {
            x_formula: "T1".into(),
            y_formula: "T2".into(),
            x_log: false,
        },
    )
    .await
    .unwrap();
    crate::practices::create_curve(
        &pool,
        "p1-partes",
        crate::practices::CurveInput {
            x_formula: "T2".into(),
            y_formula: "T1".into(),
            x_log: false,
        },
    )
    .await
    .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let measurements = vec![
        measurement_for(&def, "T1", &[1.0, 2.0, 3.0]),
        measurement_for(&def, "T2", &[4.0, 5.0, 6.0]),
    ];
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert_eq!(analysis.scatters.len(), 2);
    assert_eq!(analysis.scatters[0].x_label, "T1");
    assert_eq!(analysis.scatters[0].y_label, "T2");
    assert_eq!(
        analysis.scatters[0].points,
        vec![(1.0, 4.0), (2.0, 5.0), (3.0, 6.0)]
    );
    assert_eq!(analysis.scatters[1].x_label, "T2");
    assert_eq!(
        analysis.scatters[1].points,
        vec![(4.0, 1.0), (5.0, 2.0), (6.0, 3.0)]
    );
}

#[tokio::test]
async fn analyze_curva_without_curves_errors() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    crate::practices::set_analysis_kind(&pool, "p1-partes", "curva")
        .await
        .unwrap();
    let by_part = analyze(&pool, "p1-partes", &[]).await.unwrap();
    assert!(by_part
        .warnings
        .iter()
        .any(|w| w.contains("No se pudo calcular la parte") && w.contains("curvas")));
    assert!(!by_part.parts.is_empty());

    drop_parts(&pool, "p1-partes").await;
    let result = analyze(&pool, "p1-partes", &[]).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn analyze_ca_rlc_matches_series_rlc_theory() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "ca-rlc")
        .await
        .unwrap()
        .unwrap();
    let omega = 2.0 * std::f64::consts::PI * 1000.0;
    let xl = omega * 0.1;
    let xc = 1.0 / (omega * 1e-6);
    let z = ((100.0f64).powi(2) + (xl - xc).powi(2)).sqrt();
    let i_teo = 5.0 / z;
    let phi_teo = ((xl - xc) / 100.0).atan();
    let sin_r = -phi_teo.sin();
    let sin_c = -(phi_teo + std::f64::consts::FRAC_PI_2).sin();
    let sin_l = (std::f64::consts::FRAC_PI_2 - phi_teo).sin();

    let mut measurements = Vec::new();
    let mut push = |symbol: &str, value: f64| {
        let id = def
            .quantities
            .iter()
            .find(|q| q.symbol == symbol)
            .unwrap()
            .id
            .clone();
        measurements.push(MeasurementInput {
            quantity_id: id,
            instrument_id: None,
            scale_id: None,
            values: vec![value],
            given_u: None,
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        });
    };
    push("R", 100.0);
    push("C", 1e-6);
    push("L", 0.1);
    push("Vg", 5.0);
    push("f_trabajo", 1000.0);
    push("VRpp", 2.0 * i_teo * 100.0);
    push("VCpp", 2.0 * i_teo * xc);
    push("VLpp", 2.0 * i_teo * xl);
    push("a_R", 1.0);
    push("b_R", sin_r);
    push("a_C", 1.0);
    push("b_C", sin_c);
    push("a_L", 1.0);
    push("b_L", sin_l);

    let analysis = analyze(&pool, "ca-rlc", &measurements).await.unwrap();
    let get = |symbol: &str| -> f64 {
        analysis
            .derived
            .iter()
            .find(|d| d.symbol == symbol)
            .unwrap()
            .value
    };

    assert!(close(
        get("f_res"),
        1.0 / (2.0 * std::f64::consts::PI * (0.1f64 * 1e-6).sqrt()),
        1e-6
    ));
    assert!(close(get("I_teo"), i_teo, 1e-9));
    assert!(close(get("VR_teo"), i_teo * 100.0, 1e-9));
    assert!(close(get("VR_exp"), i_teo * 100.0, 1e-9));
    assert!(close(get("VC_teo"), i_teo * xc, 1e-9));
    assert!(close(get("VC_exp"), i_teo * xc, 1e-9));
    assert!(close(get("VL_teo"), i_teo * xl, 1e-9));
    assert!(close(get("VL_exp"), i_teo * xl, 1e-9));
    let to_deg = 180.0 / std::f64::consts::PI;
    assert!(close(get("phiR_teo"), -phi_teo * to_deg, 1e-6));
    assert!(close(get("phiR_exp"), -phi_teo * to_deg, 1e-4));
    assert!(close(
        get("phiC_teo"),
        (-phi_teo - std::f64::consts::FRAC_PI_2) * to_deg,
        1e-6
    ));
    assert!(close(get("phiC_exp"), sin_c.asin() * to_deg, 1e-4));
    assert!(close(
        get("phiL_teo"),
        (-phi_teo + std::f64::consts::FRAC_PI_2) * to_deg,
        1e-6
    ));
    assert!(close(get("phiL_exp"), sin_l.asin() * to_deg, 1e-4));
}

#[tokio::test]
async fn analyze_hidrostatica_torque_cero_avisa_sin_romper_la_serializacion() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "hidrostatica")
        .await
        .unwrap()
        .unwrap();
    let measurements = hidrostatica_input(&def, |symbol, _| {
        def.quantities
            .iter()
            .find(|q| q.symbol == symbol)
            .and_then(|q| q.default_value)
            .unwrap_or(1.0)
    });

    let analysis = analyze(&pool, "hidrostatica", &measurements).await.unwrap();
    let warnings: Vec<&String> = analysis
        .parts
        .iter()
        .flat_map(|p| &p.analysis.warnings)
        .collect();
    assert!(
        warnings.iter().any(|w| w.contains("(rho =")),
        "falta la advertencia de valor no finito para rho: {warnings:?}"
    );
    assert!(
        warnings.iter().any(|w| w.contains("promedio de rho")),
        "falta la advertencia de valor no finito para rho_medio: {warnings:?}"
    );
    assert!(!warnings.iter().any(|w| w.contains("(E =")));
    let found = by_determination(&analysis);
    for symbol in ["rho1", "rho2", "rho3", "rho_medio"] {
        assert!(!found[symbol].is_finite(), "{symbol}");
    }
    let json = serde_json::to_string(&analysis).unwrap();
    assert!(json.contains("rho_medio"));
}

#[tokio::test]
async fn analyze_hidrostatica_matches_arquimedes_and_wilhelmy() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "hidrostatica")
        .await
        .unwrap()
        .unwrap();

    let g_ac = 9.80;
    let m_goma = 12.5;
    let rho_f = 0.998;
    let torque = 1.0 * 3.0 + 2.0 * 7.0;
    let empuje = (torque / 10.0) * g_ac / 1000.0;
    let rho_goma = rho_f * m_goma * 10.0 * 1000.0 / torque;

    let gamma = 0.5 * g_ac * 4.0 * 100.0 / (2.0 * 5.0 * 10.0 * 1000.0);

    let mut measurements = hidrostatica_input(&def, |symbol, _| match symbol {
        "m_goma" => m_goma,
        "rho_f" => rho_f,
        "g_ac" => g_ac,
        "b_E" => 10.0,
        "m_3" => 1.0,
        "m_7" => 2.0,
        "l" => 5.0,
        "d" => 10.0,
        "mw" => 0.5,
        "dw" => 4.0,
        b if b.starts_with('b') => b[1..].parse().unwrap(),
        _ => 0.0,
    });

    db::seed_academic(&pool).await.unwrap();
    crate::instruments::seed_instruments(&pool, "fisica-experimental-i-2026")
        .await
        .unwrap();
    let (instrument_id, scale_id): (String, String) = sqlx::query_as(
        "SELECT instrument_id, id FROM instrument_scales WHERE label = '0.1 g (calibracion 3 %)'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let goma_id = &def
        .quantities
        .iter()
        .find(|q| q.symbol == "m_goma")
        .unwrap()
        .id;
    let goma = measurements
        .iter_mut()
        .find(|m| &m.quantity_id == goma_id)
        .unwrap();
    goma.instrument_id = Some(instrument_id);
    goma.scale_id = Some(scale_id);

    let analysis = analyze(&pool, "hidrostatica", &measurements).await.unwrap();
    let found = by_determination(&analysis);
    let analysis = flattened(analysis);
    let u_b_goma = analysis
        .quantities
        .iter()
        .find(|q| q.symbol == "m_goma")
        .unwrap()
        .result
        .u_b;
    let esperado = ((0.1 / (2.0 * 3f64.sqrt())).powi(2) + (0.03 * m_goma).powi(2)).sqrt();
    assert!(
        close(u_b_goma, esperado, 1e-12),
        "u_B de la balanza sin la calibracion: {u_b_goma} != {esperado}"
    );
    assert!(
        analysis.warnings.is_empty(),
        "no deberia haber advertencias: {:?}",
        analysis.warnings
    );
    let get = |symbol: &str| -> f64 {
        *found
            .get(symbol)
            .unwrap_or_else(|| panic!("falta el mensurando {symbol}"))
    };

    for k in 1..=3 {
        assert!(close(get(&format!("E{k}")), empuje, 1e-12));
        assert!(close(get(&format!("rho{k}")), rho_goma, 1e-12));
        assert!(close(get(&format!("gamma{k}")), gamma, 1e-12));
    }
    assert!(close(get("E_medio"), empuje, 1e-12));
    assert!(close(get("rho_medio"), rho_goma, 1e-12));
    assert!(close(get("gamma_medio"), gamma, 1e-12));
    assert!(rho_goma > rho_f * 1000.0);
}

#[tokio::test]
async fn hidrostatica_un_slot_vacio_no_aporta_incertidumbre_a_su_medida() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "hidrostatica")
        .await
        .unwrap()
        .unwrap();
    db::seed_academic(&pool).await.unwrap();
    crate::instruments::seed_instruments(&pool, "fisica-experimental-i-2026")
        .await
        .unwrap();
    let (instrument_id, scale_id): (String, String) = sqlx::query_as(
        "SELECT instrument_id, id FROM instrument_scales WHERE label = '0.1 g (calibracion 3 %)'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let m8_id = &def
        .quantities
        .iter()
        .find(|q| q.symbol == "m_8")
        .unwrap()
        .id;
    let input = || {
        hidrostatica_input(&def, |symbol, k| match (symbol, k) {
            ("m_goma", _) => 12.5,
            ("rho_f", _) => 0.998,
            ("g_ac", _) => 9.8,
            ("b_E", _) => 10.0,
            ("m_3", _) => 1.0,
            ("m_7", 1 | 3) => 2.0,
            ("m_8", 2) => 2.0,
            ("l", _) => 5.0,
            ("d", _) => 10.0,
            ("mw", _) => 0.5,
            ("dw", _) => 4.0,
            (b, _) if b.starts_with('b') => b[1..].parse().unwrap(),
            _ => 0.0,
        })
    };
    let u_of = |analysis: &FormAnalysis, symbol: &str, k: usize| -> f64 {
        analysis
            .parts
            .iter()
            .flat_map(|p| p.analysis.determinations.get(k))
            .flat_map(|d| &d.derived)
            .find(|d| d.symbol == symbol)
            .unwrap()
            .u
    };

    let with_m8 = |choices: Vec<Option<(&str, &str)>>| {
        let mut measurements = input();
        let m8 = measurements
            .iter_mut()
            .find(|m| &m.quantity_id == m8_id)
            .unwrap();
        m8.operator_instruments = Some(
            choices
                .into_iter()
                .map(|c| crate::computation::InstrumentChoice {
                    instrument_id: c.map(|(i, _)| i.into()),
                    scale_id: c.map(|(_, s)| s.into()),
                    ..Default::default()
                })
                .collect(),
        );
        measurements
    };
    let balanza = Some((instrument_id.as_str(), scale_id.as_str()));
    let sin_balanza = analyze(&pool, "hidrostatica", &input()).await.unwrap();
    let con_balanza = analyze(&pool, "hidrostatica", &with_m8(vec![None, balanza, None]))
        .await
        .unwrap();
    let en_todas = analyze(&pool, "hidrostatica", &with_m8(vec![balanza; 3]))
        .await
        .unwrap();

    assert!(u_of(&con_balanza, "E", 1) > u_of(&sin_balanza, "E", 1));
    assert!(
        u_of(&en_todas, "E", 0) > u_of(&sin_balanza, "E", 0),
        "una lectura de 0 con instrumento conserva su incertidumbre"
    );
    for k in [0, 2] {
        assert_eq!(
            u_of(&con_balanza, "E", k),
            u_of(&sin_balanza, "E", k),
            "medida {}",
            k + 1
        );
        assert_eq!(
            u_of(&con_balanza, "rho", k),
            u_of(&sin_balanza, "rho", k),
            "medida {}",
            k + 1
        );
    }
}

#[tokio::test]
async fn analyze_rejects_a_slot_outside_the_balance() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "hidrostatica")
        .await
        .unwrap()
        .unwrap();
    let dw = def.quantities.iter().find(|q| q.symbol == "dw").unwrap();
    assert_eq!(dw.slot_count, Some(9));
    let with_value = |value: f64| {
        vec![MeasurementInput {
            quantity_id: dw.id.clone(),
            instrument_id: None,
            scale_id: None,
            values: vec![],
            given_u: None,
            point_replicas: None,
            operator_replicas: Some(vec![vec![4.0], vec![value], vec![4.0]]),
            operator_instruments: None,
            ..Default::default()
        }]
    };
    for bad in [0.0, 4.5, 10.0] {
        let err = analyze(&pool, "hidrostatica", &with_value(bad))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("entero de 1 a 9"), "{bad}: {err}");
    }
    assert!(analyze(&pool, "hidrostatica", &with_value(4.0))
        .await
        .is_ok());
}

#[tokio::test]
async fn analyze_validates_the_instruments_per_determination() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "hidrostatica")
        .await
        .unwrap()
        .unwrap();
    let id_of = |symbol: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == symbol)
            .unwrap()
            .id
            .clone()
    };
    db::seed_academic(&pool).await.unwrap();
    crate::instruments::seed_instruments(&pool, "fisica-experimental-i-2026")
        .await
        .unwrap();
    let (instrument_id, scale_id): (String, String) = sqlx::query_as(
        "SELECT instrument_id, id FROM instrument_scales WHERE label = '0.1 g (calibracion 3 %)'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let with = |shared: Option<&str>, groups: usize, instruments: usize| {
        vec![MeasurementInput {
            quantity_id: id_of("m_8"),
            instrument_id: shared.map(|_| instrument_id.clone()),
            scale_id: shared.map(Into::into),
            values: vec![],
            given_u: None,
            point_replicas: None,
            operator_replicas: Some(vec![vec![2.0]; groups]),
            operator_instruments: Some(vec![Default::default(); instruments]),
            ..Default::default()
        }]
    };
    let m8 = |instruments: usize| with(None, 3, instruments);
    let err_of = |measurements: Vec<MeasurementInput>| {
        let pool = pool.clone();
        async move {
            analyze(&pool, "hidrostatica", &measurements)
                .await
                .unwrap_err()
                .to_string()
        }
    };

    assert!(analyze(&pool, "hidrostatica", &m8(3)).await.is_ok());
    let partial = analyze(&pool, "hidrostatica", &with(Some(&scale_id), 1, 1))
        .await
        .unwrap();
    assert!(
        !partial.warnings.iter().any(|w| w.contains("no existe")),
        "las medidas sin instrumento propio usan el compartido: {:?}",
        partial.warnings
    );
    let err = err_of(with(Some("escala-borrada"), 3, 3)).await;
    assert!(err.contains("la escala seleccionada no existe"), "{err}");
    let err = err_of(m8(4)).await;
    assert!(
        err.contains("instrumentos para más determinaciones"),
        "{err}"
    );

    let given = vec![MeasurementInput {
        quantity_id: id_of("b_E"),
        instrument_id: None,
        scale_id: None,
        values: vec![10.0],
        given_u: None,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: Some(vec![]),
        ..Default::default()
    }];
    let err = err_of(given).await;
    assert!(
        err.contains("no lleva un instrumento por determinación"),
        "{err}"
    );

    let grouped = vec![MeasurementInput {
        quantity_id: id_of("m_goma"),
        instrument_id: None,
        scale_id: None,
        values: vec![],
        given_u: None,
        point_replicas: None,
        operator_replicas: Some(vec![vec![12.5], vec![12.6]]),
        operator_instruments: None,
        ..Default::default()
    }];
    let err = err_of(grouped).await;
    assert!(err.contains("no se carga por determinación"), "{err}");
}

#[test]
fn compute_skips_a_result_it_cannot_evaluate_and_keeps_the_rest() {
    let quantities = vec![quantity("l"), quantity("a")];
    let results = vec![result("ok", "l*a"), result("roto", "l*zzz")];
    let measurements = vec![measurement("l", &[2.0]), measurement("a", &[3.0])];
    let analysis = compute(
        &quantities,
        &results,
        &HashMap::new(),
        &measurements,
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let symbols: Vec<&str> = analysis.derived.iter().map(|d| d.symbol.as_str()).collect();
    assert_eq!(symbols, ["ok"]);
    assert!(analysis
        .warnings
        .iter()
        .any(|w| w.contains("roto") && w.contains("zzz")));
}

#[test]
fn a_point_result_that_uses_a_skipped_result_is_skipped_too() {
    let quantities = vec![quantity("f"), quantity("a")];
    let results = vec![result("tau", "slope * zzz")];
    let point_results = vec![PracticePointResult {
        id: "pr".into(),
        practice_id: "p1-estadistica".into(),
        position: 0,
        symbol: "w".into(),
        name: "w".into(),
        unit: "".into(),
        formula: "f * tau".into(),
    }];
    let measurements = vec![
        measurement("f", &[1.0, 2.0, 3.0]),
        measurement("a", &[4.0, 9.0, 16.0]),
    ];
    let analysis = compute_regresion(
        &quantities,
        &[],
        &results,
        &point_results,
        &[],
        &HashMap::new(),
        "f",
        "a",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(analysis.derived.is_empty());
    assert!(analysis.point_results.is_empty());
    assert!(analysis.warnings.iter().any(|w| w.contains("tau")));
    assert!(analysis
        .warnings
        .iter()
        .any(|w| w.contains("derivada por punto w")));
}

#[test]
fn chained_results_propagate_against_the_inputs() {
    let x = PracticeQuantity {
        per_point: false,
        ..quantity("x")
    };
    let results = vec![
        result("S", "A + B"),
        result("A", "2*x"),
        result("B", "3*x"),
        result("E", "5*x"),
    ];
    let a = compute(
        &[x],
        &results,
        &HashMap::new(),
        &[measurement("x", &[1.0, 2.0, 3.0])],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let by = |s: &str| a.derived.iter().find(|d| d.symbol == s).unwrap();
    assert!(close(by("S").value, by("E").value, 1e-9));
    assert!(close(by("S").u, by("E").u, 1e-12));
    assert!(by("S").u > (by("A").u.powi(2) + by("B").u.powi(2)).sqrt() + 1e-6);
    let order: Vec<&str> = a.derived.iter().map(|d| d.symbol.as_str()).collect();
    assert_eq!(order, ["S", "A", "B", "E"]);
}

#[test]
fn a_cycle_skips_its_results_with_a_warning() {
    let x = PracticeQuantity {
        per_point: false,
        ..quantity("x")
    };
    let results = vec![
        result("A", "B + x"),
        result("B", "A*2"),
        result("C", "B + 1"),
        result("D", "x*2"),
    ];
    let a = compute(
        &[x],
        &results,
        &HashMap::new(),
        &[measurement("x", &[1.0, 2.0])],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let symbols: Vec<&str> = a.derived.iter().map(|d| d.symbol.as_str()).collect();
    assert_eq!(symbols, ["D"]);
    assert_eq!(
        a.warnings
            .iter()
            .filter(|w| w.contains("depende de sí mismo"))
            .count(),
        3
    );
}

#[tokio::test]
async fn curve_results_chain_and_skip_what_depends_on_series_values() {
    let (pool, _dir) = setup().await;
    let input = |symbol: &str, formula: &str| crate::practices::ResultInput {
        display_symbol: None,
        compare_with: None,
        tails: None,
        tolerance_u: None,
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "u".into(),
        formula: formula.into(),
        tolerance: None,
        is_final: false,
        has_uncertainty: true,
    };
    for (symbol, formula) in [
        ("A", "f*2"),
        ("B", "A*3"),
        ("D", "E + 1"),
        ("E", "fpasaje*2"),
    ] {
        crate::practices::create_result(&pool, "filtros", input(symbol, formula), None)
            .await
            .unwrap();
    }
    let def = crate::practices::definition(&pool, "filtros")
        .await
        .unwrap()
        .unwrap();
    let golden: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/golden/filtros.input.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let measurements: Vec<MeasurementInput> = golden["measurements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| MeasurementInput {
            quantity_id: def
                .quantities
                .iter()
                .find(|q| q.symbol == m["symbol"].as_str().unwrap())
                .unwrap()
                .id
                .clone(),
            instrument_id: None,
            scale_id: None,
            values: serde_json::from_value(m["values"].clone()).unwrap_or_default(),
            given_u: m["given_u"].as_f64(),
            point_replicas: None,
            operator_replicas: None,
            operator_instruments: None,
            ..Default::default()
        })
        .collect();
    let a = analyze(&pool, "filtros", &measurements).await.unwrap();
    let derived = |s: &str| a.derived.iter().find(|d| d.symbol == s);
    assert!(derived("A").is_none() && derived("B").is_none());
    let fpasaje = derived("fpasaje").unwrap().value;
    assert!(close(derived("E").unwrap().value, 2.0 * fpasaje, 1e-9));
    assert!(close(
        derived("D").unwrap().value,
        2.0 * fpasaje + 1.0,
        1e-9
    ));
    let warned = |symbol: &str, text: &str| {
        a.warnings
            .iter()
            .any(|w| w.contains(&format!("mensurando {symbol}:")) && w.contains(text))
    };
    assert!(warned("A", "\"f\""), "{:?}", a.warnings);
    assert!(warned("B", "no se pudo calcular"), "{:?}", a.warnings);
}

fn derived_value(analysis: &serde_json::Value, symbol: &str) -> Option<f64> {
    let own = analysis["derived"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["symbol"] == symbol)
        .and_then(|d| d["value"].as_f64());
    own.or_else(|| {
        analysis["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|p| derived_value(&p["analysis"], symbol))
    })
}

#[tokio::test]
async fn editing_a_published_practice_does_not_change_old_submissions() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let id = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let m = |sym: &str, values: Vec<f64>, given_u: Option<f64>| MeasurementInput {
        quantity_id: id(sym),
        instrument_id: None,
        scale_id: None,
        values,
        given_u,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    };
    let measurements = vec![
        m("L", vec![1.0], Some(0.002)),
        m("t_med", vec![2.0], Some(0.0)),
        m("T1", vec![2.0, 2.02, 1.98], None),
    ];
    let mk = || FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: measurements.clone(),
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let old = create_form_submission(&pool, &user, mk()).await.unwrap();
    let old_g1 = derived_value(&old.analysis, "g1").unwrap();

    sqlx::query(
        "UPDATE practice_results SET formula = '2*(' || formula || ')', tolerance = 5 \
         WHERE practice_id = 'p1-partes' AND symbol = 'g1'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let edited = update_form_submission(&pool, &old.id, &measurements, None, None, false)
        .await
        .unwrap();
    assert!((derived_value(&edited.analysis, "g1").unwrap() - old_g1).abs() < 1e-12);
    assert!(!edited.result_tolerances.contains_key("g1"));
    let old_def = crate::practices::submission_definition(&pool, &old.id)
        .await
        .unwrap()
        .unwrap();
    let old_formula = &old_def
        .results
        .iter()
        .find(|r| r.symbol == "g1")
        .unwrap()
        .formula;
    assert!(!old_formula.starts_with("2*("), "{old_formula}");

    let v2 = crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap()
        .unwrap();
    let new = create_form_submission(&pool, &user, mk()).await.unwrap();
    assert!((derived_value(&new.analysis, "g1").unwrap() - 2.0 * old_g1).abs() < 1e-9);
    assert_eq!(new.result_tolerances.get("g1"), Some(&5.0));
    let versions: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT id, practice_version_id FROM submissions WHERE id IN (?1, ?2)")
            .bind(&old.id)
            .bind(&new.id)
            .fetch_all(&pool)
            .await
            .unwrap();
    let version_of = |sid: &str| versions.iter().find(|(s, _)| s == sid).unwrap().1.clone();
    assert_eq!(version_of(&new.id).as_deref(), Some(v2.id.as_str()));
    assert_ne!(version_of(&old.id), version_of(&new.id));

    for stale in [1, 99] {
        let err = create_form_submission(
            &pool,
            &user,
            FormSubmissionInput {
                practice_version: Some(stale),
                ..mk()
            },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("recargá"), "{err}");
    }
    let current_form = create_form_submission(
        &pool,
        &user,
        FormSubmissionInput {
            practice_version: Some(v2.number),
            ..mk()
        },
    )
    .await
    .unwrap();
    assert!((derived_value(&current_form.analysis, "g1").unwrap() - 2.0 * old_g1).abs() < 1e-9);
}

#[tokio::test]
async fn version_one_links_the_submissions_without_a_version() {
    let (pool, _dir) = setup().await;
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM practice_versions WHERE practice_id = 'p1-estadistica'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    db::seed_academic(&pool).await.unwrap();
    db::seed_submissions(&pool).await.unwrap();
    let (seeded,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(seeded > 0);
    for sql in [
        "UPDATE submissions SET practice_version_id = NULL WHERE practice_id = 'p1-estadistica'",
        "UPDATE practices SET current_version_id = NULL WHERE id = 'p1-estadistica'",
        "DELETE FROM practice_versions WHERE practice_id = 'p1-estadistica'",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    crate::practices::ensure_versions(&pool).await.unwrap();
    crate::practices::ensure_versions(&pool).await.unwrap();
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM practice_versions WHERE practice_id = 'p1-estadistica'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    let (unlinked,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM submissions WHERE practice_version_id IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unlinked, 0);
    let published = crate::practices::published_definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(published.current_version, Some(1));
}

#[tokio::test]
async fn a_practice_without_a_published_version_rejects_submissions() {
    let (pool, _dir) = setup_with_course_teacher().await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let teacher = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    sqlx::query("UPDATE practices SET current_version_id = NULL WHERE id = 'p1-estadistica'")
        .execute(&pool)
        .await
        .unwrap();
    let err = create_form_submission(
        &pool,
        &teacher,
        FormSubmissionInput {
            course_id: course.id.clone(),
            group_id: group.id.clone(),
            practice_id: "p1-estadistica".into(),
            measurements: vec![],
            meta: None,
            subgroup_number: None,
            student_results: vec![],
            student_comment: None,
            practice_version: None,
        },
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("versión publicada"), "{err}");
}

#[tokio::test]
async fn a_retired_quantity_stays_in_the_submissions_that_used_it() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let practice = "p1-partes";
    let def = crate::practices::definition(&pool, practice)
        .await
        .unwrap()
        .unwrap();
    let id = |sym: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == sym)
            .unwrap()
            .id
            .clone()
    };
    let m = |sym: &str, values: Vec<f64>, given_u: Option<f64>| MeasurementInput {
        quantity_id: id(sym),
        instrument_id: None,
        scale_id: None,
        values,
        given_u,
        point_replicas: None,
        operator_replicas: None,
        operator_instruments: None,
        ..Default::default()
    };
    let measurements = vec![
        m("L", vec![1.0], Some(0.002)),
        m("t_med", vec![2.0], Some(0.0)),
        m("T1", vec![2.0, 2.02, 1.98], None),
        m("T2", vec![2.1, 2.12, 2.08], None),
    ];
    let mk = |measurements: Vec<MeasurementInput>| FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: practice.into(),
        measurements,
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let old = create_form_submission(&pool, &user, mk(measurements.clone()))
        .await
        .unwrap();
    let old_g2 = derived_value(&old.analysis, "g2").unwrap();

    sqlx::query("DELETE FROM practice_results WHERE practice_id = ?1 AND formula LIKE '%T2%'")
        .bind(practice)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        crate::practices::remove_quantity(&pool, practice, &id("T2"))
            .await
            .unwrap(),
        crate::practices::QuantityRemoval::Retired
    );
    let on_current_version = create_form_submission(&pool, &user, mk(measurements.clone()))
        .await
        .unwrap();
    assert!((derived_value(&on_current_version.analysis, "g2").unwrap() - old_g2).abs() < 1e-12);

    crate::practices::publish_version(&pool, practice, None)
        .await
        .unwrap();
    let edited = update_form_submission(&pool, &old.id, &measurements, None, None, false)
        .await
        .unwrap();
    assert!((derived_value(&edited.analysis, "g2").unwrap() - old_g2).abs() < 1e-12);
    assert!(edited
        .measurements
        .iter()
        .any(|x| x.quantity_id == id("T2")));
    let old_def = crate::practices::submission_definition(&pool, &old.id)
        .await
        .unwrap()
        .unwrap();
    assert!(old_def
        .quantities
        .iter()
        .any(|q| q.id == id("T2") && q.symbol == "T2"));

    let err = create_form_submission(&pool, &user, mk(measurements.clone()))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no corresponde"), "{err}");
    let without_t2: Vec<MeasurementInput> = measurements
        .iter()
        .filter(|x| x.quantity_id != id("T2"))
        .cloned()
        .collect();
    create_form_submission(&pool, &user, mk(without_t2))
        .await
        .unwrap();
}

#[test]
fn live_values_match_what_the_fit_uses_from_a_single_point() {
    let quantities = vec![quantity("h"), quantity("V"), quantity("t")];
    let intermediate = |symbol: &str, formula: &str, show_live| PracticeIntermediate {
        symbol: symbol.into(),
        formula: formula.into(),
        show_live,
        ..Default::default()
    };
    let intermediates = vec![
        intermediate("Q", "V/t", true),
        intermediate("Q2", "Q*h", false),
        intermediate("Qh", "Q2/h", true),
        intermediate("Qsq", "Q*Q", true),
    ];
    let measurements = vec![
        measurement("h", &[2.0]),
        point_rep("q-V", vec![vec![10.0, 10.0]]),
        point_rep("q-t", vec![vec![1.0, 0.0]]),
    ];
    let rows = live_values(&quantities, &intermediates, &measurements).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        vec![
            LiveValue {
                symbol: "Q".into(),
                replicas: vec![Some(10.0), None],
                mean: None,
            },
            LiveValue {
                symbol: "Qh".into(),
                replicas: vec![Some(10.0), None],
                mean: None,
            },
            LiveValue {
                symbol: "Qsq".into(),
                replicas: vec![Some(100.0), None],
                mean: None,
            },
        ]
    );

    let measurements = vec![
        measurement("h", &[2.0]),
        point_rep("q-V", vec![vec![10.0, 10.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0]]),
    ];
    let rows = live_values(&quantities, &intermediates, &measurements).unwrap();
    assert_eq!(rows[0][0].replicas, vec![Some(10.0), Some(5.0)]);
    assert_eq!(rows[0][0].mean, Some(7.5));
    assert_eq!(rows[0][1].replicas, vec![Some(10.0), Some(5.0)]);
    assert_eq!(rows[0][2].replicas, vec![Some(100.0), Some(25.0)]);
    assert_eq!(rows[0][2].mean, Some(62.5));
}

#[test]
fn an_intermediate_on_means_applies_its_formula_to_the_point_means() {
    let mut dx = quantity("dx");
    dx.per_point = false;
    let quantities = vec![quantity("R"), quantity("t"), dx];
    let v = PracticeIntermediate {
        symbol: "v".into(),
        formula: "dx/t".into(),
        show_live: true,
        on_means: true,
        ..Default::default()
    };
    let measurements = vec![
        measurement("R", &[1.0, 2.0]),
        point_rep(
            "q-t",
            vec![vec![1.0, 2.0, 3.0, 4.0, 5.0], vec![2.0, 2.0, 2.0, 2.0, 2.0]],
        ),
        measurement("dx", &[0.2]),
    ];
    let rows = live_values(&quantities, std::slice::from_ref(&v), &measurements).unwrap();
    assert_eq!(rows[0][0].replicas, vec![Some(0.2 / 3.0)]);
    assert_eq!(rows[1][0].mean, Some(0.1));

    let with_v = reg(
        &quantities,
        std::slice::from_ref(&v),
        &[],
        "R",
        "v",
        &measurements,
    )
    .unwrap();
    let direct = reg(&quantities, &[], &[], "R", "dx/t", &measurements).unwrap();
    let points = with_v.regression.unwrap().points;
    assert_eq!(points, direct.regression.unwrap().points);
    assert_eq!(points[0].1, rows[0][0].mean.unwrap());
}

#[test]
fn chained_intermediates_use_the_earlier_one_replica_by_replica_in_the_fit() {
    let quantities = vec![quantity("V"), quantity("t"), quantity("py")];
    let intermediate = |symbol: &str, formula: &str| PracticeIntermediate {
        symbol: symbol.into(),
        formula: formula.into(),
        ..Default::default()
    };
    let intermediates = vec![intermediate("Q", "V/t"), intermediate("Qsq", "Q*Q")];
    let measurements = vec![
        point_rep("q-V", vec![vec![10.0, 10.0], vec![20.0, 20.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0], vec![1.0, 2.0]]),
        measurement("py", &[100.0, 200.0]),
    ];
    let a = reg(&quantities, &intermediates, &[], "Qsq", "py", &measurements).unwrap();
    assert_eq!(
        a.regression.unwrap().points,
        vec![(62.5, 100.0), (250.0, 200.0)]
    );
}

fn det_result(symbol: &str, formula: &str) -> PracticeResult {
    PracticeResult {
        id: format!("r-{symbol}"),
        practice_id: "p".into(),
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "u".into(),
        formula: formula.into(),
        has_uncertainty: true,
        ..Default::default()
    }
}

fn determinations(average: bool) -> crate::practices::Determinations {
    crate::practices::Determinations {
        count: 3,
        label: "Medida".into(),
        average,
        display: Default::default(),
    }
}

#[test]
fn determinations_match_separate_symbols_and_a_hand_written_average() {
    let mut l = quantity("L");
    l.repeated = false;
    let mut t = quantity("T");
    t.per_determination = true;
    let replicas = vec![
        vec![2.0, 2.02, 1.98],
        vec![2.01, 1.99],
        vec![2.05, 1.95, 2.0],
    ];
    let measurements = vec![
        MeasurementInput {
            operator_replicas: Some(replicas.clone()),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        },
        measurement("L", &[1.0, 1.02, 0.98]),
    ];
    let results = vec![det_result("g", "4*pi^2*L/T^2"), det_result("doble", "2*L")];
    let d = determinations(true);
    let a = compute(
        &[l.clone(), t],
        &results,
        &HashMap::new(),
        &measurements,
        Some(&d),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();

    let separate_quantities = vec![l, quantity("T1"), quantity("T2"), quantity("T3")];
    let mut separate_measurements = vec![measurement("L", &[1.0, 1.02, 0.98])];
    for (k, values) in replicas.iter().enumerate() {
        separate_measurements.push(measurement(&format!("T{}", k + 1), values));
    }
    let separate_results = vec![
        det_result("g1", "4*pi^2*L/T1^2"),
        det_result("g2", "4*pi^2*L/T2^2"),
        det_result("g3", "4*pi^2*L/T3^2"),
        det_result("g_medio", "(g1 + g2 + g3)/3"),
    ];
    let s = compute(
        &separate_quantities,
        &separate_results,
        &HashMap::new(),
        &separate_measurements,
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let by_symbol = |list: &[DerivedComputation], symbol: &str| {
        let d = list.iter().find(|d| d.symbol == symbol).unwrap();
        (d.value, d.u)
    };

    assert_eq!(a.determinations.len(), 3);
    assert_eq!(a.determinations[1].label, "Medida 2");
    for (k, det) in a.determinations.iter().enumerate() {
        assert_eq!(det.quantities.len(), 1);
        assert_eq!(det.derived.len(), 1);
        let (value, u) = by_symbol(&det.derived, "g");
        let (expected, expected_u) = by_symbol(&s.derived, &format!("g{}", k + 1));
        assert!(
            close(value, expected, 1e-9 * expected),
            "g de la medida {}",
            k + 1
        );
        assert!(
            close(u, expected_u, 1e-9 * expected_u),
            "u(g) de la medida {}",
            k + 1
        );
        assert_eq!(det.derived[0].formula, "4*pi^2*L/T^2");
        let dof = (replicas[k].len() - 1) as f64;
        assert!(close(det.quantities[0].result.nu, dof, 1e-12));
        let separate_nu = s.derived.iter().find(|d| d.symbol == format!("g{}", k + 1));
        let expected_nu = separate_nu.unwrap().nu;
        assert!(close(det.derived[0].nu, expected_nu, 1e-6 * expected_nu));
        assert!(det.derived[0].nu.is_finite());
        let json = serde_json::to_value(det).unwrap();
        assert!(json["derived"][0]["nu"].is_number());
    }
    let g_medio_nu =
        |list: &[DerivedComputation]| list.iter().find(|d| d.symbol == "g_medio").unwrap().nu;
    assert!(close(
        g_medio_nu(&a.derived),
        g_medio_nu(&s.derived),
        1e-6 * g_medio_nu(&s.derived)
    ));
    let (value, u) = by_symbol(&a.derived, "g_medio");
    let (expected, expected_u) = by_symbol(&s.derived, "g_medio");
    assert!(close(value, expected, 1e-9 * expected));
    assert!(close(u, expected_u, 1e-9 * expected_u));
    assert_eq!(
        a.derived.iter().filter(|d| d.symbol == "doble").count(),
        1,
        "un resultado común sale una sola vez"
    );
    assert_eq!(a.quantities.len(), 1);

    let without_average = compute(
        &[quantity("L"), {
            let mut t = quantity("T");
            t.per_determination = true;
            t
        }],
        &results,
        &HashMap::new(),
        &measurements,
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(!without_average
        .derived
        .iter()
        .any(|d| d.symbol == "g_medio"));
}

#[test]
fn an_empty_determination_warns_with_its_label() {
    let mut t = quantity("T");
    t.per_determination = true;
    let measurements = vec![MeasurementInput {
        operator_replicas: Some(
            (1..=12)
                .map(|k| if k == 12 { vec![] } else { vec![k as f64] })
                .collect(),
        ),
        ..measurement("T", &[])
    }];
    let a = compute(
        &[t],
        &[det_result("f", "1/T")],
        &HashMap::new(),
        &measurements,
        Some(&crate::practices::Determinations {
            count: 12,
            ..determinations(false)
        }),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        a.warnings
            .iter()
            .any(|w| w.starts_with("Medida 12:") && w.contains("no tiene lecturas")),
        "{:?}",
        a.warnings
    );
    assert!(
        a.warnings.iter().all(|w| w.starts_with("Medida 12:")),
        "la determinación 12 no se confunde con la 1: {:?}",
        a.warnings
    );
    assert!(
        a.warnings.iter().all(|w| !w.contains("__")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn determination_warnings_are_grouped_and_the_average_is_not_blamed_on_one() {
    let mut t = quantity("T");
    t.per_determination = true;
    let measurements = vec![MeasurementInput {
        operator_replicas: Some(vec![vec![2.0], vec![0.0], vec![4.0]]),
        operator_instruments: None,
        appreciation: None,
        ..measurement("T", &[])
    }];
    let a = compute(
        &[t],
        &[det_result("f", "1/T"), det_result("h", "T*zzz")],
        &HashMap::new(),
        &measurements,
        Some(&determinations(true)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let about = |needle: &str| -> Vec<&String> {
        a.warnings.iter().filter(|w| w.contains(needle)).collect()
    };
    assert_eq!(about("mensurando h:").len(), 1, "{:?}", a.warnings);
    assert!(
        !about("mensurando h:")[0].starts_with("Medida"),
        "{:?}",
        a.warnings
    );
    assert!(
        about("\"f\" (f =")
            .iter()
            .any(|w| w.starts_with("Medida 2:")),
        "{:?}",
        a.warnings
    );
    assert!(
        a.warnings
            .iter()
            .filter(|w| w.contains("f_medio"))
            .all(|w| !w.starts_with("Medida") && w.contains("promedio de f en las 3")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_quantity_missing_in_every_determination_warns_once() {
    let mut t = quantity("T");
    t.per_determination = true;
    let a = compute(
        &[t],
        &[det_result("f", "1/T")],
        &HashMap::new(),
        &[MeasurementInput {
            operator_replicas: Some(vec![vec![], vec![], vec![]]),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }],
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let missing: Vec<_> = a
        .warnings
        .iter()
        .filter(|w| w.contains("no tiene lecturas"))
        .collect();
    assert_eq!(missing.len(), 1, "{:?}", a.warnings);
    assert!(!missing[0].starts_with("Medida"), "{:?}", a.warnings);
}

#[test]
fn an_average_named_after_one_determination_is_not_blamed_on_it() {
    let mut t = quantity("T");
    t.per_determination = true;
    let f = PracticeResult {
        name: "f__2".into(),
        ..det_result("f", "1/T")
    };
    let a = compute(
        &[t],
        &[f],
        &HashMap::new(),
        &[MeasurementInput {
            operator_replicas: Some(vec![vec![2.0], vec![0.0], vec![4.0]]),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }],
        Some(&determinations(true)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let average: Vec<_> = a
        .warnings
        .iter()
        .filter(|w| w.contains("f_medio"))
        .collect();
    assert_eq!(average.len(), 1, "{:?}", a.warnings);
    assert!(!average[0].starts_with("Medida"), "{:?}", a.warnings);
    assert!(
        average[0].contains("\"f__2 (promedio)\""),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_result_named_like_a_generated_symbol_keeps_its_name_and_determination() {
    let mut t = quantity("T");
    t.per_determination = true;
    let f = PracticeResult {
        name: "f__2".into(),
        ..det_result("f", "1/T")
    };
    let a = compute(
        &[t],
        &[f],
        &HashMap::new(),
        &[MeasurementInput {
            operator_replicas: Some(vec![vec![0.0], vec![2.0], vec![4.0]]),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }],
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let not_finite: Vec<_> = a
        .warnings
        .iter()
        .filter(|w| w.contains("no dio un valor finito"))
        .collect();
    assert_eq!(not_finite.len(), 1, "{:?}", a.warnings);
    let w = not_finite[0];
    assert!(w.starts_with("Medida 1:"), "{w}");
    assert!(w.contains("\"f__2\" (f = 1/T)"), "{w}");
}

#[test]
fn a_formula_quoted_in_a_compile_error_shows_the_original_symbols() {
    let mut t = quantity("T");
    t.per_determination = true;
    let a = compute(
        &[t],
        &[det_result("h", "T*zzz")],
        &HashMap::new(),
        &[MeasurementInput {
            operator_replicas: Some(vec![vec![2.0], vec![3.0], vec![4.0]]),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }],
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let skipped: Vec<_> = a
        .warnings
        .iter()
        .filter(|w| w.contains("mensurando h:"))
        .collect();
    assert_eq!(skipped.len(), 1, "{:?}", a.warnings);
    assert!(skipped[0].contains("\"T*zzz\""), "{:?}", a.warnings);
    assert!(!skipped[0].contains("__"), "{:?}", a.warnings);
}

#[test]
fn a_result_named_like_a_generated_symbol_does_not_crash() {
    let mut t = quantity("T");
    t.per_determination = true;
    let analysis = compute(
        &[t],
        &[det_result("f", "1/T"), det_result("T__1", "2")],
        &HashMap::new(),
        &[MeasurementInput {
            operator_replicas: Some(vec![vec![2.0], vec![4.0], vec![5.0]]),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }],
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    );
    assert!(analysis.is_ok());
}

fn per_determination_definition(average: bool) -> crate::practices::PracticeDefinition {
    let mut t = quantity("T");
    t.per_determination = true;
    t.per_point = false;
    crate::practices::PracticeDefinition {
        quantities: vec![t],
        results: vec![
            PracticeResult {
                is_final: true,
                ..det_result("g", "1/T")
            },
            det_result("doble", "2"),
            det_result("rel", "g_medio/2"),
        ],
        determinations: Some(determinations(average)),
        ..Default::default()
    }
}

#[test]
fn a_common_result_can_use_an_average() {
    let def = per_determination_definition(true);
    let measurements = vec![MeasurementInput {
        operator_replicas: Some(vec![vec![2.0, 2.1], vec![4.0, 4.2], vec![5.0, 5.1]]),
        operator_instruments: None,
        appreciation: None,
        ..measurement("T", &[])
    }];
    let a = compute(
        &def.quantities,
        &def.results,
        &HashMap::new(),
        &measurements,
        def.determinations.as_ref(),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let find = |s: &str| a.derived.iter().find(|d| d.symbol == s).unwrap();
    let (medio, rel) = (find("g_medio"), find("rel"));
    assert!(close(rel.value, medio.value / 2.0, 1e-12));
    assert!(close(rel.u, medio.u / 2.0, 1e-12 + 1e-9 * medio.u));
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
}

#[test]
fn a_submission_needs_every_determination_of_a_required_quantity() {
    let def = per_determination_definition(true);
    let groups = |g: Vec<Vec<f64>>| {
        vec![MeasurementInput {
            operator_replicas: Some(g),
            operator_instruments: None,
            appreciation: None,
            ..measurement("T", &[])
        }]
    };
    assert!(super::submission::check_determination_groups(
        &def,
        &groups(vec![vec![2.0], vec![3.0], vec![4.0]])
    )
    .is_ok());
    let short =
        super::submission::check_determination_groups(&def, &groups(vec![vec![2.0], vec![3.0]]))
            .unwrap_err();
    assert_eq!(short.to_string(), "\"T\": falta cargar Medida 3.");
    assert!(super::submission::check_determination_groups(
        &def,
        &groups(vec![vec![2.0], vec![], vec![4.0]])
    )
    .is_err());
    assert!(super::submission::check_determination_groups(&def, &[]).is_err());
    let mut optional = def.clone();
    optional.quantities[0].optional = true;
    assert!(super::submission::check_determination_groups(&optional, &[]).is_ok());
}

#[test]
fn students_report_each_determination_and_the_average() {
    let result = |symbol: &str| db::StudentResultInput {
        symbol: symbol.into(),
        value: 1.0,
        u_expanded: None,
    };
    let ok = |def: &crate::practices::PracticeDefinition, s: &str| {
        check_student_result_symbols(def, &[result(s)]).is_ok()
    };
    let with_average = per_determination_definition(true);
    for s in ["g#1", "g#3", "g_medio"] {
        assert!(ok(&with_average, s), "{s}");
    }
    for s in [
        "doble",
        "rel",
        "g",
        "g#0",
        "g#4",
        "g#x",
        "g#01",
        "g#+1",
        "doble#1",
        "doble_medio",
        "rel#1",
    ] {
        assert!(!ok(&with_average, s), "{s}");
    }
    let mut final_common = per_determination_definition(true);
    for r in final_common
        .results
        .iter_mut()
        .filter(|r| r.symbol == "doble")
    {
        r.is_final = true;
    }
    assert!(ok(&final_common, "doble"));
    let without_average = per_determination_definition(false);
    assert!(ok(&without_average, "g#2"));
    assert!(!ok(&without_average, "g_medio"));
    let mut not_final = per_determination_definition(true);
    for r in not_final.results.iter_mut().filter(|r| r.symbol == "g") {
        r.is_final = false;
    }
    assert!(!ok(&not_final, "g#1") && !ok(&not_final, "g_medio") && !ok(&not_final, "g"));
}

#[tokio::test]
async fn per_determination_measurements_are_checked_against_the_determinations() {
    let (pool, _dir) = setup().await;
    let def = per_determination_definition(true);
    let analyze = |m: MeasurementInput| {
        let (pool, def) = (pool.clone(), def.clone());
        async move { analyze_definition(&pool, &def, &[m]).await }
    };
    let groups = |n: usize| MeasurementInput {
        operator_replicas: Some(vec![vec![2.0]; n]),
        operator_instruments: None,
        appreciation: None,
        ..measurement("T", &[])
    };
    assert!(analyze(groups(3)).await.is_ok());
    assert!(analyze(groups(2)).await.is_ok());
    let too_many = analyze(groups(4)).await.unwrap_err().to_string();
    assert!(too_many.contains("4 determinaciones"), "{too_many}");
    let flat = analyze(measurement("T", &[2.0]))
        .await
        .unwrap_err()
        .to_string();
    assert!(flat.contains("Medida 1"), "{flat}");
}

#[tokio::test]
async fn a_submission_stores_and_computes_the_fixed_value_not_the_sent_one() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    sqlx::query(
        "UPDATE practice_quantities SET fixed = 1, default_value = 1.0, default_u = 0.002          WHERE practice_id = 'p1-partes' AND symbol = 'L'",
    )
    .execute(&pool)
    .await
    .unwrap();
    crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap()
        .unwrap();
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let l_id = def
        .quantities
        .iter()
        .find(|q| q.symbol == "L")
        .unwrap()
        .id
        .clone();
    let input = FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: vec![MeasurementInput {
            quantity_id: l_id.clone(),
            values: vec![5.0],
            given_u: Some(99.0),
            ..Default::default()
        }],
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let detail = create_form_submission(&pool, &user, input).await.unwrap();
    let l = detail.analysis["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "L")
        .unwrap();
    assert_eq!(l["result"]["mean"], 1.0);
    assert_eq!(l["result"]["u_c"], 0.002 / crate::uncertainty::DEFAULT_K);
    let stored: (f64, Option<f64>) = sqlx::query_as(
        "SELECT value, value_u FROM submission_measurements WHERE submission_id = ?1 AND quantity_id = ?2",
    )
    .bind(&detail.id)
    .bind(&l_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, (1.0, Some(0.002)));
}

fn point_result(symbol: &str, formula: &str) -> PracticePointResult {
    PracticePointResult {
        id: format!("pr-{symbol}"),
        practice_id: "p".into(),
        position: 0,
        symbol: symbol.into(),
        name: symbol.into(),
        unit: "".into(),
        formula: formula.into(),
    }
}

fn regression_with(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    results: &[PracticeResult],
    point_results: &[PracticePointResult],
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> FormAnalysis {
    compute_regresion(
        quantities,
        intermediates,
        results,
        point_results,
        &[],
        scales,
        "px",
        "py",
        measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap()
}

#[test]
fn point_results_carry_the_uncertainty_of_their_point() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let replicas = MeasurementInput {
        point_replicas: Some(vec![vec![1.9, 2.1], vec![3.9, 4.1], vec![5.8, 6.2]]),
        ..measurement("py", &[])
    };
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        replicas,
        measurement("c", &[9.9, 10.1]),
    ];
    let results = vec![result("m", "slope * c")];
    let point_results = vec![
        point_result("twice", "2*py"),
        point_result("along", "slope*px"),
        point_result("zero", "m - slope*c"),
    ];
    let a = regression_with(
        &quantities,
        &[],
        &results,
        &point_results,
        &HashMap::new(),
        &measurements,
    );
    let u_of = |s: &str| &a.point_results.iter().find(|p| p.symbol == s).unwrap().u;
    let u_a = [0.1, 0.1, 0.2];
    for (i, u) in u_of("twice").iter().enumerate() {
        assert!(close(*u, 2.0 * u_a[i], 1e-12), "{i}: {u}");
    }
    let u_slope = a.regression.as_ref().unwrap().u_slope;
    for (i, u) in u_of("along").iter().enumerate() {
        assert!(close(*u, (i as f64 + 1.0) * u_slope, 1e-12), "{i}: {u}");
    }
    assert!(u_of("zero").iter().all(|u| *u == 0.0), "{:?}", u_of("zero"));
    let twice = a
        .point_results
        .iter()
        .find(|p| p.symbol == "twice")
        .unwrap();
    assert!(close(twice.u_expanded[2], 2.0 * twice.u[2], 1e-12));
}

#[test]
fn point_results_see_through_intermediates_and_instrument_scales() {
    let quantities = vec![
        PracticeQuantity {
            unit: "A".into(),
            ..quantity("px")
        },
        quantity("py"),
    ];
    let intermediates = vec![PracticeIntermediate {
        symbol: "q".into(),
        formula: "3*px".into(),
        ..Default::default()
    }];
    let measurements = vec![
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("px", &[1.0, 2.0, 3.0])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let a = regression_with(
        &quantities,
        &intermediates,
        &[],
        &[point_result("triple", "q")],
        &scales,
        &measurements,
    );
    let triple = &a.point_results[0];
    for (i, x) in [1.0, 2.0, 3.0].iter().enumerate() {
        let (u_b, _) = type_b_in(&fab_scale(), "A", *x);
        assert!(u_b > 0.0);
        assert!(close(triple.u[i], 3.0 * u_b, 1e-12), "{i}: {}", triple.u[i]);
    }
}

#[test]
fn point_uncertainties_reuse_the_last_reading_and_survive_a_bad_scale() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("T"), quantity("w")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![19.0, 21.0]]),
            ..measurement("T", &[])
        },
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.9, 3.1]]),
            ..measurement("w", &[])
        },
    ];
    let bad = InstrumentScale {
        b_model: "raro".into(),
        ..fab_scale()
    };
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), bad)].into();
    let a = regression_with(
        &quantities,
        &[],
        &[],
        &[point_result("t2", "2*T"), point_result("rw", "w")],
        &scales,
        &measurements,
    );
    assert!(a.regression.is_some());
    let t2 = a.point_results.iter().find(|p| p.symbol == "t2").unwrap();
    assert!(t2.u.iter().all(|u| close(*u, 2.0, 1e-12)), "{:?}", t2.u);
    let rw = a.point_results.iter().find(|p| p.symbol == "rw").unwrap();
    assert!(rw.u.iter().all(|u| u.is_nan()));
    assert!(rw.nu.iter().all(|nu| nu.is_nan()), "{:?}", rw.nu);
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("quedan sin incertidumbre")),
        "{:?}",
        a.warnings
    );
    assert!(
        !a.warnings.iter().any(|w| w.contains("\"rw\"")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_point_result_that_is_not_derivable_in_a_run_warns() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("w")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.9, 3.1]]),
            ..measurement("w", &[])
        },
    ];
    let a = regression_with(
        &quantities,
        &[],
        &[],
        &[point_result("r", "math::sqrt(w - 1)")],
        &HashMap::new(),
        &measurements,
    );
    assert!(a.point_results[0].values[0] == 0.0);
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("derivada por punto \"r\"") && w.contains("no se puede calcular")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn point_uncertainties_only_look_at_what_the_analysis_uses() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c, quantity("w")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.9, 2.1], vec![3.9, 4.1], vec![5.8, 6.2]]),
            ..measurement("py", &[])
        },
        measurement("c", &[9.9, 10.1]),
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("w", &[1.0, 2.0, 3.0])
        },
    ];
    let bad = InstrumentScale {
        b_model: "raro".into(),
        ..fab_scale()
    };
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), bad)].into();
    let exact = PracticeResult {
        has_uncertainty: false,
        ..result("m", "slope * c")
    };
    let a = regression_with(
        &quantities,
        &[],
        &[exact],
        &[point_result("twice", "2*py"), point_result("scaled", "m*1")],
        &scales,
        &measurements,
    );
    assert!(
        a.warnings
            .iter()
            .all(|w| !w.contains("quedan sin incertidumbre")),
        "{:?}",
        a.warnings
    );
    let pr = |s: &str| a.point_results.iter().find(|p| p.symbol == s).unwrap();
    assert!(pr("twice").u.iter().all(|u| u.is_finite() && *u > 0.0));
    assert!(
        pr("scaled").u.iter().all(|u| *u == 0.0),
        "{:?}",
        pr("scaled").u
    );
}

#[test]
fn a_result_without_uncertainty_is_exact_for_everything_that_uses_it() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("c", &[9.9, 10.1]),
    ];
    let results = vec![
        PracticeResult {
            has_uncertainty: false,
            ..result("m1", "slope * c")
        },
        result("m2", "2*m1"),
        result("m3", "m1 + c"),
    ];
    let a = regression_with(
        &quantities,
        &[],
        &results,
        &[point_result("p", "m2")],
        &HashMap::new(),
        &measurements,
    );
    let derived = |s: &str| a.derived.iter().find(|d| d.symbol == s).unwrap();
    assert_eq!(derived("m2").u, 0.0);
    let u_c = 0.1;
    assert!(close(derived("m3").u, u_c, 1e-12), "{}", derived("m3").u);
    assert!(a.point_results[0].u.iter().all(|u| *u == 0.0));
}

fn aggregate(symbol: &str, formula: &str) -> PracticeAggregate {
    PracticeAggregate {
        id: format!("ag-{symbol}"),
        symbol: symbol.into(),
        name: symbol.into(),
        formula: formula.into(),
        ..Default::default()
    }
}

#[test]
fn aggregates_carry_their_uncertainty_against_the_inputs() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.8, 3.2]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("c", &[9.9, 10.1]),
    ];
    let intermediates = vec![PracticeIntermediate {
        symbol: "q".into(),
        formula: "2*px".into(),
        ..Default::default()
    }];
    let results = vec![
        result("m", "slope * c"),
        PracticeResult {
            has_uncertainty: false,
            ..result("e", "slope * c")
        },
    ];
    let aggregates = vec![
        aggregate("span", "px_last - px_first"),
        aggregate("same", "slope * c"),
        aggregate("zero", "m - slope * c"),
        aggregate("qf", "q_first"),
        aggregate("qzero", "q_first - 2*px_first"),
        aggregate("twice", "2 * span"),
        aggregate("exact", "e * 1"),
    ];
    let a = compute_regresion(
        &quantities,
        &intermediates,
        &results,
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let u = |s: &str| a.aggregates.iter().find(|g| g.symbol == s).unwrap().u;
    let (u_first, u_last) = (0.1, 0.2);
    assert!(
        close(u("span"), f64::hypot(u_first, u_last), 1e-12),
        "{}",
        u("span")
    );
    let m = a.derived.iter().find(|d| d.symbol == "m").unwrap().u;
    assert!(close(u("same"), m, 1e-12), "{} vs {m}", u("same"));
    assert_eq!(u("zero"), 0.0);
    assert!(close(u("qf"), 2.0 * u_first, 1e-12), "{}", u("qf"));
    assert_eq!(u("qzero"), 0.0);
    assert!(close(u("twice"), 2.0 * u("span"), 1e-12));
    assert_eq!(u("exact"), 0.0);
    let span = a.aggregates.iter().find(|g| g.symbol == "span").unwrap();
    assert!(close(span.u_expanded, 2.0 * span.u, 1e-12));
}

#[test]
fn an_aggregate_without_uncertainty_is_exact_for_the_next_ones() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.8, 3.2]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let aggregates = vec![
        PracticeAggregate {
            has_uncertainty: false,
            ..aggregate("span", "px_last - px_first")
        },
        aggregate("twice", "2 * span"),
        aggregate("mixed", "span + px_first"),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let by = |s: &str| a.aggregates.iter().find(|g| g.symbol == s).unwrap();
    assert!(!by("span").has_uncertainty);
    assert_eq!(by("span").u, 0.0);
    assert!(close(by("span").value, 2.0, 1e-12));
    assert_eq!(by("twice").u, 0.0);
    assert!(close(by("mixed").u, 0.1, 1e-12), "{}", by("mixed").u);
}

#[test]
fn endpoints_that_name_the_same_point_share_their_uncertainty() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.8, 2.2]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.0]),
    ];
    let aggregates = vec![
        aggregate("zero", "px_first - px_last2"),
        aggregate("zero2", "px_first2 - px_last"),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    for g in &a.aggregates {
        assert_eq!(g.value, 0.0, "{}", g.symbol);
        assert_eq!(g.u, 0.0, "{}", g.symbol);
    }
}

#[test]
fn intermediate_endpoints_propagate_from_the_point_of_their_run() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("z")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![
                vec![9.9, 10.1],
                vec![19.9, 20.1],
                vec![29.9, 30.1],
                vec![39.8, 40.2],
            ]),
            ..measurement("z", &[])
        },
    ];
    let intermediates = vec![PracticeIntermediate {
        symbol: "q".into(),
        formula: "z*z".into(),
        ..Default::default()
    }];
    let aggregates = vec![
        aggregate("qe", "q_last"),
        aggregate("zero", "q_last - z_last2*z_last2"),
    ];
    let a = compute_regresion(
        &quantities,
        &intermediates,
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let by = |s: &str| a.aggregates.iter().find(|g| g.symbol == s).unwrap();
    assert!(close(by("qe").value, 900.01, 1e-9), "{}", by("qe").value);
    assert!(close(by("qe").u, 2.0 * 30.0 * 0.1, 1e-9), "{}", by("qe").u);
    assert!(close(by("zero").value, 0.01, 1e-9));
    assert!(close(by("zero").u, 0.0, 1e-9), "{}", by("zero").u);
}

fn amp(symbol: &str) -> PracticeQuantity {
    PracticeQuantity {
        unit: "A".into(),
        ..quantity(symbol)
    }
}

fn on_scale(symbol: &str, replicas: Vec<Vec<f64>>) -> MeasurementInput {
    MeasurementInput {
        instrument_id: Some("i1".into()),
        scale_id: Some("s1".into()),
        point_replicas: Some(replicas),
        ..measurement(symbol, &[])
    }
}

#[test]
fn an_aggregate_endpoint_of_an_intermediate_keeps_a_shared_quantity_as_its_mean() {
    let (c, c_m) = shared_on_axis("c", &[9.9, 10.1]);
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.2]),
        c_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[intermediate("z", "c*py", false)],
        &[],
        &[],
        &[aggregate("zl", "z_last"), aggregate("zl2", "z_last2")],
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let zl = &a.aggregates[0];
    assert!(close(zl.value, 82.0, 1e-9), "{}", zl.value);
    assert!(close(zl.u, 8.2 * 0.1, 1e-9), "{}", zl.u);
    let zl2 = &a.aggregates[1];
    assert!(close(zl2.value, 59.0, 1e-9), "{}", zl2.value);
    assert!(close(zl2.u, 5.9 * 0.1, 1e-9), "{}", zl2.u);
}

#[test]
fn only_an_aggregate_on_a_kink_with_uncertainty_warns_about_the_kink() {
    let (d1, d1_m) = shared_on_axis("d1", &[12.4, 12.6]);
    let (d2, d2_m) = shared_on_axis("d2", &[12.0, 13.0]);
    let quantities = vec![quantity("px"), quantity("py"), d1, d2];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        d1_m,
        d2_m,
    ];
    let aggregates = vec![
        aggregate("kinked", "max(d1, d2)"),
        aggregate("plain", "d1 + d2"),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &aggregates,
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(a.aggregates.iter().all(|g| g.u > 0.0));
    let kinks: Vec<&String> = a
        .warnings
        .iter()
        .filter(|w| w.contains("cae justo en un quiebre"))
        .collect();
    assert_eq!(kinks.len(), 1, "{:?}", a.warnings);
    assert!(kinks[0].contains("\"kinked\""), "{}", kinks[0]);
}

#[test]
fn a_result_named_like_an_endpoint_is_not_read_as_a_series() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.2]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[result("g_first", "2*slope")],
        &[],
        &[aggregate("a", "g_first")],
        &HashMap::new(),
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let g = a.derived.iter().find(|d| d.symbol == "g_first").unwrap();
    let agg = &a.aggregates[0];
    assert!(
        close(agg.value, g.value, 1e-12),
        "{} vs {}",
        agg.value,
        g.value
    );
    assert!(g.u > 0.0);
    assert!(close(agg.u, g.u, 1e-12), "{} vs {}", agg.u, g.u);
}

fn intermediate(symbol: &str, formula: &str, on_means: bool) -> PracticeIntermediate {
    PracticeIntermediate {
        symbol: symbol.into(),
        formula: formula.into(),
        on_means,
        ..Default::default()
    }
}

fn intermediate_u<'a>(a: &'a FormAnalysis, symbol: &str) -> &'a PointResultComputation {
    a.intermediates
        .iter()
        .find(|it| it.symbol == symbol)
        .unwrap_or_else(|| panic!("falta la intermedia {symbol}"))
}

#[test]
fn a_per_replica_intermediate_keeps_readings_taken_together() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![10.0, 10.2, 9.8]; 3]),
        on_scale("t", vec![vec![5.0, 5.1, 4.9]; 3]),
    ];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let a = regression_with(
        &quantities,
        &[intermediate("Q", "V/t", false)],
        &[],
        &[],
        &scales,
        &measurements,
    );
    let q = intermediate_u(&a, "Q");
    let (u_v, _) = type_b_in(&fab_scale(), "A", 10.0);
    let (u_t, _) = type_b_in(&fab_scale(), "A", 5.0);
    let textbook = 2.0 * f64::hypot(u_v / 10.0, u_t / 5.0);
    for i in 0..3 {
        assert!(close(q.values[i], 2.0, 1e-12), "{}", q.values[i]);
        assert!(
            close(q.u[i], textbook, 1e-12),
            "{i}: {} vs {textbook}",
            q.u[i]
        );
        assert!(close(q.u_expanded[i], 2.0 * q.u[i], 1e-12));
    }
}

#[test]
fn a_per_replica_intermediate_adds_the_spread_of_its_values() {
    let mut k = quantity("k");
    k.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), quantity("V"), k];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 2.0, 3.0]; 3]),
            ..measurement("V", &[])
        },
        measurement("k", &[9.9, 10.1]),
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("q", "2*V", false),
            intermediate("r", "V + k", false),
        ],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    let q = intermediate_u(&a, "q");
    let r = intermediate_u(&a, "r");
    for i in 0..3 {
        assert!(close(q.u[i], 2.0 / 3f64.sqrt(), 1e-12), "{}", q.u[i]);
        assert!(
            close(r.u[i], (1.0 / 3.0 + 0.01f64).sqrt(), 1e-12),
            "{}",
            r.u[i]
        );
    }
}

#[test]
fn an_intermediate_on_means_propagates_the_whole_u_of_its_point() {
    let quantities = vec![quantity("px"), quantity("py"), amp("dx"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let with_scale = |symbol: &str, values: &[f64]| MeasurementInput {
        instrument_id: Some("i1".into()),
        scale_id: Some("s1".into()),
        ..measurement(symbol, values)
    };
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        with_scale("dx", &[10.0, 20.0, 30.0]),
        with_scale("t", &[4.0, 5.0, 6.0]),
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("v", "dx/t", true),
            intermediate("w", "3*v", true),
        ],
        &[],
        &[],
        &scales,
        &measurements,
    );
    let (v, w) = (intermediate_u(&a, "v"), intermediate_u(&a, "w"));
    for (i, (dx, t)) in [(10.0, 4.0), (20.0, 5.0), (30.0, 6.0)]
        .into_iter()
        .enumerate()
    {
        let (u_dx, _) = type_b_in(&fab_scale(), "A", dx);
        let (u_t, _) = type_b_in(&fab_scale(), "A", t);
        let textbook = dx / t * f64::hypot(u_dx / dx, u_t / t);
        assert!(
            close(v.u[i], textbook, 1e-12),
            "{i}: {} vs {textbook}",
            v.u[i]
        );
        assert!(close(w.u[i], 3.0 * v.u[i], 1e-12), "{i}: {}", w.u[i]);
    }
}

#[test]
fn an_intermediate_off_the_axes_stops_at_its_own_points() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("I")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0, 5.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.0, 10.1]),
        measurement("I", &[1.0, 2.0, 3.0]),
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("P", "I*I", false),
            intermediate("P2", "2*P", true),
        ],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    assert_eq!(a.regression.as_ref().unwrap().points.len(), 5);
    assert_eq!(intermediate_u(&a, "P").values, [1.0, 4.0, 9.0]);
    assert_eq!(intermediate_u(&a, "P").u.len(), 3);
    assert_eq!(intermediate_u(&a, "P2").values, [2.0, 8.0, 18.0]);
}

#[tokio::test]
async fn a_curve_also_reports_its_intermediates_with_u() {
    use crate::practices::{PracticeCurve, PracticeDefinition};
    let (pool, _dir) = setup().await;
    let def = PracticeDefinition {
        analysis_kind: Some("curva".into()),
        quantities: vec![quantity("f"), quantity("V")],
        intermediates: vec![intermediate("q", "2*V", false)],
        curves: vec![PracticeCurve {
            x_formula: "f".into(),
            y_formula: "q".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let measurements = vec![
        measurement("f", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 2.0, 3.0]; 3]),
            ..measurement("V", &[])
        },
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let q = intermediate_u(&a, "q");
    assert_eq!(q.u.len(), 3);
    assert!(
        q.u.iter().all(|u| close(*u, 2.0 / 3f64.sqrt(), 1e-12)),
        "{:?}",
        q.u
    );
}

#[test]
fn a_chained_intermediate_counts_a_shared_spread_once() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("V")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 2.0, 3.0]; 3]),
            ..measurement("V", &[])
        },
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("q", "2*V", false),
            intermediate("r", "q*V", false),
        ],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    let r = intermediate_u(&a, "r");
    let textbook = crate::uncertainty::type_a(&[2.0, 8.0, 18.0]).2;
    for i in 0..3 {
        assert!(close(r.values[i], 28.0 / 3.0, 1e-12), "{}", r.values[i]);
        assert!(close(r.u[i], textbook, 1e-12), "{} vs {textbook}", r.u[i]);
    }
}

#[test]
fn a_missing_input_u_does_not_blame_the_intermediate_formula() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![1.0, 2.0]; 3]),
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("q", "2*V", false),
            intermediate("r", "3*q", false),
        ],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    assert!(intermediate_u(&a, "r").u[0].is_nan());
    assert!(intermediate_u(&a, "r").nu[0].is_nan());
    assert!(
        a.warnings.iter().any(|w| w.contains("\"V\"")),
        "{:?}",
        a.warnings
    );
    assert!(
        !a.warnings.iter().any(|w| w.contains("no es derivable")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn an_intermediate_of_an_empty_optional_quantity_is_not_shown() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("I")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let a = regression_with(
        &quantities,
        &[intermediate("P", "I*I", false)],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    assert!(a.intermediates.is_empty(), "{:?}", a.intermediates);
}

#[test]
fn a_chained_intermediate_with_other_replica_counts_takes_the_earlier_mean() {
    let quantities = vec![quantity("h"), quantity("V"), quantity("t")];
    let intermediates = vec![
        PracticeIntermediate {
            symbol: "Q".into(),
            formula: "V/t".into(),
            ..Default::default()
        },
        PracticeIntermediate {
            symbol: "Qh".into(),
            formula: "Q*h".into(),
            show_live: true,
            ..Default::default()
        },
    ];
    let measurements = vec![
        point_rep("q-h", vec![vec![1.0, 1.0, 1.0]]),
        point_rep("q-V", vec![vec![10.0, 10.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0]]),
    ];
    let rows = live_values(&quantities, &intermediates, &measurements).unwrap();
    assert_eq!(rows[0][0].replicas, vec![Some(7.5); 3]);

    let measurements = vec![
        point_rep("q-h", vec![vec![1.0, 1.0]]),
        point_rep("q-V", vec![vec![10.0, 10.0, 10.0]]),
        point_rep("q-t", vec![vec![1.0, 2.0, 4.0]]),
    ];
    let rows = live_values(&quantities, &intermediates, &measurements).unwrap();
    assert_eq!(rows[0][0].replicas, vec![Some(17.5 / 3.0); 2]);
}

#[test]
fn an_unpaired_earlier_intermediate_enters_with_its_whole_u() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("V"), quantity("h")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 2.0, 3.0]; 3]),
            ..measurement("V", &[])
        },
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 1.0]; 3]),
            ..measurement("h", &[])
        },
    ];
    let a = regression_with(
        &quantities,
        &[
            intermediate("q", "2*V", false),
            intermediate("r", "q*h", false),
        ],
        &[],
        &[],
        &HashMap::new(),
        &measurements,
    );
    let (q, r) = (intermediate_u(&a, "q"), intermediate_u(&a, "r"));
    for i in 0..3 {
        assert!(close(r.values[i], 4.0, 1e-12), "{}", r.values[i]);
        assert!(close(r.u[i], q.u[i], 1e-12), "{} vs {}", r.u[i], q.u[i]);
    }
}

fn axes_u(a: &FormAnalysis) -> &[(f64, f64)] {
    &a.regression.as_ref().unwrap().u_points
}

#[test]
fn an_axis_takes_the_u_of_its_intermediate() {
    let quantities = vec![quantity("py"), amp("V"), amp("t")];
    let measurements = vec![
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale(
            "V",
            vec![
                vec![10.0, 10.2, 9.8],
                vec![20.0, 20.4, 19.6],
                vec![30.0, 30.1, 29.9],
            ],
        ),
        on_scale(
            "t",
            vec![
                vec![5.0, 5.1, 4.9],
                vec![5.0, 5.2, 4.9],
                vec![5.0, 5.0, 5.1],
            ],
        ),
    ];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let a = compute_regresion(
        &quantities,
        &[intermediate("Q", "V/t", false)],
        &[],
        &[point_result("P", "Q")],
        &[],
        &scales,
        "Q",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let q = intermediate_u(&a, "Q");
    let p = a.point_results.iter().find(|p| p.symbol == "P").unwrap();
    for i in 0..3 {
        assert!(close(axes_u(&a)[i].0, q.u_expanded[i], 1e-12), "{i}");
        assert!(
            close(p.u[i], q.u[i], 1e-12),
            "{i}: {} vs {}",
            p.u[i],
            q.u[i]
        );
    }
}

#[test]
fn an_axis_of_magnitudes_propagates_like_a_textbook() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), amp("a"), c];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("a", &[10.0, 20.0, 30.0])
        },
        measurement("c", &[9.9, 10.1]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &scales,
        "px",
        "a*c",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let u_c = 0.1;
    for (i, a_i) in [10.0, 20.0, 30.0].into_iter().enumerate() {
        let (u_a, _) = type_b_in(&fab_scale(), "A", a_i);
        let textbook = 2.0 * f64::hypot(10.0 * u_a, a_i * u_c);
        assert_eq!(axes_u(&a)[i].0, 0.0);
        assert!(
            close(axes_u(&a)[i].1, textbook, 1e-12),
            "{i}: {} vs {textbook}",
            axes_u(&a)[i].1
        );
    }
}

#[test]
fn a_point_result_keeps_the_u_of_an_intermediate_past_its_points() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("T")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![19.0, 21.0]]),
            ..measurement("T", &[])
        },
    ];
    let a = regression_with(
        &quantities,
        &[intermediate("Q", "2*T", false)],
        &[],
        &[point_result("P", "Q")],
        &HashMap::new(),
        &measurements,
    );
    let p = a.point_results.iter().find(|p| p.symbol == "P").unwrap();
    assert!(p.u.iter().all(|u| close(*u, 2.0, 1e-12)), "{:?}", p.u);
}

#[test]
fn a_point_result_with_uneven_replicas_falls_back_to_the_means() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("V"), quantity("t")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![10.0, 10.2, 9.8]; 3]),
            ..measurement("V", &[])
        },
        MeasurementInput {
            point_replicas: Some(vec![vec![5.0, 5.2]; 3]),
            ..measurement("t", &[])
        },
    ];
    let a = regression_with(
        &quantities,
        &[],
        &[],
        &[point_result("P", "V/t")],
        &HashMap::new(),
        &measurements,
    );
    let p = a.point_results.iter().find(|p| p.symbol == "P").unwrap();
    assert!(p.u.iter().all(|u| u.is_finite() && *u > 0.0), "{:?}", p.u);
    assert!(
        !a.warnings.iter().any(|w| w.contains("\"P\"")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_point_result_cancels_an_input_shared_with_an_intermediate_on_means() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale(
            "V",
            vec![
                vec![10.0, 10.2, 9.8],
                vec![20.0, 20.4, 19.6],
                vec![30.0, 30.1, 29.9],
            ],
        ),
        on_scale(
            "t",
            vec![
                vec![5.0, 5.1, 4.9],
                vec![5.0, 5.2, 4.9],
                vec![5.0, 5.0, 5.1],
            ],
        ),
    ];
    let a = regression_with(
        &quantities,
        &[intermediate("Q", "V/t", true)],
        &[],
        &[point_result("P", "Q*t"), point_result("W", "V")],
        &scales,
        &measurements,
    );
    let pr = |s: &str| a.point_results.iter().find(|p| p.symbol == s).unwrap();
    for i in 0..3 {
        assert!(
            close(pr("P").u[i], pr("W").u[i], 1e-12),
            "{i}: {} vs {}",
            pr("P").u[i],
            pr("W").u[i]
        );
    }
}

#[test]
fn a_single_valued_intermediate_stays_per_replica() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), quantity("w"), c];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 2.0, 4.0]; 3]),
            ..measurement("w", &[])
        },
        measurement("c", &[9.9, 10.1]),
    ];
    let a = regression_with(
        &quantities,
        &[intermediate("Q", "2*c", false)],
        &[],
        &[point_result("P", "Q*w*w"), point_result("D", "2*c*w*w")],
        &HashMap::new(),
        &measurements,
    );
    let pr = |s: &str| a.point_results.iter().find(|p| p.symbol == s).unwrap();
    for i in 0..3 {
        assert!(
            close(pr("P").u[i], pr("D").u[i], 1e-12),
            "{i}: {} vs {}",
            pr("P").u[i],
            pr("D").u[i]
        );
    }
}

#[test]
fn an_axis_that_is_not_derivable_names_the_axis() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.9, 3.1]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "math::sqrt(px - 1)",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        a.warnings
            .iter()
            .any(|w| w.starts_with("La incertidumbre del eje x")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_failing_intermediate_warns_once() {
    let quantities = vec![quantity("V"), quantity("py")];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.9, 3.1]]),
            ..measurement("V", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let a = compute_regresion(
        &quantities,
        &[intermediate("Q", "math::sqrt(V - 1)", true)],
        &[],
        &[point_result("P", "Q")],
        &[],
        &HashMap::new(),
        "Q",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let failing: Vec<&String> = a
        .warnings
        .iter()
        .filter(|w| w.contains("no se puede calcular"))
        .collect();
    assert_eq!(failing.len(), 1, "{:?}", a.warnings);
    assert!(failing[0].contains("intermedia"), "{failing:?}");
}

fn with_aggregates(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    aggregates: &[PracticeAggregate],
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> FormAnalysis {
    compute_regresion(
        quantities,
        intermediates,
        &[],
        &[],
        aggregates,
        scales,
        "px",
        "py",
        measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap()
}

fn aggregate_u(a: &FormAnalysis, symbol: &str) -> f64 {
    a.aggregates.iter().find(|g| g.symbol == symbol).unwrap().u
}

fn v_over_t() -> (
    Vec<PracticeQuantity>,
    HashMap<String, InstrumentScale>,
    Vec<MeasurementInput>,
) {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale(
            "V",
            vec![
                vec![10.0, 10.2, 9.8],
                vec![20.0, 20.4, 19.6],
                vec![30.0, 30.1, 29.9],
            ],
        ),
        on_scale(
            "t",
            vec![
                vec![5.0, 5.1, 4.9],
                vec![5.0, 5.2, 4.9],
                vec![5.0, 5.0, 5.1],
            ],
        ),
    ];
    (quantities, scales, measurements)
}

#[test]
fn an_endpoint_of_a_per_replica_intermediate_takes_its_u() {
    let (quantities, scales, measurements) = v_over_t();
    let a = with_aggregates(
        &quantities,
        &[intermediate("Q", "V/t", false)],
        &[aggregate("qf", "Q_first"), aggregate("ql", "Q_last")],
        &scales,
        &measurements,
    );
    let q = intermediate_u(&a, "Q");
    assert!(
        close(aggregate_u(&a, "qf"), q.u[0], 1e-12),
        "{} vs {}",
        aggregate_u(&a, "qf"),
        q.u[0]
    );
    assert!(
        close(aggregate_u(&a, "ql"), q.u[2], 1e-12),
        "{} vs {}",
        aggregate_u(&a, "ql"),
        q.u[2]
    );
}

#[test]
fn an_endpoint_of_an_intermediate_on_means_propagates_on_the_means() {
    let (quantities, scales, measurements) = v_over_t();
    let a = with_aggregates(
        &quantities,
        &[intermediate("v", "V/t", true)],
        &[aggregate("vf", "v_first")],
        &scales,
        &measurements,
    );
    let v = intermediate_u(&a, "v");
    assert!(
        close(aggregate_u(&a, "vf"), v.u[0], 1e-12),
        "{} vs {}",
        aggregate_u(&a, "vf"),
        v.u[0]
    );
}

#[test]
fn an_endpoint_with_uneven_replicas_falls_back_to_the_means() {
    let quantities = vec![quantity("px"), quantity("py"), quantity("V"), quantity("t")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        MeasurementInput {
            point_replicas: Some(vec![vec![10.0, 10.2, 9.8]; 3]),
            ..measurement("V", &[])
        },
        MeasurementInput {
            point_replicas: Some(vec![vec![5.0, 5.2]; 3]),
            ..measurement("t", &[])
        },
    ];
    let a = with_aggregates(
        &quantities,
        &[],
        &[aggregate("r", "V_first/t_first")],
        &HashMap::new(),
        &measurements,
    );
    let u_v = crate::uncertainty::type_a(&[10.0, 10.2, 9.8]).2;
    let u_t = crate::uncertainty::type_a(&[5.0, 5.2]).2;
    let textbook = 10.0 / 5.1 * f64::hypot(u_v / 10.0, u_t / 5.1);
    let u = aggregate_u(&a, "r");
    assert!(close(u, textbook, 1e-12), "{u} vs {textbook}");
}

#[test]
fn an_endpoint_with_a_single_reading_matches_the_point_result() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![10.0, 10.2, 9.8]; 3]),
        on_scale("t", vec![vec![5.0]; 3]),
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[point_result("P", "V*V/t")],
        &[aggregate("pf", "V_first*V_first/t_first")],
        &scales,
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let p = a.point_results[0].u[0];
    assert!(p.is_finite());
    assert!(
        close(aggregate_u(&a, "pf"), p, 1e-12),
        "{} vs {p}",
        aggregate_u(&a, "pf")
    );
}

#[test]
fn an_endpoint_on_means_past_a_short_series_stays_on_the_means() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![10.0, 10.2, 9.8], vec![20.0, 20.4, 19.6]]),
        on_scale("t", vec![vec![5.0, 5.1, 4.9], vec![5.0, 5.2, 4.9]]),
    ];
    let a = with_aggregates(
        &quantities,
        &[intermediate("v", "V/t", true)],
        &[aggregate("vl", "v_last")],
        &scales,
        &measurements,
    );
    let v = intermediate_u(&a, "v");
    assert!(
        close(aggregate_u(&a, "vl"), v.u[1], 1e-12),
        "{} vs {}",
        aggregate_u(&a, "vl"),
        v.u[1]
    );
}

#[test]
fn an_endpoint_past_a_short_series_pairs_like_the_point_result() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale(
            "V",
            vec![
                vec![10.0, 10.2, 9.8],
                vec![20.0, 20.4, 19.6],
                vec![30.0, 30.6, 29.7],
            ],
        ),
        on_scale("t", vec![vec![5.0, 5.1, 4.9], vec![5.0, 5.2, 4.8]]),
    ];
    let a = compute_regresion(
        &quantities,
        &[intermediate("Q", "V/t", false)],
        &[],
        &[point_result("P", "V/t")],
        &[aggregate("ql", "Q_last")],
        &scales,
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let p = a.point_results[0].u[2];
    assert!(
        close(aggregate_u(&a, "ql"), p, 1e-12),
        "{} vs {p}",
        aggregate_u(&a, "ql")
    );
}

#[test]
fn a_single_reading_shared_by_two_endpoints_does_not_force_the_means() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let (v1, v2) = ([20.0, 20.4, 19.6], [30.0, 30.6, 29.7]);
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![10.0, 10.2, 9.8], v1.to_vec(), v2.to_vec()]),
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("t", &[5.0, 5.0])
        },
    ];
    let a = with_aggregates(
        &quantities,
        &[intermediate("Q", "V*V/t", false)],
        &[aggregate("s", "Q_last + Q_last2")],
        &scales,
        &measurements,
    );
    let t = 5.0;
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (m1, m2) = (mean(&v1), mean(&v2));
    let a_of =
        |v: &[f64]| crate::uncertainty::type_a(&v.iter().map(|x| x * x / t).collect::<Vec<_>>()).2;
    let (ub1, _) = type_b_in(&fab_scale(), "A", m1);
    let (ub2, _) = type_b_in(&fab_scale(), "A", m2);
    let (ut, _) = type_b_in(&fab_scale(), "A", t);
    let b = [
        2.0 * m1 * ub1 / t,
        2.0 * m2 * ub2 / t,
        (m1 * m1 + m2 * m2) / (t * t) * ut,
    ];
    let textbook =
        (b.iter().map(|x| x * x).sum::<f64>() + a_of(&v1).powi(2) + a_of(&v2).powi(2)).sqrt();
    let u = aggregate_u(&a, "s");
    assert!(close(u, textbook, 1e-9), "{u} vs {textbook}");
}

fn shared_on_axis(symbol: &str, values: &[f64]) -> (PracticeQuantity, MeasurementInput) {
    let mut q = quantity(symbol);
    q.per_point = false;
    (q, measurement(symbol, values))
}

#[test]
fn a_shared_quantity_on_an_axis_cancels_in_the_slope() {
    let (rho, rho_m) = shared_on_axis("rho", &[999.0, 1001.0]);
    let quantities = vec![quantity("px"), quantity("py"), rho];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.2]),
        rho_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[result("k", "slope/rho")],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "py*rho",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let reg = a.regression.as_ref().unwrap();
    let k = a.derived.iter().find(|d| d.symbol == "k").unwrap();
    let textbook = reg.u_slope / 1000.0;
    assert!(close(k.u, textbook, 1e-9), "{} vs {textbook}", k.u);
    assert_eq!(reg.shared, ["rho"]);
}

#[test]
fn a_shared_quantity_on_an_axis_reaches_a_result_through_the_slope() {
    let (dx, dx_m) = shared_on_axis("dx", &[0.19, 0.21]);
    let quantities = vec![quantity("px"), quantity("py"), dx];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.2]),
        dx_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[result("mu", "1/slope")],
        &[point_result("w", "dx*py")],
        &[],
        &HashMap::new(),
        "px",
        "dx*py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let reg = a.regression.as_ref().unwrap();
    let (u_dx, dx) = (0.01, 0.2);
    let mu = a.derived.iter().find(|d| d.symbol == "mu").unwrap();
    let textbook = mu.value * f64::hypot(reg.u_slope / reg.slope, u_dx / dx);
    assert!(close(mu.u, textbook, 1e-9), "{} vs {textbook}", mu.u);
    let total = f64::hypot(reg.u_slope, reg.slope * u_dx / dx);
    assert!(close(reg.u_slope_total.unwrap(), total, 1e-9));
    let total = f64::hypot(reg.u_intercept, reg.intercept * u_dx / dx);
    assert!(close(reg.u_intercept_total.unwrap(), total, 1e-9));
    assert_eq!(reg.shared, ["dx"]);
    let w = &a.point_results[0];
    for (i, py) in [2.0, 4.1, 5.9, 8.2].into_iter().enumerate() {
        assert!(close(w.u[i], py * u_dx, 1e-12), "{i}: {}", w.u[i]);
    }
}

#[test]
fn without_shared_quantities_on_the_axes_the_line_keeps_its_u() {
    let a = regression_with(
        &[quantity("px"), quantity("py")],
        &[],
        &[],
        &[],
        &HashMap::new(),
        &[
            measurement("px", &[1.0, 2.0, 3.0]),
            measurement("py", &[2.0, 4.1, 5.9]),
        ],
    );
    let reg = a.regression.as_ref().unwrap();
    assert!(
        reg.shared.is_empty() && reg.u_slope_total.is_none() && reg.u_intercept_total.is_none()
    );
}

#[test]
fn the_line_moves_with_a_shared_quantity_inside_a_per_replica_intermediate() {
    let (dx, dx_m) = shared_on_axis("dx", &[0.19, 0.21]);
    let quantities = vec![quantity("px"), quantity("t"), dx];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            point_replicas: Some(vec![vec![1.0, 3.0], vec![0.5, 1.5], vec![0.3, 0.9]]),
            ..measurement("t", &[])
        },
        dx_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[intermediate("v", "dx/t", false)],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "v",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let reg = a.regression.as_ref().unwrap();
    let total = f64::hypot(reg.u_slope, reg.slope * 0.01 / 0.2);
    assert!(
        close(reg.u_slope_total.unwrap(), total, 1e-9),
        "{} vs {total}",
        reg.u_slope_total.unwrap()
    );
}

#[test]
fn a_shared_quantity_the_line_cannot_follow_warns() {
    let (m, m_m) = shared_on_axis("m", &[1.9, 2.1]);
    let quantities = vec![quantity("px"), quantity("py"), m];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        m_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "math::sqrt(py - m)",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        a.warnings.iter().any(|w| w.contains("cuánto mueve \"m\"")),
        "{:?}",
        a.warnings
    );
    assert!(a.regression.unwrap().shared.is_empty());
}

#[test]
fn a_shared_quantity_at_a_kink_of_an_axis_warns() {
    let (m, m_m) = shared_on_axis("m", &[1.9, 2.1]);
    let quantities = vec![quantity("px"), quantity("py"), m];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        m_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "math::abs(py - m)",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        a.warnings
            .iter()
            .any(|w| w.contains("quiebre de su fórmula respecto de \"m\"")),
        "{:?}",
        a.warnings
    );
    assert_eq!(a.regression.unwrap().shared, ["m"]);
}

fn curva_definition(
    quantities: Vec<PracticeQuantity>,
    intermediates: Vec<PracticeIntermediate>,
    results: Vec<PracticeResult>,
) -> crate::practices::PracticeDefinition {
    crate::practices::PracticeDefinition {
        analysis_kind: Some("curva".into()),
        quantities,
        intermediates,
        results,
        curves: vec![crate::practices::PracticeCurve {
            id: "c".into(),
            practice_id: "p".into(),
            position: 0,
            x_formula: "px".into(),
            y_formula: "py".into(),
            x_log: false,
        }],
        ..Default::default()
    }
}

#[tokio::test]
async fn analyze_curva_max_keeps_the_first_point_on_a_tie() {
    let (pool, _dir) = setup().await;
    let def = curva_definition(
        vec![quantity("px"), quantity("py")],
        vec![],
        vec![result("r", "px_at_py_max")],
    );
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 4.0]),
        measurement("py", &[1.0, 3.0, 3.0]),
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let r = a.derived.iter().find(|d| d.symbol == "r").expect("r");
    assert_eq!(r.value, 2.0);
}

#[tokio::test]
async fn analyze_curva_scalar_in_intermediate_keeps_its_uncertainty() {
    let (pool, _dir) = setup().await;
    let mut k = quantity("k");
    k.per_point = false;
    let def = curva_definition(
        vec![quantity("px"), quantity("py"), k],
        vec![intermediate("D", "px*k", false)],
        vec![],
    );
    let measurements = vec![
        measurement("px", &[1.0, 3.0]),
        measurement("py", &[1.0, 2.0]),
        measurement("k", &[2.0, 2.2]),
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let d = intermediate_u(&a, "D");
    assert!(close(d.u[0], 0.1, 1e-9), "{:?}", d.u);
    assert!(close(d.u[1], 0.3, 1e-9), "{:?}", d.u);
}

#[tokio::test]
async fn analyze_rejects_instruments_on_a_quantity_without_determinations() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::PracticeDefinition {
        quantities: vec![quantity("a")],
        ..Default::default()
    };
    let measurements = vec![MeasurementInput {
        operator_instruments: Some(vec![]),
        appreciation: None,
        ..measurement("a", &[1.0])
    }];
    let err = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no lleva un instrumento"), "{err}");
}

#[tokio::test]
async fn analyze_rejects_instruments_on_a_given_quantity_per_determination() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::PracticeDefinition {
        quantities: vec![PracticeQuantity {
            per_determination: true,
            is_given: true,
            ..quantity("a")
        }],
        ..Default::default()
    };
    let measurements = vec![MeasurementInput {
        operator_instruments: Some(vec![]),
        appreciation: None,
        ..measurement("a", &[1.0])
    }];
    let err = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no lleva un instrumento"), "{err}");
}

#[tokio::test]
async fn analyze_rejects_a_scale_from_another_instrument() {
    let (pool, _dir) = setup().await;
    db::seed_academic(&pool).await.unwrap();
    crate::instruments::seed_instruments(&pool, "fisica-experimental-i-2026")
        .await
        .unwrap();
    let (scale_id,): (String,) = sqlx::query_as("SELECT id FROM instrument_scales LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let def = crate::practices::PracticeDefinition {
        quantities: vec![quantity("a")],
        ..Default::default()
    };
    let measurements = vec![MeasurementInput {
        instrument_id: Some("otro".into()),
        scale_id: Some(scale_id),
        ..measurement("a", &[1.0])
    }];
    let err = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("no pertenece al instrumento"),
        "{err}"
    );
}

#[test]
fn a_warning_in_every_determination_has_no_label() {
    let mut t = quantity("T");
    t.per_determination = true;
    let measurements = vec![MeasurementInput {
        operator_replicas: Some(vec![vec![], vec![], vec![]]),
        ..measurement("T", &[])
    }];
    let a = compute(
        &[t],
        &[det_result("f", "1/T")],
        &HashMap::new(),
        &measurements,
        Some(&determinations(false)),
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert!(
        a.warnings
            .iter()
            .any(|w| w == "La magnitud \"T\" (T) no tiene lecturas cargadas."),
        "{:?}",
        a.warnings
    );
    assert!(
        !a.warnings.iter().any(|w| w.starts_with("Medida")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_reading_shared_by_two_endpoints_propagates_on_the_means() {
    let quantities = vec![quantity("px"), quantity("py"), amp("V"), amp("t")];
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.1, 5.9]),
        on_scale("V", vec![vec![10.0, 10.2, 9.8], vec![20.0, 20.4, 19.6]]),
        on_scale("t", vec![vec![5.0, 5.1, 4.9], vec![5.0, 5.2, 4.9]]),
    ];
    let a = with_aggregates(
        &quantities,
        &[
            intermediate("Q", "V/t", false),
            intermediate("W", "V/t + V", true),
        ],
        &[aggregate("x", "Q_last + V_last"), aggregate("w", "W_last")],
        &scales,
        &measurements,
    );
    assert!(
        close(aggregate_u(&a, "x"), aggregate_u(&a, "w"), 1e-12),
        "{} vs {}",
        aggregate_u(&a, "x"),
        aggregate_u(&a, "w")
    );
}

#[test]
fn a_kink_without_uncertainty_does_not_warn() {
    let a = PracticeQuantity {
        is_given: true,
        per_point: false,
        ..quantity("a")
    };
    let analysis = compute(
        &[a],
        &[result("r", "math::abs(a) - math::abs(a)")],
        &HashMap::new(),
        &[MeasurementInput {
            given_u: Some(0.2),
            ..measurement("a", &[0.0])
        }],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    assert_eq!(analysis.derived[0].u, 0.0);
    assert!(
        !analysis.warnings.iter().any(|w| w.contains("quiebre")),
        "{:?}",
        analysis.warnings
    );
}

async fn p1_partes_measurements(pool: &SqlitePool) -> Vec<MeasurementInput> {
    let def = crate::practices::definition(pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let id = |s: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == s)
            .unwrap()
            .id
            .clone()
    };
    let m = |s: &str, values: Vec<f64>, given_u| MeasurementInput {
        quantity_id: id(s),
        values,
        given_u,
        ..Default::default()
    };
    vec![
        m("L", vec![1.0], Some(2.0)),
        m("t_med", vec![30.0], None),
        m("T1", vec![2.0, 2.1, 1.9], None),
        m("T2", vec![2.0, 2.2, 1.9], None),
    ]
}

fn expansion(k: f64) -> crate::practices::Expansion {
    crate::uncertainty::Coverage::K(k).into()
}

#[tokio::test]
async fn a_part_with_its_own_k_uses_it_and_the_others_use_the_practice_k() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let measurements = p1_partes_measurements(&pool).await;
    crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(3.0)))
        .await
        .unwrap();
    let own = Some(&expansion(1.5));
    assert!(
        crate::practices::set_expansion(&pool, "p1-partes", Some("p1-partes-op1"), own)
            .await
            .unwrap()
    );
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert_eq!(analysis.k, 3.0);
    let derived = |k: f64, part: &PartAnalysis| {
        assert_eq!(part.analysis.k, k, "{}", part.title);
        assert!(!part.analysis.derived.is_empty());
        for d in &part.analysis.derived {
            assert!(close(d.u_expanded, k * d.u, 1e-12), "{}", d.symbol);
        }
        for q in &part.analysis.quantities {
            assert!(
                close(q.result.u_expanded, k * q.result.u_c, 1e-12),
                "{}",
                q.symbol
            );
        }
    };
    let part = |title: &str| analysis.parts.iter().find(|p| p.title == title).unwrap();
    derived(1.5, part("Operador 1"));
    derived(3.0, part("Operador 2"));
    let gamma = analysis
        .derived
        .iter()
        .find(|d| d.symbol == "gamma")
        .unwrap();
    assert!(close(gamma.u_expanded, 3.0 * gamma.u, 1e-12));
}

#[tokio::test]
async fn a_given_quantity_turns_its_u_into_u_c_with_its_own_k() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let measurements = p1_partes_measurements(&pool).await;
    let l = |analysis: &FormAnalysis| {
        let l = analysis
            .quantities
            .iter()
            .find(|q| q.symbol == "L")
            .unwrap();
        (l.result.u_c, l.result.u_expanded)
    };
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert_eq!(l(&analysis), (1.0, 2.0));
    sqlx::query("UPDATE practice_quantities SET given_k = 1 WHERE practice_id = 'p1-partes' AND symbol = 'L'")
        .execute(&pool)
        .await
        .unwrap();
    crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(3.0)))
        .await
        .unwrap();
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert_eq!(l(&analysis), (2.0, 6.0));
    for invalid in ["0.5", "5", "-1"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE practice_quantities SET given_k = {invalid} WHERE practice_id = 'p1-partes' AND symbol = 'L'"
        )))
        .execute(&pool)
        .await
        .unwrap();
        let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
        assert_eq!(l(&analysis), (1.0, 3.0), "{invalid}");
    }
    let g1 = analysis.derived.iter().find(|d| d.symbol == "g1").unwrap();
    assert!(close(g1.u_expanded, 3.0 * g1.u, 1e-12));
}

#[tokio::test]
async fn the_expansion_is_parsed_validated_and_kept_beside_the_determinations() {
    use crate::practices::PracticeConfig;
    let parsed = PracticeConfig::parse(r#"{"expansion":{"mode":"k","k":1.96}}"#);
    assert_eq!(parsed.expansion, Some(expansion(1.96)));
    assert!(PracticeConfig::parse("{}").expansion.is_none());
    for k in [1.0, 2.0, 4.0] {
        assert!(expansion(k).validate().is_ok(), "{k}");
    }
    for k in [0.99, 4.01, f64::NAN, f64::INFINITY, -2.0] {
        assert!(expansion(k).validate().is_err(), "{k}");
    }
    let other_mode = crate::practices::Expansion {
        mode: "t".into(),
        ..expansion(2.0)
    };
    assert!(other_mode.validate().is_err());

    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    drop_parts(&pool, "p1-partes").await;
    let determinations = crate::practices::Determinations {
        count: 3,
        label: "Medida".into(),
        average: false,
        display: Default::default(),
    };
    crate::practices::set_determinations(&pool, "p1-partes", None, Some(&determinations))
        .await
        .unwrap();
    crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(2.5)))
        .await
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (def.coverage().k(), def.determinations),
        (2.5, Some(determinations))
    );
    crate::practices::set_expansion(&pool, "p1-partes", None, None)
        .await
        .unwrap();
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    assert!(def.determinations.is_some() && def.expansion.is_none() && def.coverage().k() == 2.0);
}

#[tokio::test]
async fn export_and_import_keep_the_k_of_the_practice_parts_and_given_quantities() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(3.0)))
        .await
        .unwrap();
    let own = Some(&expansion(1.5));
    crate::practices::set_expansion(&pool, "p1-partes", Some("p1-partes-op1"), own)
        .await
        .unwrap();
    sqlx::query("UPDATE practice_quantities SET given_k = 1.5 WHERE practice_id = 'p1-partes' AND symbol = 'L'")
        .execute(&pool)
        .await
        .unwrap();
    let mut template = crate::practices::export_template(
        &pool,
        "p1-partes",
        crate::practices::ExportSource::Borrador,
    )
    .await
    .unwrap()
    .unwrap();
    template.name = "Copia".into();
    let copy = crate::practices::import_template(&pool, &template, "u1")
        .await
        .unwrap();
    let def = crate::practices::definition(&pool, &copy.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(def.coverage().k(), 3.0);
    let ks: Vec<Option<f64>> = def
        .parts
        .iter()
        .map(|p| p.expansion.as_ref().and_then(|e| e.k))
        .collect();
    assert_eq!(ks, [Some(1.5), None, None]);
    let given_k = |s: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == s)
            .unwrap()
            .given_k
    };
    assert_eq!((given_k("L"), given_k("t_med")), (1.5, 2.0));
}

#[tokio::test]
async fn a_published_k_change_leaves_old_submissions_with_the_k_of_their_version() {
    let (pool, _dir) = setup_with_course_teacher().await;
    p1_partes(&pool).await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let measurements = p1_partes_measurements(&pool).await;
    let mk = || FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-partes".into(),
        measurements: measurements.clone(),
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let ks = |analysis: &serde_json::Value| {
        let part = |title: &str| {
            analysis["parts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["title"] == title)
                .unwrap()["analysis"]["k"]
                .as_f64()
                .unwrap()
        };
        let l = analysis["quantities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["symbol"] == "L")
            .unwrap()["result"]["u_c"]
            .as_f64()
            .unwrap();
        (
            analysis["k"].as_f64().unwrap(),
            part("Operador 1"),
            part("Operador 2"),
            l,
        )
    };
    let old = create_form_submission(&pool, &user, mk()).await.unwrap();
    assert_eq!(ks(&old.analysis), (2.0, 2.0, 2.0, 1.0));

    crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(3.0)))
        .await
        .unwrap();
    let own = Some(&expansion(1.5));
    crate::practices::set_expansion(&pool, "p1-partes", Some("p1-partes-op1"), own)
        .await
        .unwrap();
    sqlx::query("UPDATE practice_quantities SET given_k = 1 WHERE practice_id = 'p1-partes' AND symbol = 'L'")
        .execute(&pool)
        .await
        .unwrap();
    let pending = crate::practices::draft_changes(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pending.kind, crate::practices::DraftChangeKind::Structural);
    assert!(
        pending
            .changes
            .iter()
            .any(|c| c.contains("incertidumbre expandida")),
        "{:?}",
        pending.changes
    );
    crate::practices::publish_version(&pool, "p1-partes", None)
        .await
        .unwrap()
        .unwrap();

    let edited = update_form_submission(&pool, &old.id, &measurements, None, None, false)
        .await
        .unwrap();
    assert_eq!(ks(&edited.analysis), (2.0, 2.0, 2.0, 1.0));
    let new = create_form_submission(&pool, &user, mk()).await.unwrap();
    assert_eq!(ks(&new.analysis), (3.0, 1.5, 3.0, 2.0));
}

#[tokio::test]
async fn set_config_starts_over_an_empty_or_unreadable_config() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    for (table, id) in [
        ("practices", "p1-partes"),
        ("practice_parts", "p1-partes-op1"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET config_json = '' WHERE id = ?1"
        )))
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    }
    let k = Some(&expansion(3.0));
    assert!(crate::practices::set_expansion(&pool, "p1-partes", None, k)
        .await
        .unwrap());
    let own = Some(&expansion(1.5));
    assert!(
        crate::practices::set_expansion(&pool, "p1-partes", Some("p1-partes-op1"), own)
            .await
            .unwrap()
    );
    let def = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let part = def.parts.iter().find(|p| p.id == "p1-partes-op1").unwrap();
    assert_eq!(
        (def.coverage().k(), part.expansion.clone()),
        (3.0, Some(expansion(1.5)))
    );
}

#[tokio::test]
async fn an_invalid_k_falls_back_to_the_practice_one_or_to_two() {
    use crate::practices::PracticeConfig;
    let d = r#""determinations":{"count":3,"label":"Medida"}"#;
    let parsed = PracticeConfig::parse(&format!(r#"{{{d},"expansion":{{"mode":"t"}}}}"#));
    assert_eq!(parsed.determinations.map(|d| d.count), Some(3));
    assert!(parsed.expansion.is_none());
    let parsed = PracticeConfig::parse(r#"{"determinations":7,"expansion":{"mode":"k","k":3}}"#);
    assert!(parsed.determinations.is_none() && parsed.expansion == Some(expansion(3.0)));

    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let measurements = p1_partes_measurements(&pool).await;
    let set = |table: &'static str, id: &'static str, json: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET config_json = ?2 WHERE id = ?1"
            )))
            .bind(id)
            .bind(json)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    set(
        "practices",
        "p1-partes",
        r#"{"expansion":{"mode":"k","k":3}}"#,
    )
    .await;
    set(
        "practice_parts",
        "p1-partes-op1",
        r#"{"expansion":{"mode":"k","k":9}}"#,
    )
    .await;
    set(
        "practice_parts",
        "p1-partes-op2",
        r#"{"expansion":{"mode":"t","k":1.5}}"#,
    )
    .await;
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    let ks: Vec<f64> = analysis.parts.iter().map(|p| p.analysis.k).collect();
    assert_eq!((analysis.k, ks), (3.0, vec![3.0; 3]));
    set(
        "practices",
        "p1-partes",
        r#"{"expansion":{"mode":"k","k":0.5}}"#,
    )
    .await;
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    let ks: Vec<f64> = analysis.parts.iter().map(|p| p.analysis.k).collect();
    assert_eq!((analysis.k, ks), (2.0, vec![2.0; 3]));
}

#[tokio::test]
async fn an_invalid_expansion_is_neither_saved_nor_exported() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    for bad in [
        expansion(5.0),
        crate::practices::Expansion {
            mode: "x".into(),
            k: Some(2.0),
            confidence: None,
        },
    ] {
        let err = crate::practices::set_expansion(&pool, "p1-partes", None, Some(&bad))
            .await
            .unwrap_err();
        assert!(err.to_string().contains('k'), "{err}");
    }
    sqlx::query(
        "UPDATE practice_parts SET config_json = '{\"expansion\":{\"mode\":\"k\",\"k\":9}}' \
         WHERE id = 'p1-partes-op1'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut template = crate::practices::export_template(
        &pool,
        "p1-partes",
        crate::practices::ExportSource::Borrador,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(template.parts.iter().all(|p| p.expansion.is_none()));
    template.name = "Copia".into();
    crate::practices::import_template(&pool, &template, "u1")
        .await
        .unwrap();
}

#[test]
fn the_changes_compare_the_effective_k_and_name_the_part() {
    use crate::practices::{
        compare_definitions, DraftChangeKind, PracticeDefinition, PracticePart,
    };
    let part = |id: &str, k: Option<f64>| PracticePart {
        id: id.into(),
        title: format!("Parte {id}"),
        expansion: k.map(expansion),
        ..Default::default()
    };
    let quantity = PracticeQuantity {
        symbol: "x".into(),
        ..Default::default()
    };
    let def = |k: Option<f64>, parts: Vec<PracticePart>| PracticeDefinition {
        expansion: k.map(expansion),
        parts,
        quantities: vec![quantity.clone()],
        ..Default::default()
    };
    let compare = |a: &PracticeDefinition, b: &PracticeDefinition| {
        let c = compare_definitions(a, b).unwrap();
        (c.kind, c.changes)
    };
    let base = def(None, vec![part("a", None), part("b", None)]);
    let same = def(Some(2.0), vec![part("a", Some(2.0)), part("b", None)]);
    assert_eq!(compare(&base, &same), (DraftChangeKind::None, vec![]));
    let practice = def(Some(3.0), vec![part("a", None), part("b", None)]);
    assert_eq!(
        compare(&base, &practice),
        (
            DraftChangeKind::Structural,
            vec!["Cambia la incertidumbre expandida (k = 2 → k = 3)".to_string()]
        )
    );
    let t = |p: f64| PracticeDefinition {
        expansion: Some(crate::uncertainty::Coverage::T(p).into()),
        ..base.clone()
    };
    assert_eq!(
        compare(&base, &t(95.0)).1,
        vec!["Cambia la incertidumbre expandida (k = 2 → t 95 %)".to_string()]
    );
    assert_eq!(
        compare(&t(95.0), &t(95.45)).1,
        vec!["Cambia la incertidumbre expandida (t 95 % → t 95,45 %)".to_string()]
    );
    let empty_a = def(None, vec![part("a", Some(1.5)), part("b", None)]);
    assert_eq!(compare(&base, &empty_a), (DraftChangeKind::None, vec![]));
    let in_a = |k: Option<f64>, a: Option<f64>, b: Option<f64>| PracticeDefinition {
        sections: vec![crate::practices::PracticeSection {
            id: "s".into(),
            part_id: Some("a".into()),
            quantities: vec!["x".into()],
            ..Default::default()
        }],
        ..def(k, vec![part("a", a), part("b", b)])
    };
    assert_eq!(
        compare(&in_a(None, None, None), &in_a(None, Some(1.5), None)),
        (
            DraftChangeKind::Structural,
            vec![
                "Cambia la incertidumbre expandida de la parte Parte a (k = 2 → k = 1,5)"
                    .to_string()
            ]
        )
    );
    let a = Some(1.5);
    let unused = compare(&in_a(None, a, Some(3.0)), &in_a(Some(3.0), a, Some(3.0)));
    assert_eq!(unused, (DraftChangeKind::None, vec![]));
    let empty_b = compare(&in_a(None, a, None), &in_a(Some(3.0), a, None));
    assert_eq!(empty_b, (DraftChangeKind::None, vec![]));
    let shared = compare(
        &def(None, vec![part("a", a)]),
        &def(Some(3.0), vec![part("a", a)]),
    );
    assert_eq!(shared.0, DraftChangeKind::Structural);
    let moved = compare(&in_a(None, Some(3.0), None), &in_a(Some(3.0), None, None));
    assert_eq!(moved, (DraftChangeKind::None, vec![]));
    let gains_content = compare(
        &def(Some(3.0), vec![part("a", None), part("b", None)]),
        &in_a(Some(3.0), None, None),
    );
    assert!(
        gains_content
            .1
            .iter()
            .all(|c| !c.contains("incertidumbre expandida")),
        "{gains_content:?}"
    );
    assert_eq!(
        compare(
            &in_a(Some(3.0), None, None),
            &in_a(Some(3.0), Some(4.0), None)
        ),
        (
            DraftChangeKind::Structural,
            vec![
                "Cambia la incertidumbre expandida de la parte Parte a (k = 3 → k = 4)".to_string()
            ]
        )
    );
}

#[tokio::test]
async fn only_the_k_of_a_given_uncertainty_changes_the_structure() {
    use crate::practices::{compare_definitions, DraftChangeKind};
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let published = crate::practices::definition(&pool, "p1-partes")
        .await
        .unwrap()
        .unwrap();
    let with_given_k = |symbol: &str, k: f64| {
        let mut draft = published.clone();
        draft
            .quantities
            .iter_mut()
            .find(|q| q.symbol == symbol)
            .unwrap()
            .given_k = k;
        compare_definitions(&published, &draft).unwrap().kind
    };
    assert_eq!(with_given_k("t_med", 3.0), DraftChangeKind::None);
    assert_eq!(with_given_k("L", 9.0), DraftChangeKind::None);
    assert_eq!(with_given_k("L", 3.0), DraftChangeKind::Structural);
}

#[tokio::test]
async fn the_expansion_is_saved_over_a_config_that_is_not_an_object() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    for config in ["null", "[]", "\"x\"", "no es json"] {
        sqlx::query("UPDATE practices SET config_json = ?1 WHERE id = 'p1-partes'")
            .bind(config)
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            crate::practices::set_expansion(&pool, "p1-partes", None, Some(&expansion(3.0)))
                .await
                .unwrap()
        );
        let def = crate::practices::definition(&pool, "p1-partes")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(def.coverage().k(), 3.0, "{config}");
    }
}

#[test]
fn derived_nu_follows_welch_satterthwaite_from_each_quantity() {
    let mut g = quantity("g");
    g.is_given = true;
    let quantities = vec![quantity("a"), quantity("b"), g];
    let measurements = vec![
        measurement("a", &[1.0, 3.0]),
        measurement("b", &[2.0, 4.0, 6.0]),
        MeasurementInput {
            given_u: Some(0.4),
            ..measurement("g", &[2.0])
        },
    ];
    let analysis = compute(
        &quantities,
        &[result("Q", "a*b"), result("R", "a*g")],
        &HashMap::new(),
        &measurements,
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let nus: Vec<f64> = analysis.quantities.iter().map(|q| q.result.nu).collect();
    assert!(close(nus[0], 1.0, 1e-12) && close(nus[1], 2.0, 1e-12));
    assert_eq!(nus[2], f64::INFINITY);
    let (c_a, c_b) = (4.0, 2.0 * 2.0 / 3.0_f64.sqrt());
    let u2 = c_a * c_a + c_b * c_b;
    let q = &analysis.derived[0];
    assert!(close(q.u * q.u, u2, 1e-9));
    assert!(close(
        q.nu,
        u2 * u2 / (c_a.powi(4) / 1.0 + c_b.powi(4) / 2.0),
        1e-9
    ));
    let r = &analysis.derived[1];
    let u2 = 2.0_f64.powi(2) + 0.4_f64.powi(2);
    assert!(close(r.nu, u2 * u2 / 2.0_f64.powi(4), 1e-9), "{}", r.nu);
    let json = serde_json::to_value(&analysis).unwrap();
    assert!(json["quantities"][2]["result"]["nu"].is_null());
    assert_eq!(json["quantities"][0]["result"]["nu"], 1.0);
}

#[test]
fn a_shared_source_carries_its_own_degrees_of_freedom() {
    let (dx, dx_m) = shared_on_axis("dx", &[0.19, 0.21]);
    let (c, c_m) = shared_on_axis("c", &[1.0, 3.0, 5.0]);
    let quantities = vec![quantity("px"), quantity("py"), dx, c];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[2.0, 4.1, 5.9, 8.2]),
        dx_m,
        c_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[],
        &[result("w", "dx*c"), result("d", "dx")],
        &[point_result("z", "dx*py")],
        &[],
        &HashMap::new(),
        "px",
        "dx*py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let w = a.derived.iter().find(|d| d.symbol == "w").unwrap();
    let c_c = 0.2 * 2.0 / 3.0_f64.sqrt();
    assert!(close(w.u, f64::hypot(3.0 * 0.01, c_c), 1e-12));
    let expected = w.u.powi(4) / (c_c.powi(4) / 2.0 + (3.0 * 0.01_f64).powi(4) / 1.0);
    assert!(close(w.nu, expected, 1e-9), "{} vs {expected}", w.nu);
    let d = a.derived.iter().find(|d| d.symbol == "d").unwrap();
    assert!(close(d.nu, 1.0, 1e-9), "{}", d.nu);
    assert!(
        a.point_results[0].nu.iter().all(|&nu| close(nu, 1.0, 1e-9)),
        "{:?}",
        a.point_results[0].nu
    );
}

#[test]
fn a_per_replica_intermediate_takes_n_minus_one_from_its_replicas() {
    let (dx, dx_m) = shared_on_axis("dx", &[0.19, 0.21]);
    let quantities = vec![quantity("px"), quantity("t"), dx];
    let replicas = vec![vec![1.0, 3.0], vec![0.5, 1.5], vec![0.3, 0.9]];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            point_replicas: Some(replicas.clone()),
            ..measurement("t", &[])
        },
        dx_m,
    ];
    let a = compute_regresion(
        &quantities,
        &[intermediate("v", "dx/t", false)],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "v",
        &measurements,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let v = &a.intermediates[0];
    for (i, reps) in replicas.iter().enumerate() {
        let per_replica: Vec<f64> = reps.iter().map(|t| 0.2 / t).collect();
        let u_a = crate::uncertainty::type_a(&per_replica).2;
        let shared = v.u[i].powi(2) - u_a.powi(2);
        let expected = v.u[i].powi(4) / (u_a.powi(4) + shared.powi(2));
        assert!(
            close(v.nu[i], expected, 1e-6),
            "{i}: {} vs {expected}",
            v.nu[i]
        );
        assert!(v.nu[i] > 1.0);
    }
}

#[test]
fn nu_is_undefined_when_u_is() {
    let mut g = quantity("g");
    g.is_given = true;
    let a = compute(
        &[quantity("a"), g],
        &[result("Q", "a + g")],
        &HashMap::new(),
        &[measurement("a", &[1.0, 3.0]), measurement("g", &[])],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let q = &a.derived[0];
    assert!(q.value.is_nan() && q.u.is_nan() && q.nu.is_nan(), "{q:?}");
    let json = serde_json::to_value(q).unwrap();
    assert!(json["u"].is_null() && json["nu"].is_null());
}

#[test]
fn regression_degrees_of_freedom_are_n_minus_2() {
    let quantities = vec![quantity("px"), quantity("py")];
    let results = vec![result("m", "slope"), result("b0", "intercept")];
    let measurements = vec![
        measurement("px", &[0.0, 1.0, 2.0, 3.0, 4.0]),
        measurement("py", &[1.1, 2.9, 5.2, 6.8, 9.1]),
    ];
    let a = reg(&quantities, &[], &results, "px", "py", &measurements).unwrap();
    let r = a.regression.as_ref().unwrap();
    assert_eq!(r.nu_slope, 3.0);
    assert_eq!(r.nu_intercept, 3.0);
    assert_eq!(r.nu_slope_total, None);
    assert_eq!(r.nu_intercept_total, None);
    let nu = |s: &str| a.derived.iter().find(|d| d.symbol == s).unwrap().nu;
    assert!(close(nu("m"), 3.0, 1e-9), "{}", nu("m"));
    assert!(close(nu("b0"), 3.0, 1e-9), "{}", nu("b0"));
}

#[test]
fn regression_with_a_shared_quantity_combines_its_degrees_of_freedom() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        measurement("px", &[0.0, 1.0, 2.0, 3.0]),
        measurement("py", &[1.1, 2.9, 5.2, 6.8]),
        measurement("c", &[9.9, 10.1]),
    ];
    let a = reg(
        &quantities,
        &[],
        &[result("m", "slope")],
        "px",
        "py*c",
        &measurements,
    )
    .unwrap();
    let r = a.regression.as_ref().unwrap();
    assert_eq!(r.nu_slope, 2.0);
    let load = r.slope / 10.0 * 0.1;
    let total = f64::hypot(r.u_slope, load);
    assert!(close(r.u_slope_total.unwrap(), total, 1e-12));
    let expected = total.powi(4) / (r.u_slope.powi(4) / 2.0 + load.powi(4) / 1.0);
    let nu = r.nu_slope_total.unwrap();
    assert!(nu > 1.0 && nu < f64::INFINITY);
    assert!(close(nu, expected, 1e-9), "{nu} vs {expected}");
    let m = a.derived.iter().find(|d| d.symbol == "m").unwrap();
    assert!(close(m.nu, expected, 1e-9), "{} vs {expected}", m.nu);
}

#[test]
fn aggregates_combine_replica_dispersion_with_welch_satterthwaite() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.8, 3.2]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
    ];
    let aggregates = vec![
        aggregate("span", "px_last - px_first"),
        aggregate("first", "px_first"),
        PracticeAggregate {
            has_uncertainty: false,
            ..aggregate("exact", "px_first")
        },
    ];
    let a = with_aggregates(
        &quantities,
        &[],
        &aggregates,
        &HashMap::new(),
        &measurements,
    );
    let nu = |s: &str| a.aggregates.iter().find(|g| g.symbol == s).unwrap().nu;
    let (u_first, u_last) = (0.1_f64, 0.2_f64);
    let expected = (u_first.powi(2) + u_last.powi(2)).powi(2) / (u_first.powi(4) + u_last.powi(4));
    assert!(
        close(nu("span"), expected, 1e-9),
        "{} vs {expected}",
        nu("span")
    );
    assert!(close(nu("first"), 1.0, 1e-9), "{}", nu("first"));
    assert_eq!(nu("exact"), f64::INFINITY);
}

#[test]
fn an_exact_fit_has_infinite_degrees_of_freedom_and_two_points_have_none() {
    let quantities = vec![quantity("px"), quantity("py")];
    let fit = |px: &[f64], py: &[f64]| {
        let measurements = vec![measurement("px", px), measurement("py", py)];
        let a = reg(&quantities, &[], &[], "px", "py", &measurements).unwrap();
        let r = a.regression.unwrap();
        assert_eq!((r.u_slope, r.u_intercept), (0.0, 0.0));
        (r.nu_slope, r.nu_intercept)
    };
    let (slope, intercept) = fit(&[0.0, 1.0], &[1.0, 3.0]);
    assert!(slope.is_nan() && intercept.is_nan());
    let (slope, intercept) = fit(&[0.0, 1.0, 2.0], &[1.0, 3.0, 5.0]);
    assert_eq!((slope, intercept), (f64::INFINITY, f64::INFINITY));
}

#[test]
fn an_aggregate_combines_replica_dispersion_with_a_propagated_input() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        MeasurementInput {
            point_replicas: Some(vec![vec![0.9, 1.1], vec![1.9, 2.1], vec![2.8, 3.2]]),
            ..measurement("px", &[])
        },
        measurement("py", &[2.0, 4.1, 5.9]),
        measurement("c", &[9.0, 10.0, 11.0]),
    ];
    let a = with_aggregates(
        &quantities,
        &[],
        &[aggregate("prod", "px_first * c")],
        &HashMap::new(),
        &measurements,
    );
    let g = a.aggregates.iter().find(|g| g.symbol == "prod").unwrap();
    let (u_a, nu_a) = (1.0_f64, 1.0);
    let (u_c, nu_c) = (1.0 / 3.0_f64.sqrt(), 2.0);
    assert!(close(g.u, f64::hypot(u_a, u_c), 1e-12), "{}", g.u);
    let expected = (u_a.powi(2) + u_c.powi(2)).powi(2) / (u_a.powi(4) / nu_a + u_c.powi(4) / nu_c);
    assert!(close(expected, 32.0 / 19.0, 1e-12));
    assert!(close(g.nu, expected, 1e-9), "{} vs {expected}", g.nu);
}

#[test]
fn json_writes_infinite_nu_as_null_and_leaves_out_undefined_nu() {
    let empty =
        serde_json::to_value(crate::uncertainty::measured_quantity(&[], None, 2.0)).unwrap();
    assert!(empty.get("nu").is_none());
    let given = serde_json::to_value(crate::uncertainty::measured_given(1.0, 0.2, 2.0)).unwrap();
    assert!(given["nu"].is_null());
    let series = PointResultComputation {
        symbol: "v".into(),
        name: "v".into(),
        unit: "".into(),
        values: vec![1.0; 3],
        u: vec![0.1; 3],
        u_expanded: vec![0.2; 3],
        nu: vec![3.0, f64::INFINITY, f64::NAN],
    };
    let json = serde_json::to_value(&series).unwrap();
    assert_eq!(json["nu"], serde_json::json!([3.0, null, "NaN"]));
}

#[test]
fn an_input_with_undefined_nu_and_zero_u_does_not_contribute_to_nu() {
    let a = compute(
        &[quantity("a"), quantity("b")],
        &[result("Q", "a + b"), result("R", "a + 0*b")],
        &HashMap::new(),
        &[measurement("a", &[1.0, 3.0]), measurement("b", &[])],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let b = &a
        .quantities
        .iter()
        .find(|q| q.symbol == "b")
        .unwrap()
        .result;
    let q = &a.derived[0];
    assert!(b.nu.is_nan(), "{b:?}");
    assert!(q.u.is_finite() && close(q.nu, 1.0, 1e-9), "{q:?}");
    assert!(close(a.derived[1].nu, 1.0, 1e-9), "{:?}", a.derived[1]);
}

#[test]
fn an_exact_result_with_an_undefined_value_has_undefined_nu() {
    let mut exact = result("Q", "a / 0");
    exact.has_uncertainty = false;
    let a = compute(
        &[quantity("a")],
        &[exact],
        &HashMap::new(),
        &[measurement("a", &[1.0, 3.0])],
        None,
        crate::uncertainty::DEFAULT_K,
    )
    .unwrap();
    let q = &a.derived[0];
    assert!(!q.value.is_finite() && q.nu.is_nan(), "{q:?}");
}

#[test]
fn a_two_point_fit_leaves_the_total_and_its_results_undefined() {
    let mut c = quantity("c");
    c.per_point = false;
    let quantities = vec![quantity("px"), quantity("py"), c];
    let measurements = vec![
        measurement("px", &[0.0, 1.0]),
        measurement("py", &[1.0, 3.0]),
        measurement("c", &[9.9, 10.1]),
    ];
    let a = reg(
        &quantities,
        &[],
        &[result("m", "slope"), result("b0", "intercept")],
        "px",
        "py*c",
        &measurements,
    )
    .unwrap();
    let r = a.regression.as_ref().unwrap();
    assert!(r.nu_slope.is_nan() && r.nu_intercept.is_nan());
    assert!(r.u_slope_total.unwrap().is_finite() && r.nu_slope_total.unwrap().is_nan());
    assert!(r.nu_intercept_total.unwrap().is_nan());
    for d in &a.derived {
        assert!(d.nu.is_nan(), "{d:?}");
    }
}

const T95: crate::uncertainty::Coverage = crate::uncertainty::Coverage::T(95.0);

#[test]
fn an_expansion_is_k_or_t_with_a_listed_confidence() {
    let e = |mode: &str, k: Option<f64>, confidence: Option<f64>| crate::practices::Expansion {
        mode: mode.into(),
        k,
        confidence,
    };
    for ok in [
        e("k", Some(1.0), None),
        e("k", Some(4.0), None),
        e("t", None, Some(68.27)),
        e("t", None, Some(90.0)),
        e("t", None, Some(95.45)),
        e("t", None, Some(99.0)),
    ] {
        assert!(ok.validate().is_ok(), "{ok:?}");
    }
    for bad in [
        e("k", None, None),
        e("k", Some(0.5), None),
        e("k", Some(2.0), Some(95.0)),
        e("t", None, None),
        e("t", None, Some(80.0)),
        e("t", Some(2.0), Some(95.0)),
        e("z", Some(2.0), None),
    ] {
        assert!(bad.validate().is_err(), "{bad:?}");
    }
    let message = |e: crate::practices::Expansion| e.validate().unwrap_err();
    assert_eq!(
        message(e("k", Some(3.0), Some(95.0))),
        "Con un factor k no se indica nivel de confianza."
    );
    assert_eq!(
        message(e("t", Some(2.0), Some(95.0))),
        "Con t de Student no se indica factor k."
    );
    assert!(message(e("k", Some(9.0), None)).contains("de 1 a 4"));
    assert_eq!(
        message(e("t", None, Some(80.0))),
        "El nivel de confianza de t de Student tiene que ser 68,27 %; 90 %; 95 %; 95,45 % o 99 %."
    );
    let saved: crate::practices::Expansion = serde_json::from_str(r#"{"mode":"k","k":3}"#).unwrap();
    assert_eq!(saved, expansion(3.0));
    assert_eq!(
        serde_json::to_value(crate::practices::Expansion::from(T95)).unwrap(),
        serde_json::json!({"mode": "t", "confidence": 95.0})
    );
}

#[test]
fn a_quantity_with_five_readings_expands_with_t_of_four() {
    let a = compute(
        &[quantity("a")],
        &[],
        &HashMap::new(),
        &[measurement("a", &[1.0, 2.0, 3.0, 4.0, 6.0])],
        None,
        T95,
    )
    .unwrap();
    let r = &a.quantities[0].result;
    assert!(close(r.u_expanded, 2.7764 * r.u_c, 1e-4 * r.u_c));
    assert_eq!((a.k, a.confidence), (2.0, Some(95.0)));
    let json = serde_json::to_value(&a).unwrap();
    assert!(json.get("confidence").is_some());
    let k = compute(
        &[quantity("a")],
        &[],
        &HashMap::new(),
        &[measurement("a", &[1.0, 2.0])],
        None,
        3.0,
    )
    .unwrap();
    let json = serde_json::to_value(&k).unwrap();
    assert!(json.get("confidence").is_none() && json.get("z").is_none());
}

#[test]
fn a_result_without_degrees_of_freedom_falls_back_to_k_two_with_a_warning() {
    let mut c = quantity("c");
    c.per_point = false;
    let a = compute_regresion(
        &[quantity("px"), quantity("py"), c],
        &[],
        &[result("m", "slope")],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "py*c",
        &[
            measurement("px", &[0.0, 1.0]),
            measurement("py", &[1.0, 3.0]),
            measurement("c", &[9.9, 10.1]),
        ],
        T95,
    )
    .unwrap();
    let m = &a.derived[0];
    assert!(m.nu.is_nan() && m.u > 0.0);
    assert_eq!(m.u_expanded, 2.0 * m.u);
    let r = a.regression.as_ref().unwrap();
    assert_eq!(
        r.u_slope_total_expanded.unwrap(),
        2.0 * r.u_slope_total.unwrap()
    );
    let fallback: Vec<&String> = a
        .warnings
        .iter()
        .filter(|w| w.contains("grados de libertad para t"))
        .collect();
    assert_eq!(
        fallback,
        ["Sin grados de libertad para t (m, pendiente total, intercepto total): U con k = 2."],
        "{:?}",
        a.warnings
    );
}

#[test]
fn a_six_point_fit_expands_the_slope_with_t_of_four() {
    let fit = |coverage: crate::uncertainty::Coverage| {
        compute_regresion(
            &[quantity("px"), quantity("py")],
            &[],
            &[],
            &[],
            &[],
            &HashMap::new(),
            "px",
            "py",
            &[
                measurement("px", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
                measurement("py", &[2.1, 3.9, 6.2, 7.8, 10.1, 12.2]),
            ],
            coverage,
        )
        .unwrap()
    };
    let t = fit(T95);
    let r = t.regression.as_ref().unwrap();
    assert!(close(
        r.u_slope_expanded,
        2.7764 * r.u_slope,
        1e-4 * r.u_slope
    ));
    assert!(close(
        r.u_intercept_expanded,
        2.7764 * r.u_intercept,
        1e-4 * r.u_intercept
    ));
    let z = crate::uncertainty::Coverage::T(95.0).z();
    let k = fit(crate::uncertainty::Coverage::K(2.0));
    for (bar, base) in r
        .u_points
        .iter()
        .zip(&k.regression.as_ref().unwrap().u_points)
    {
        assert!(close(bar.1, z / 2.0 * base.1, 1e-12), "{bar:?} {base:?}");
    }
    let k = k.regression.unwrap();
    assert_eq!(k.u_slope_expanded, 2.0 * k.u_slope);
}

#[tokio::test]
async fn a_part_with_t_keeps_its_shared_quantities_expanded_with_t() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let measurements = p1_partes_measurements(&pool).await;
    let t = crate::practices::Expansion::from(T95);
    assert!(
        crate::practices::set_expansion(&pool, "p1-partes", Some("p1-partes-op1"), Some(&t))
            .await
            .unwrap()
    );
    let analysis = analyze(&pool, "p1-partes", &measurements).await.unwrap();
    assert!(!analysis.quantities.is_empty());
    let part = |title: &str| analysis.parts.iter().find(|p| p.title == title).unwrap();
    let has_shared = |title: &str| {
        analysis.quantities.iter().all(|s| {
            part(title)
                .analysis
                .quantities
                .iter()
                .any(|q| q.symbol == s.symbol)
        })
    };
    assert!(has_shared("Operador 1") && !has_shared("Operador 2"));
    let op1 = &part("Operador 1").analysis;
    assert_eq!(op1.confidence, Some(95.0));
    for q in &op1.quantities {
        let k = T95.factor(q.result.nu).unwrap_or(2.0);
        assert!(
            close(q.result.u_expanded, k * q.result.u_c, 1e-12),
            "{}",
            q.symbol
        );
    }
}

#[test]
fn missing_data_does_not_add_the_t_fallback_warning() {
    let mut l = quantity("L");
    l.unit = "A".into();
    let mut g = quantity("G");
    g.is_given = true;
    let scales = HashMap::from([("s1".to_string(), fab_scale())]);
    let a = compute(
        &[l, g],
        &[result("A", "L + 1")],
        &scales,
        &[
            MeasurementInput {
                scale_id: Some("s1".into()),
                ..measurement("L", &[])
            },
            MeasurementInput {
                given_u: Some(0.2),
                ..measurement("G", &[])
            },
        ],
        None,
        T95,
    )
    .unwrap();
    let derived = &a.derived[0];
    assert!(derived.u > 0.0 && derived.nu.is_nan(), "{derived:?}");
    assert_eq!(derived.u_expanded, 2.0 * derived.u);
    let given = &a
        .quantities
        .iter()
        .find(|q| q.symbol == "G")
        .unwrap()
        .result;
    assert!(given.u_c > 0.0 && given.nu.is_nan());
    assert_eq!(given.u_expanded, 2.0 * given.u_c);
    assert!(
        a.warnings
            .iter()
            .all(|w| !w.contains("grados de libertad para t")),
        "{:?}",
        a.warnings
    );
    assert!(a.warnings.iter().any(|w| w.contains("no tiene lecturas")));
    assert!(a.warnings.iter().any(|w| w.contains("no tiene valor")));
}

#[test]
fn a_practice_k_change_is_reported_once_for_parts_that_inherit_it() {
    use crate::practices::{
        compare_definitions, PracticeDefinition, PracticePart, PracticeSection,
    };
    let def = |k: f64| PracticeDefinition {
        expansion: Some(expansion(k)),
        quantities: ["x", "y", "z"]
            .iter()
            .map(|s| PracticeQuantity {
                id: (*s).into(),
                symbol: (*s).into(),
                ..Default::default()
            })
            .collect(),
        parts: ["a", "b", "c"]
            .iter()
            .map(|id| PracticePart {
                id: (*id).into(),
                title: format!("Parte {id}"),
                ..Default::default()
            })
            .collect(),
        sections: [("a", "x"), ("b", "y"), ("c", "z")]
            .iter()
            .map(|(part, q)| PracticeSection {
                id: format!("s{part}"),
                part_id: Some((*part).into()),
                quantities: vec![(*q).into()],
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let changes = compare_definitions(&def(2.0), &def(3.0)).unwrap().changes;
    let expanded: Vec<&String> = changes
        .iter()
        .filter(|c| c.contains("incertidumbre expandida"))
        .collect();
    assert_eq!(
        expanded,
        vec!["Cambia la incertidumbre expandida (k = 2 → k = 3)"],
        "{changes:?}"
    );
}

fn compared_definition(tails: &str) -> crate::practices::PracticeDefinition {
    crate::practices::PracticeDefinition {
        quantities: vec![quantity("x")],
        results: vec![PracticeResult {
            unit: "cm".into(),
            compare_with: "x".into(),
            tails: tails.into(),
            ..result("t", "1/10")
        }],
        ..Default::default()
    }
}

#[tokio::test]
async fn the_analysis_tests_the_compatibility_of_each_comparison() {
    let (pool, _dir) = setup().await;
    let measurements = [measurement("x", &[1.0, 1.2, 1.4])];
    let def = compared_definition("dos");
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let c = &a.compatibility["t"];
    assert!(close(c.statistic, 3f64.sqrt(), 1e-9), "{c:?}");
    assert!(close(c.critical, 4.302653, 1e-6), "{c:?}");
    assert_eq!(
        (c.nu, c.tails.as_str(), c.alpha, c.compatible),
        (2.0, "dos", 5.0, true)
    );

    let def = crate::practices::PracticeDefinition {
        compatibility: Some(crate::practices::Compatibility { alpha: 10.0 }),
        ..compared_definition("mayor")
    };
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let c = &a.compatibility["t"];
    assert!(close(c.critical, 1.885618, 1e-6), "{c:?}");
    assert_eq!(
        (c.tails.as_str(), c.alpha, c.compatible),
        ("mayor", 10.0, true)
    );
    let json = serde_json::to_value(&a).unwrap();
    assert_eq!(json["compatibility"]["t"]["nu"], 2.0);
    assert_eq!(
        (c.with.as_str(), &json["compatibility"]["t"]["with"]),
        ("x", &serde_json::json!("x"))
    );

    let def = crate::practices::PracticeDefinition {
        results: vec![result("t", "1")],
        ..compared_definition("dos")
    };
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    assert!(a.compatibility.is_empty());
    assert!(serde_json::to_value(&a)
        .unwrap()
        .get("compatibility")
        .is_none());
}

#[tokio::test]
async fn the_compatibility_finds_a_part_quantity_against_a_shared_result() {
    use crate::practices::{PracticePart, PracticeSection};
    let (pool, _dir) = setup().await;
    let def = crate::practices::PracticeDefinition {
        parts: vec![PracticePart {
            id: "a".into(),
            title: "A".into(),
            ..Default::default()
        }],
        sections: vec![PracticeSection {
            id: "s".into(),
            part_id: Some("a".into()),
            quantities: vec!["x".into()],
            ..Default::default()
        }],
        ..compared_definition("menor")
    };
    let a = analyze_definition(&pool, &def, &[measurement("x", &[1.0, 1.2, 1.4])])
        .await
        .unwrap();
    assert!(a.quantities.is_empty() && a.derived.iter().any(|d| d.symbol == "t"));
    assert_eq!(a.parts.len(), 1);
    let c = &a.parts[0].analysis.compatibility["t"];
    assert!(close(c.statistic, 3f64.sqrt(), 1e-9), "{c:?}");
    assert!(close(c.critical, 2.919986, 1e-6), "{c:?}");
    assert_eq!((c.tails.as_str(), c.compatible), ("menor", true));
    assert!(a.compatibility.is_empty());
}

#[tokio::test]
async fn the_compatibility_tests_each_determination() {
    let (pool, _dir) = setup().await;
    let per = |symbol: &str| PracticeQuantity {
        per_determination: true,
        ..quantity(symbol)
    };
    let def = crate::practices::PracticeDefinition {
        quantities: vec![per("x"), per("y")],
        results: vec![PracticeResult {
            unit: "cm".into(),
            compare_with: "x".into(),
            ..result("t", "y/10")
        }],
        determinations: Some(determinations(false)),
        ..Default::default()
    };
    let replicas = |symbol: &str, r: Vec<Vec<f64>>| MeasurementInput {
        operator_replicas: Some(r),
        ..measurement(symbol, &[])
    };
    let measurements = [
        replicas(
            "x",
            vec![vec![1.0, 1.2, 1.4], vec![2.0, 2.2, 2.4], vec![3.0; 3]],
        ),
        replicas("y", vec![vec![1.0; 3], vec![2.0; 3], vec![3.0; 3]]),
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let keys: Vec<&str> = a.compatibility.keys().map(String::as_str).collect();
    assert_eq!(keys, ["t#1", "t#2"]);
    for c in a.compatibility.values() {
        assert!(close(c.statistic, 3f64.sqrt(), 1e-9), "{c:?}");
        assert_eq!((c.nu, c.compatible), (2.0, true));
    }
}

#[tokio::test]
async fn the_compatibility_skips_what_the_comparison_table_does_not_show() {
    let (pool, _dir) = setup().await;
    let per = |symbol: &str| PracticeQuantity {
        per_determination: true,
        ..quantity(symbol)
    };
    let def = |y: PracticeQuantity, average: bool| crate::practices::PracticeDefinition {
        quantities: vec![per("x"), y],
        results: vec![PracticeResult {
            unit: "cm".into(),
            compare_with: "x".into(),
            ..result("t", "y/10")
        }],
        determinations: Some(determinations(average)),
        ..Default::default()
    };
    let replicas = |symbol: &str| MeasurementInput {
        operator_replicas: Some(vec![vec![1.0, 1.2, 1.4]; 3]),
        ..measurement(symbol, &[])
    };
    let common = analyze_definition(
        &pool,
        &def(quantity("y"), false),
        &[replicas("x"), measurement("y", &[1.0, 1.0, 1.0])],
    )
    .await
    .unwrap();
    assert!(common.derived.iter().any(|d| d.symbol == "t"));
    assert!(
        common.compatibility.is_empty(),
        "{:?}",
        common.compatibility
    );

    let averaged = analyze_definition(&pool, &def(per("y"), true), &[replicas("x"), replicas("y")])
        .await
        .unwrap();
    assert!(averaged.derived.iter().any(|d| d.symbol == "t_medio"));
    let keys: Vec<&str> = averaged.compatibility.keys().map(String::as_str).collect();
    assert_eq!(keys, ["t#1", "t#2", "t#3"]);
}

#[tokio::test]
async fn the_compatibility_skips_regressions_and_unconvertible_units() {
    let (pool, _dir) = setup().await;
    let scalar = PracticeQuantity {
        per_point: false,
        ..quantity("k")
    };
    let def = |regression: bool| crate::practices::PracticeDefinition {
        analysis_kind: regression.then(|| "regresion_lineal".into()),
        x_formula: Some("px".into()),
        y_formula: Some("py".into()),
        quantities: vec![quantity("px"), quantity("py"), scalar.clone()],
        results: vec![
            PracticeResult {
                unit: "mm".into(),
                compare_with: "k".into(),
                ..result("s", if regression { "slope" } else { "px*0 + 2" })
            },
            PracticeResult {
                unit: "mm".into(),
                compare_with: "px".into(),
                ..result("w", "2")
            },
        ],
        parts: vec![crate::practices::PracticePart {
            id: "a".into(),
            title: "A".into(),
            ..Default::default()
        }],
        sections: vec![crate::practices::PracticeSection {
            id: "s".into(),
            part_id: Some("a".into()),
            quantities: vec!["px".into(), "py".into()],
            results: vec!["s".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    let measurements = [
        measurement("px", &[1.0, 2.0, 3.0]),
        measurement("py", &[2.0, 4.0, 6.1]),
        measurement("k", &[1.9, 2.0, 2.1]),
    ];
    for regression in [false, true] {
        let a = analyze_definition(&pool, &def(regression), &measurements)
            .await
            .unwrap();
        let part = &a.parts[0].analysis;
        assert_eq!(part.regression.is_some(), regression);
        assert!(a.quantities.iter().any(|q| q.symbol == "k"));
        assert!(part.derived.iter().any(|d| d.symbol == "s"), "{part:?}");
        assert!(a.derived.iter().any(|d| d.symbol == "w"), "{a:?}");
        let keys =
            |c: &std::collections::BTreeMap<String, _>| c.keys().cloned().collect::<Vec<String>>();
        let expected: &[&str] = if regression { &[] } else { &["s", "w"] };
        assert_eq!(keys(&part.compatibility), expected, "{a:?}");
        assert!(a.compatibility.is_empty(), "{a:?}");
    }

    let units = |quantity_unit: &str, result_unit: &str| crate::practices::PracticeDefinition {
        quantities: vec![PracticeQuantity {
            unit: quantity_unit.into(),
            ..quantity("x")
        }],
        results: vec![PracticeResult {
            unit: result_unit.into(),
            compare_with: "x".into(),
            ..result("t", "1")
        }],
        ..Default::default()
    };
    let measurements = [measurement("x", &[1.0, 1.2, 1.4])];
    for (quantity_unit, result_unit, verdict) in [("K", "°C", false), ("pasos", "pasos", true)] {
        let def = units(quantity_unit, result_unit);
        assert_eq!(def.comparisons()["t"].factor, 1.0);
        let a = analyze_definition(&pool, &def, &measurements)
            .await
            .unwrap();
        assert_eq!(
            a.compatibility.contains_key("t"),
            verdict,
            "{quantity_unit}"
        );
    }
}

#[tokio::test]
async fn each_part_keeps_its_own_compatibility_per_determination() {
    use crate::practices::{PracticePart, PracticeSection};
    let (pool, _dir) = setup().await;
    let per = |symbol: &str| PracticeQuantity {
        per_determination: true,
        ..quantity(symbol)
    };
    let part = |id: &str| PracticePart {
        id: id.into(),
        title: id.to_uppercase(),
        determinations: Some(crate::practices::Determinations {
            count: 2,
            ..determinations(false)
        }),
        ..Default::default()
    };
    let section = |id: &str| PracticeSection {
        id: format!("s{id}"),
        part_id: Some(id.into()),
        quantities: vec![format!("z{id}")],
        results: vec![format!("r{id}")],
        ..Default::default()
    };
    let compared = |id: &str| PracticeResult {
        unit: "cm".into(),
        compare_with: format!("z{id}"),
        ..result(&format!("r{id}"), &format!("z{id}/10"))
    };
    let def = crate::practices::PracticeDefinition {
        quantities: vec![quantity("x"), per("za"), per("zb")],
        results: vec![
            PracticeResult {
                unit: "cm".into(),
                compare_with: "x".into(),
                ..result("t", "1/10")
            },
            compared("a"),
            compared("b"),
        ],
        parts: vec![part("a"), part("b")],
        sections: vec![section("a"), section("b")],
        ..Default::default()
    };
    let replicas = |symbol: &str| MeasurementInput {
        operator_replicas: Some(vec![vec![1.0, 1.2, 1.4], vec![2.0, 2.2, 2.4]]),
        ..measurement(symbol, &[])
    };
    let measurements = [
        measurement("x", &[1.0, 1.2, 1.4]),
        replicas("za"),
        replicas("zb"),
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let keys = |c: &std::collections::BTreeMap<String, crate::uncertainty::Compatibility>| {
        c.keys().cloned().collect::<Vec<String>>()
    };
    assert_eq!(keys(&a.compatibility), ["t"]);
    assert_eq!(keys(&a.parts[0].analysis.compatibility), ["ra#1", "ra#2"]);
    assert_eq!(keys(&a.parts[1].analysis.compatibility), ["rb#1", "rb#2"]);
}

#[tokio::test]
async fn the_compatibility_ignores_the_u_of_what_has_no_uncertainty() {
    let (pool, _dir) = setup().await;
    let def = |has_uncertainty: bool, x: PracticeQuantity| crate::practices::PracticeDefinition {
        quantities: vec![x, quantity("y")],
        results: vec![PracticeResult {
            unit: "cm".into(),
            compare_with: "x".into(),
            has_uncertainty,
            ..result("t", "y/10")
        }],
        ..Default::default()
    };
    let measurements = [
        measurement("x", &[1.0, 1.2, 1.4]),
        measurement("y", &[1.0, 2.0, 3.0]),
    ];
    let with_u = analyze_definition(&pool, &def(true, quantity("x")), &measurements)
        .await
        .unwrap();
    let exact = analyze_definition(&pool, &def(false, quantity("x")), &measurements)
        .await
        .unwrap();
    let (a, b) = (&with_u.compatibility["t"], &exact.compatibility["t"]);
    assert!(a.statistic.abs() < b.statistic.abs(), "{a:?} {b:?}");
    assert!(
        close(b.statistic, -0.08 / (0.02 / 3f64.sqrt()), 1e-9),
        "{b:?}"
    );
    assert_eq!(b.nu, 2.0);

    let given = PracticeQuantity {
        is_given: true,
        has_uncertainty: false,
        ..quantity("x")
    };
    let none = analyze_definition(&pool, &def(false, given), &measurements)
        .await
        .unwrap();
    assert!(none.compatibility.is_empty(), "{:?}", none.compatibility);
}

fn weighted_reg(
    ys: &[f64],
    with_instrument: bool,
    extra: Option<(PracticeQuantity, MeasurementInput)>,
    y_formula: &str,
) -> anyhow::Result<FormAnalysis> {
    let xs: Vec<f64> = (1..=ys.len()).map(|i| i as f64).collect();
    let mut quantities = vec![
        quantity("px"),
        PracticeQuantity {
            unit: "A".into(),
            ..quantity("py")
        },
    ];
    let mut measurements = vec![
        measurement("px", &xs),
        MeasurementInput {
            instrument_id: with_instrument.then(|| "i1".into()),
            scale_id: with_instrument.then(|| "s1".into()),
            ..measurement("py", ys)
        },
    ];
    if let Some((q, m)) = extra {
        quantities.push(q);
        measurements.push(m);
    }
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), fab_scale())].into();
    compute_regresion_weighted(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &scales,
        "px",
        y_formula,
        &measurements,
        crate::uncertainty::DEFAULT_K,
        true,
        5.0,
    )
}

fn weighted_u_y(ys: &[f64]) -> Vec<f64> {
    ys.iter()
        .map(|&y| type_b_in(&fab_scale(), "A", y).0)
        .collect()
}

#[test]
fn weighted_regression_uses_instrument_u_as_weights() {
    let ys = [2.0, 40.0, 61.0, 79.0];
    let a = weighted_reg(&ys, true, None, "py").unwrap();
    let reg = a.regression.as_ref().unwrap();
    let points: Vec<(f64, f64)> = ys
        .iter()
        .enumerate()
        .map(|(i, &y)| (i as f64 + 1.0, y))
        .collect();
    let (fit, chi2) =
        crate::analysis::weighted_linear_regression("x", "y", &points, &weighted_u_y(&ys)).unwrap();
    assert!(close(reg.slope, fit.slope, 1e-12));
    assert!(close(reg.u_slope, fit.u_slope, 1e-12));
    assert!(reg.weighted);
    assert_eq!(reg.chi_squared, chi2);
    assert_eq!(reg.chi_squared_dof, Some(2));
    assert!(reg.nu_slope.is_infinite());
    let json = serde_json::to_value(reg).unwrap();
    assert!(json["nu_slope"].is_null());
    assert_eq!(json["weighted"], true);
    assert_eq!(json["chi_squared_dof"], 2);
}

#[test]
fn weighted_regression_with_two_points_has_no_chi_squared() {
    let a = weighted_reg(&[2.0, 40.0], true, None, "py").unwrap();
    let reg = a.regression.as_ref().unwrap();
    assert!(reg.weighted && reg.chi_squared.is_none() && reg.chi_squared_dof.is_none());
    assert!(
        a.warnings.iter().all(|w| !w.contains("χ²")),
        "{:?}",
        a.warnings
    );
}

#[test]
fn weighted_regression_warns_when_points_scatter_beyond_their_u() {
    let a = weighted_reg(&[10.0, 90.0, 20.0, 80.0, 5.0], true, None, "py").unwrap();
    assert!(
        a.warnings.iter().any(|w| w.starts_with(
            "Los puntos se apartan de la recta más de lo que explican sus incertidumbres (χ² = "
        ) && w.ends_with(", ν = 3).")),
        "{:?}",
        a.warnings
    );
}

fn assert_plain_fallback(a: FormAnalysis, ys: &[f64], y_formula: &str, warning: &str) {
    let reg = a.regression.as_ref().unwrap();
    let points: Vec<(f64, f64)> = reg.points.clone();
    let fit = crate::analysis::linear_regression("x", "y", &points).unwrap();
    assert_eq!(points.len(), ys.len(), "{y_formula}");
    assert!(!reg.weighted && reg.chi_squared.is_none() && reg.chi_squared_dof.is_none());
    assert_eq!((reg.slope, reg.u_slope), (fit.slope, fit.u_slope));
    assert!(a.warnings.iter().any(|w| w == warning), "{:?}", a.warnings);
    let json = serde_json::to_value(reg).unwrap();
    assert!(json.get("weighted").is_none());
}

#[test]
fn weighted_regression_falls_back_to_the_plain_fit_on_zero_u_of_y() {
    let ys = [2.0, 40.0, 61.0];
    let a = weighted_reg(&ys, false, None, "py").unwrap();
    assert_plain_fallback(
        a,
        &ys,
        "py",
        "No se pudo hacer el ajuste ponderado: en el punto 1 la incertidumbre de y vale 0 (sin instrumento, réplicas iguales o la fórmula del eje y no cambia ahí). Se muestra el ajuste común.",
    );
}

#[test]
fn weighted_regression_needs_u_of_y_in_every_point() {
    let quantities = vec![quantity("px"), quantity("py")];
    let measurements = vec![
        measurement("px", &[1.0, 2.0, 3.0]),
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement("py", &[2.0, 4.0, 6.0])
        },
    ];
    let bad = InstrumentScale {
        b_model: "raro".into(),
        ..fab_scale()
    };
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), bad)].into();
    let a = compute_regresion_weighted(
        &quantities,
        &[],
        &[],
        &[],
        &[],
        &scales,
        "px",
        "py",
        &measurements,
        crate::uncertainty::DEFAULT_K,
        true,
        5.0,
    )
    .unwrap();
    let cause = "\"py\" (py): la escala tiene un modelo de incertidumbre desconocido: raro; los resultados que la usan quedan sin incertidumbre.";
    assert_eq!(
        a.warnings.iter().filter(|w| w.contains(cause)).count(),
        1,
        "{:?}",
        a.warnings
    );
    assert_plain_fallback(
        a,
        &[2.0, 4.0, 6.0],
        "py",
        "No se pudo hacer el ajuste ponderado: el punto 1 no tiene incertidumbre de y. Se muestra el ajuste común.",
    );
}

#[test]
fn weighted_regression_with_y_from_a_given_quantity_only_falls_back_to_the_plain_fit() {
    let a = weighted_with(
        vec![
            (quantity("px"), measurement("px", &[1.0, 2.0, 3.0, 4.0])),
            given_per_point("h", &[5.0, 6.0, 7.0, 8.0], Some(3.0)),
        ],
        &[],
        "px",
        "h",
    );
    assert_plain_fallback(
        a,
        &[5.0, 6.0, 7.0, 8.0],
        "h",
        "No se pudo hacer el ajuste ponderado: la incertidumbre de y viene solo de datos de cátedra o magnitudes compartidas, que no entran en los pesos. Se muestra el ajuste común.",
    );
}

#[test]
fn weighted_regression_keeps_a_per_point_given_quantity_of_the_x_axis_as_shared() {
    let ys = [2.0, 40.0, 61.0, 79.0];
    let a = compute_regresion_weighted(
        &[
            quantity("px"),
            PracticeQuantity {
                unit: "A".into(),
                ..quantity("py")
            },
            PracticeQuantity {
                is_given: true,
                given_k: 2.0,
                ..quantity("g")
            },
        ],
        &[],
        &[],
        &[],
        &[],
        &[("s1".to_string(), fab_scale())].into(),
        "px*g",
        "py",
        &[
            measurement("px", &[1.0, 2.0, 3.0, 4.0]),
            MeasurementInput {
                instrument_id: Some("i1".into()),
                scale_id: Some("s1".into()),
                ..measurement("py", &ys)
            },
            MeasurementInput {
                given_u: Some(0.2),
                ..measurement("g", &[1.0, 1.0, 1.0, 1.0])
            },
        ],
        crate::uncertainty::DEFAULT_K,
        true,
        5.0,
    )
    .unwrap();
    let reg = a.regression.as_ref().unwrap();
    assert!(reg.weighted, "{:?}", a.warnings);
    assert_eq!(reg.shared, vec!["g".to_string()]);
    let points: Vec<(f64, f64)> = reg.points.clone();
    let (fit, _) =
        crate::analysis::weighted_linear_regression("x", "y", &points, &weighted_u_y(&ys)).unwrap();
    assert!(close(reg.u_slope, fit.u_slope, 1e-12));
    assert!(reg.u_slope_total.unwrap() > reg.u_slope * 1.01);
}

#[test]
fn weighted_regression_shared_quantity_moves_the_line_with_the_weighted_sensitivity() {
    let mut c = quantity("c");
    c.per_point = false;
    let c_values = [2.0, 2.1, 1.9];
    let ys = [2.0, 40.0, 61.0, 79.0];
    let a = weighted_reg(
        &ys,
        true,
        Some((c, measurement("c", &c_values))),
        "py + c*px*px",
    )
    .unwrap();
    let reg = a.regression.as_ref().unwrap();
    assert_eq!(reg.shared, vec!["c".to_string()]);
    let points: Vec<(f64, f64)> = reg.points.clone();
    let d_points: Vec<(f64, f64)> = points.iter().map(|&(x, _)| (0.0, x * x)).collect();
    let w: Vec<f64> = weighted_u_y(&ys).iter().map(|u| 1.0 / (u * u)).collect();
    let (db, _) = crate::analysis::weighted_line_sensitivity(&points, &d_points, &w);
    let (plain_db, _) = crate::analysis::line_sensitivity(&points, &d_points);
    assert!((db - plain_db).abs() > 1e-6);
    let u_c = crate::uncertainty::type_a(&c_values).2;
    let expected = reg.u_slope.hypot(db * u_c);
    assert!(close(reg.u_slope_total.unwrap(), expected, 1e-12));
}

#[test]
fn weighted_regression_reports_x_all_equal_before_u_of_y() {
    let e = compute_regresion_weighted(
        &[quantity("px"), quantity("py")],
        &[],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "0*px",
        "py",
        &[
            measurement("px", &[1.0, 2.0, 3.0]),
            measurement("py", &[1.0, 2.0, 3.0]),
        ],
        crate::uncertainty::DEFAULT_K,
        true,
        5.0,
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "no se pudo ajustar la recta (¿todos los x iguales?)"
    );
}

#[test]
fn weighted_regression_falls_back_on_a_non_derivable_y_formula() {
    let ys = [2.0, 40.0, 61.0];
    let y = "math::sqrt(py - 2)";
    assert_plain_fallback(
        weighted_reg(&ys, true, None, y).unwrap(),
        &ys,
        y,
        "No se pudo hacer el ajuste ponderado: en el punto 1 la fórmula del eje y no es derivable. Se muestra el ajuste común.",
    );
}

#[test]
fn weighted_regression_falls_back_on_wildly_disparate_u_of_y() {
    let ys = [1.0, 2.0, 1e3];
    let y = "py^60 / 10^100";
    assert_plain_fallback(
        weighted_reg(&ys, true, None, y).unwrap(),
        &ys,
        y,
        "No se pudo hacer el ajuste ponderado: las incertidumbres de y son demasiado dispares. Se muestra el ajuste común.",
    );
}

#[test]
fn the_chi_squared_warning_uses_the_significance_of_the_practice() {
    let ys = [3.1, 37.3, 59.5, 79.7];
    let points: Vec<(f64, f64)> = ys
        .iter()
        .enumerate()
        .map(|(i, &y)| (i as f64 + 1.0, y))
        .collect();
    let chi2 = crate::analysis::weighted_linear_regression("x", "y", &points, &weighted_u_y(&ys))
        .unwrap()
        .1
        .unwrap();
    use statrs::distribution::{ChiSquared, ContinuousCDF};
    let quantile = |p: f64| ChiSquared::new(2.0).unwrap().inverse_cdf(p);
    let alpha = |a: f64| {
        let reg = |alpha| {
            let xs: Vec<f64> = (1..=ys.len()).map(|i| i as f64).collect();
            compute_regresion_weighted(
                &[
                    quantity("px"),
                    PracticeQuantity {
                        unit: "A".into(),
                        ..quantity("py")
                    },
                ],
                &[],
                &[],
                &[],
                &[],
                &[("s1".to_string(), fab_scale())].into(),
                "px",
                "py",
                &[
                    measurement("px", &xs),
                    MeasurementInput {
                        instrument_id: Some("i1".into()),
                        scale_id: Some("s1".into()),
                        ..measurement("py", &ys)
                    },
                ],
                crate::uncertainty::DEFAULT_K,
                true,
                alpha,
            )
            .unwrap()
        };
        reg(a).warnings.iter().any(|w| w.contains("χ²"))
    };
    assert!(quantile(0.95) < chi2 && chi2 < quantile(0.99), "{chi2}");
    assert!(alpha(5.0));
    assert!(!alpha(1.0));
}

#[test]
fn weighted_regression_takes_nu_from_type_a_points() {
    let ys = [2.0, 4.1, 5.9, 8.0];
    let replicas: Vec<Vec<f64>> = ys.iter().map(|&y| vec![y - 0.1, y, y + 0.1]).collect();
    let a = compute_regresion_weighted(
        &[quantity("px"), quantity("py")],
        &[],
        &[],
        &[],
        &[],
        &HashMap::new(),
        "px",
        "py",
        &[
            measurement("px", &[1.0, 2.0, 3.0, 4.0]),
            point_rep("q-py", replicas),
        ],
        crate::uncertainty::Coverage::T(95.0),
        true,
        5.0,
    )
    .unwrap();
    let reg = a.regression.unwrap();
    let c4 = 2.0 * (0.3f64.powi(4) + 0.1f64.powi(4));
    let expected = 0.2f64.powi(2) / (c4 / 2.0);
    assert!(close(reg.nu_slope, expected, 1e-9), "{}", reg.nu_slope);
    assert!(close(reg.u_slope_expanded, 2.7764451 * reg.u_slope, 1e-6));
}

async fn fluidos_1_measurements(pool: &SqlitePool) -> Vec<MeasurementInput> {
    let def = crate::practices::definition(pool, "fluidos-1")
        .await
        .unwrap()
        .unwrap();
    let id = |s: &str| {
        def.quantities
            .iter()
            .find(|q| q.symbol == s)
            .unwrap()
            .id
            .clone()
    };
    let m = |s: &str, values: Vec<f64>, given_u, point_replicas| MeasurementInput {
        quantity_id: id(s),
        values,
        given_u,
        point_replicas,
        ..Default::default()
    };
    vec![
        m("h", vec![0.30, 0.20, 0.10], Some(1e-3), None),
        m("V", vec![], None, Some(vec![vec![1e-4, 1.1e-4]; 3])),
        m(
            "t",
            vec![],
            None,
            Some(vec![vec![10.0, 10.4], vec![15.0, 15.6], vec![30.0, 31.0]]),
        ),
        m("R", vec![5e-4], Some(1e-6), None),
        m("L", vec![0.10], Some(1e-4), None),
        m("g", vec![9.8], Some(0.01), None),
        m("rho", vec![1000.0], None, None),
        m("Temp", vec![20.0], None, None),
    ]
}

fn weighted(on: bool) -> crate::practices::RegressionConfig {
    crate::practices::RegressionConfig { weighted: on }
}

#[tokio::test]
async fn the_weighted_regression_is_saved_per_practice_and_used_by_the_analysis() {
    let (pool, _dir) = setup().await;
    let measurements = fluidos_1_measurements(&pool).await;
    let fit = |a: FormAnalysis| a.regression.expect("hay ajuste");
    let plain = fit(analyze(&pool, "fluidos-1", &measurements).await.unwrap());
    assert!(!plain.weighted);
    crate::practices::set_regression(&pool, "fluidos-1", None, Some(&weighted(true)))
        .await
        .unwrap();
    let w = fit(analyze(&pool, "fluidos-1", &measurements).await.unwrap());
    assert!(w.weighted && w.chi_squared.is_some());
    crate::practices::set_regression(&pool, "fluidos-1", None, None)
        .await
        .unwrap();
    let back = fit(analyze(&pool, "fluidos-1", &measurements).await.unwrap());
    assert!(!back.weighted);
    assert_eq!((back.slope, back.u_slope), (plain.slope, plain.u_slope));
}

#[test]
fn a_part_inherits_the_regression_of_the_practice_unless_it_has_its_own() {
    let parsed = crate::practices::PracticeConfig::parse(r#"{"regression":{"weighted":true}}"#);
    assert_eq!(parsed.regression, Some(weighted(true)));
    assert!(
        crate::practices::PracticeConfig::parse(r#"{"regression":{"weighted":1}}"#)
            .regression
            .is_none()
    );
    let part = |regression| crate::practices::PracticePart {
        id: "a".into(),
        regression,
        ..Default::default()
    };
    let def = crate::practices::PracticeDefinition {
        regression: Some(weighted(true)),
        parts: vec![part(None)],
        ..Default::default()
    };
    let view = |p: &crate::practices::PracticePart| def.part_view(p).regression;
    assert_eq!(view(&part(None)), Some(weighted(true)));
    assert_eq!(view(&part(Some(weighted(false)))), Some(weighted(false)));
}

#[test]
fn changing_the_regression_is_a_structural_change() {
    use crate::practices::{compare_definitions, DraftChangeKind, REGRESSION_KIND};
    let part = |id: &str, kind: Option<&str>, regression| crate::practices::PracticePart {
        id: id.into(),
        title: id.into(),
        analysis_kind: kind.map(str::to_string),
        regression,
        ..Default::default()
    };
    let def = |regression, a, b| crate::practices::PracticeDefinition {
        analysis_kind: Some(REGRESSION_KIND.into()),
        regression,
        parts: vec![
            part("A", Some(REGRESSION_KIND), a),
            part("B", Some("estadistico"), b),
        ],
        ..Default::default()
    };
    let compare = |a, b| compare_definitions(&a, &b).unwrap();
    let same = compare(
        def(None, None, None),
        def(None, Some(weighted(false)), None),
    );
    assert_eq!(same.kind, DraftChangeKind::None);
    let not_regression = compare(def(None, None, None), def(None, None, Some(weighted(true))));
    assert_eq!(not_regression.kind, DraftChangeKind::None);
    let inherited = compare(def(None, None, None), def(Some(weighted(true)), None, None));
    assert_eq!(inherited.kind, DraftChangeKind::Structural);
    assert_eq!(
        inherited.changes,
        ["Cambia la regresión de la parte A (común → ponderada)"]
    );
    let own = compare(
        def(Some(weighted(true)), None, None),
        def(Some(weighted(true)), Some(weighted(false)), None),
    );
    assert_eq!(own.kind, DraftChangeKind::Structural);
    let flat = |kind: &str, regression| crate::practices::PracticeDefinition {
        analysis_kind: Some(kind.into()),
        regression,
        ..Default::default()
    };
    assert_eq!(
        compare(
            flat(REGRESSION_KIND, None),
            flat(REGRESSION_KIND, Some(weighted(true)))
        )
        .changes,
        ["Cambia la regresión (común → ponderada)"]
    );
    let statistic = compare(
        flat("estadistico", None),
        flat("estadistico", Some(weighted(true))),
    );
    assert_eq!(statistic.kind, DraftChangeKind::None);
    let regression_line = |changes: Vec<String>| -> Vec<String> {
        changes
            .into_iter()
            .filter(|c| c.starts_with("Cambia la regresión"))
            .collect()
    };
    let adds_parts = compare(
        flat(REGRESSION_KIND, Some(weighted(true))),
        def(Some(weighted(true)), None, None),
    );
    assert!(regression_line(adds_parts.changes).is_empty());
    let adds_weighted_part = compare(
        flat(REGRESSION_KIND, None),
        def(None, Some(weighted(true)), None),
    );
    assert_eq!(
        regression_line(adds_weighted_part.changes),
        ["Cambia la regresión de la parte A (común → ponderada)"]
    );
    let kind_changes = compare(
        flat("estadistico", None),
        flat(REGRESSION_KIND, Some(weighted(true))),
    );
    assert!(regression_line(kind_changes.changes).is_empty());
    let published = crate::practices::PracticeDefinition {
        analysis_kind: Some(REGRESSION_KIND.into()),
        parts: vec![part("A", Some(REGRESSION_KIND), Some(weighted(true)))],
        ..Default::default()
    };
    let draft = |regression| crate::practices::PracticeDefinition {
        analysis_kind: Some(REGRESSION_KIND.into()),
        regression,
        parts: vec![
            part("B", Some(REGRESSION_KIND), None),
            part("A", Some("estadistico"), Some(weighted(true))),
        ],
        ..Default::default()
    };
    assert_eq!(
        regression_line(compare(published, draft(None)).changes),
        ["Cambia la regresión de la parte B (ponderada → común)"]
    );
    let published_common = crate::practices::PracticeDefinition {
        analysis_kind: Some(REGRESSION_KIND.into()),
        regression: Some(weighted(true)),
        parts: vec![part("A", Some(REGRESSION_KIND), Some(weighted(false)))],
        ..Default::default()
    };
    let mut reverse = draft(Some(weighted(true)));
    reverse.parts[1].regression = Some(weighted(false));
    assert_eq!(
        regression_line(compare(published_common, reverse).changes),
        ["Cambia la regresión de la parte B (común → ponderada)"]
    );
    let published = crate::practices::PracticeDefinition {
        analysis_kind: Some(REGRESSION_KIND.into()),
        parts: vec![part("A", Some(REGRESSION_KIND), Some(weighted(true)))],
        ..Default::default()
    };
    assert_eq!(
        regression_line(compare(published, flat(REGRESSION_KIND, None)).changes),
        ["Cambia la regresión (ponderada → común)"]
    );
}

#[tokio::test]
async fn export_and_import_keep_the_regression_only_where_there_is_a_regression() {
    let (pool, _dir) = setup().await;
    p1_partes(&pool).await;
    let export = |id: &'static str| {
        let pool = pool.clone();
        async move {
            crate::practices::export_template(&pool, id, crate::practices::ExportSource::Borrador)
                .await
                .unwrap()
                .unwrap()
        }
    };
    let import = |mut template: crate::practices::PracticeTemplate| {
        let pool = pool.clone();
        async move {
            template.name = format!("Copia {}", template.name);
            let copy = crate::practices::import_template(&pool, &template, "u1")
                .await
                .unwrap();
            crate::practices::definition(&pool, &copy.id)
                .await
                .unwrap()
                .unwrap()
        }
    };
    crate::practices::set_regression(&pool, "fluidos-1", None, Some(&weighted(true)))
        .await
        .unwrap();
    let template = export("fluidos-1").await;
    assert_eq!(template.regression, Some(weighted(true)));
    assert_eq!(import(template).await.regression, Some(weighted(true)));
    let mut template = export("fluidos-1").await;
    template.parts = vec![crate::practices::TemplatePart {
        title: "Serie".into(),
        analysis_kind: Some(crate::practices::REGRESSION_KIND.into()),
        regression: Some(weighted(false)),
        ..Default::default()
    }];
    let def = import(template).await;
    assert_eq!(def.regression, Some(weighted(true)));
    assert_eq!(def.parts[0].regression, Some(weighted(false)));

    let mut template = export("p1-partes").await;
    template.regression = Some(weighted(true));
    template.parts[0].regression = Some(weighted(true));
    let def = import(template).await;
    assert!(def.regression.is_none());
    assert!(def.parts.iter().all(|p| p.regression.is_none()));
}

fn instrumented(symbol: &str, values: &[f64]) -> (PracticeQuantity, MeasurementInput) {
    (
        PracticeQuantity {
            unit: "A".into(),
            ..quantity(symbol)
        },
        MeasurementInput {
            instrument_id: Some("i1".into()),
            scale_id: Some("s1".into()),
            ..measurement(symbol, values)
        },
    )
}

fn given_per_point(
    symbol: &str,
    values: &[f64],
    u: Option<f64>,
) -> (PracticeQuantity, MeasurementInput) {
    (
        PracticeQuantity {
            is_given: true,
            given_k: 2.0,
            ..quantity(symbol)
        },
        MeasurementInput {
            given_u: u,
            ..measurement(symbol, values)
        },
    )
}

fn weighted_with(
    inputs: Vec<(PracticeQuantity, MeasurementInput)>,
    results: &[PracticeResult],
    x: &str,
    y: &str,
) -> FormAnalysis {
    let (quantities, measurements): (Vec<_>, Vec<_>) = inputs.into_iter().unzip();
    compute_regresion_weighted(
        &quantities,
        &[],
        results,
        &[],
        &[],
        &[("s1".to_string(), fab_scale())].into(),
        x,
        y,
        &measurements,
        crate::uncertainty::DEFAULT_K,
        true,
        5.0,
    )
    .unwrap()
}

fn u_a(value: f64) -> f64 {
    type_b_in(&fab_scale(), "A", value).0
}

#[test]
fn weighted_regression_weighs_only_with_u_of_py_and_keeps_the_given_quantity_as_shared() {
    let (px, py, g) = (
        [1.0, 2.0, 3.0, 4.0],
        [2.0, 4.1, 5.9, 8.2],
        [2.0, 5.0, 7.0, 9.0],
    );
    let a = weighted_with(
        vec![
            (quantity("px"), measurement("px", &px)),
            instrumented("py", &py),
            given_per_point("g", &g, Some(0.4)),
        ],
        &[],
        "px",
        "py*g",
    );
    let reg = a.regression.as_ref().unwrap();
    assert!(reg.weighted, "{:?}", a.warnings);
    let points: Vec<(f64, f64)> = (0..4).map(|i| (px[i], py[i] * g[0])).collect();
    assert_eq!(reg.points, points);
    let u_y: Vec<f64> = (0..4).map(|i| g[0] * u_a(py[i])).collect();
    let (fit, _) = crate::analysis::weighted_linear_regression("x", "y", &points, &u_y).unwrap();
    assert!(
        close(reg.slope, fit.slope, 1e-12),
        "{} {}",
        reg.slope,
        fit.slope
    );
    assert!(close(reg.u_slope, fit.u_slope, 1e-12));
    assert_eq!(reg.shared, vec!["g".to_string()]);
    let expected = reg.u_slope.hypot(reg.slope / g[0] * 0.2);
    assert!(close(reg.u_slope_total.unwrap(), expected, 1e-9));
}

#[test]
fn weighted_regression_takes_the_full_u_of_a_quantity_on_both_axes() {
    let (i, v) = ([1.0, 2.0, 3.0, 4.0], [3.0, 4.5, 5.4, 6.1]);
    let a = weighted_with(
        vec![instrumented("I", &i), instrumented("V", &v)],
        &[],
        "I",
        "V/I",
    );
    let reg = a.regression.as_ref().unwrap();
    assert!(reg.weighted, "{:?}", a.warnings);
    let points: Vec<(f64, f64)> = (0..4).map(|k| (i[k], v[k] / i[k])).collect();
    let u_y: Vec<f64> = (0..4)
        .map(|k| (u_a(v[k]) / i[k]).hypot(v[k] / (i[k] * i[k]) * u_a(i[k])))
        .collect();
    let (fit, _) = crate::analysis::weighted_linear_regression("x", "y", &points, &u_y).unwrap();
    assert!(close(reg.slope, fit.slope, 1e-12));
    assert!(close(reg.u_slope, fit.u_slope, 1e-12));
}

#[test]
fn a_result_with_a_given_quantity_keeps_its_correlation_with_the_slope() {
    let py = [2.0, 4.1, 5.9, 8.2];
    let a = weighted_with(
        vec![
            (quantity("px"), measurement("px", &[1.0, 2.0, 3.0, 4.0])),
            instrumented("py", &py),
            given_per_point("g", &[2.0, 2.0, 2.0, 2.0], Some(0.4)),
        ],
        &[result("R", "slope*g")],
        "px",
        "py*g",
    );
    let reg = a.regression.as_ref().unwrap();
    assert!(reg.weighted && reg.shared == ["g"], "{:?}", a.warnings);
    let r = a.derived.iter().find(|d| d.symbol == "R").unwrap();
    let expected = (2.0 * reg.u_slope).hypot(2.0 * reg.slope * 0.2);
    assert!(close(r.u, expected, 1e-9), "{} {expected}", r.u);
}

#[test]
fn weighted_regression_warns_when_a_weight_comes_from_a_kink() {
    let px = [1.0, 2.0, 3.0, 4.0];
    let a = weighted_with(
        vec![
            (quantity("px"), measurement("px", &px)),
            instrumented("py", &[2.0, 5.0, 9.0, 12.0]),
        ],
        &[],
        "px",
        "math::abs(py - 5)",
    );
    assert!(a.regression.as_ref().unwrap().weighted, "{:?}", a.warnings);
    assert!(
        a.warnings.iter().any(|w| w
            == "El ajuste ponderado toma la incertidumbre de y en un quiebre de la fórmula del eje y (punto 2); el peso de ese punto es aproximado."),
        "{:?}",
        a.warnings
    );
}

#[tokio::test]
async fn leaving_the_linear_regression_clears_the_weighted_fit() {
    let (pool, _dir) = setup().await;
    crate::practices::set_regression(&pool, "fluidos-1", None, Some(&weighted(true)))
        .await
        .unwrap();
    for kind in ["curva", crate::practices::REGRESSION_KIND] {
        crate::practices::set_analysis_kind(&pool, "fluidos-1", kind)
            .await
            .unwrap();
    }
    let def = crate::practices::definition(&pool, "fluidos-1")
        .await
        .unwrap()
        .unwrap();
    assert!(def.regression.is_none());

    p1_partes(&pool).await;
    let definition = || async {
        crate::practices::definition(&pool, "p1-partes")
            .await
            .unwrap()
            .unwrap()
    };
    let with_kind = |mut def: crate::practices::PracticeDefinition, kind: &str| {
        def.parts[0].analysis_kind = Some(kind.into());
        def.analysis_kind = Some(kind.into());
        def
    };
    let def = with_kind(definition().await, crate::practices::REGRESSION_KIND);
    crate::practices::save_part_kinds(&pool, &def, &def.parts[0].id)
        .await
        .unwrap();
    let part = def.parts[0].id.clone();
    crate::practices::set_regression(&pool, "p1-partes", Some(&part), Some(&weighted(true)))
        .await
        .unwrap();
    assert_eq!(definition().await.parts[0].regression, Some(weighted(true)));
    let def = with_kind(definition().await, "estadistico");
    crate::practices::save_part_kinds(&pool, &def, &def.parts[0].id)
        .await
        .unwrap();
    let def = with_kind(definition().await, crate::practices::REGRESSION_KIND);
    crate::practices::save_part_kinds(&pool, &def, &def.parts[0].id)
        .await
        .unwrap();
    assert!(definition().await.parts[0].regression.is_none());

    crate::practices::set_regression(&pool, "p1-partes", None, Some(&weighted(true)))
        .await
        .unwrap();
    for (changed, kinds, practice) in [
        (1, ["estadistico", "curva"], "curva"),
        (1, ["estadistico", "estadistico"], "estadistico"),
        (
            0,
            [crate::practices::REGRESSION_KIND, "estadistico"],
            crate::practices::REGRESSION_KIND,
        ),
    ] {
        let mut def = definition().await;
        for (part, kind) in def.parts.iter_mut().zip(kinds) {
            part.analysis_kind = Some(kind.into());
        }
        def.analysis_kind = Some(practice.into());
        crate::practices::save_part_kinds(&pool, &def, &def.parts[changed].id.clone())
            .await
            .unwrap();
    }
    let def = definition().await;
    assert_eq!(def.regression, Some(weighted(true)));
    assert_eq!(
        def.part_view(&def.parts[0]).regression,
        Some(weighted(true))
    );
}

async fn appreciation_scale(
    pool: &SqlitePool,
    b_model: &str,
    appreciation: f64,
    unit: &str,
) -> (String, String) {
    let course = db::create_course(
        pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let instrument = uuid::Uuid::new_v4().to_string();
    let scale = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
         VALUES (?1, ?2, 'Cronómetro', 'analogico', 'tiempo', ?3, '2026-01-01')",
    )
    .bind(&instrument)
    .bind(&course.id)
    .bind(unit)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO instrument_scales (id, instrument_id, label, step, appreciation, b_model, unit, created_at) \
         VALUES (?1, ?2, 'escala', ?3, ?3, ?4, ?5, '2026-01-01')",
    )
    .bind(&scale)
    .bind(&instrument)
    .bind(appreciation)
    .bind(b_model)
    .bind(unit)
    .execute(pool)
    .await
    .unwrap();
    (instrument, scale)
}

async fn t_quantity(pool: &SqlitePool) -> PracticeQuantity {
    crate::practices::definition(pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap()
        .quantities
        .into_iter()
        .find(|q| q.symbol == "T")
        .unwrap()
}

async fn t_with_appreciation(
    pool: &SqlitePool,
    (instrument, scale): &(String, String),
    appreciation: Option<f64>,
) -> QuantityComputation {
    let t = t_quantity(pool).await;
    let measurements = vec![MeasurementInput {
        quantity_id: t.id.clone(),
        instrument_id: Some(instrument.clone()),
        scale_id: Some(scale.clone()),
        operator_replicas: Some(vec![vec![1.0, 1.0, 1.0]]),
        appreciation,
        ..Default::default()
    }];
    analyze(pool, "p1-estadistica", &measurements)
        .await
        .unwrap()
        .determinations
        .swap_remove(0)
        .quantities
        .into_iter()
        .find(|q| q.symbol == "T")
        .unwrap()
}

#[tokio::test]
async fn the_entered_appreciation_replaces_the_scale_one() {
    let (pool, _dir) = setup().await;
    let unit = t_quantity(&pool).await.unit;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &unit).await;
    let entered = t_with_appreciation(&pool, &scale, Some(0.5)).await;
    assert!(close(entered.result.u_b, 0.5 / 6f64.sqrt(), 1e-12));
    assert_eq!(
        entered.appreciation,
        Some(Appreciation {
            value: 0.5,
            unit: unit.clone()
        })
    );
    let default = t_with_appreciation(&pool, &scale, None).await;
    assert!(close(default.result.u_b, 1.0 / 6f64.sqrt(), 1e-12));
    assert_eq!(default.appreciation, None);
}

#[tokio::test]
async fn the_entered_appreciation_is_converted_to_the_quantity_unit() {
    let (pool, _dir) = setup().await;
    assert_eq!(t_quantity(&pool).await.unit, "s");
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, "ms").await;
    let entered = t_with_appreciation(&pool, &scale, Some(0.5)).await;
    assert!(close(entered.result.u_b, 0.0005 / 6f64.sqrt(), 1e-12));
}

#[tokio::test]
async fn only_determinations_on_the_common_scale_use_the_entered_appreciation() {
    let (pool, _dir) = setup().await;
    let t = t_quantity(&pool).await;
    let (common_instrument, common_scale) =
        appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let (own_instrument, own_scale) = appreciation_scale(&pool, "apreciacion", 2.0, &t.unit).await;
    let measurements = vec![MeasurementInput {
        quantity_id: t.id.clone(),
        instrument_id: Some(common_instrument),
        scale_id: Some(common_scale),
        operator_replicas: Some(vec![vec![1.0, 1.0], vec![1.0, 1.0]]),
        operator_instruments: Some(vec![InstrumentChoice {
            instrument_id: Some(own_instrument),
            scale_id: Some(own_scale),
            ..Default::default()
        }]),
        appreciation: Some(0.5),
        ..Default::default()
    }];
    let analysis = analyze(&pool, "p1-estadistica", &measurements)
        .await
        .unwrap();
    let t_of = |k: usize| {
        analysis.determinations[k]
            .quantities
            .iter()
            .find(|q| q.symbol == "T")
            .unwrap()
    };
    assert!(close(t_of(0).result.u_b, 2.0 / 6f64.sqrt(), 1e-12));
    assert_eq!(t_of(0).appreciation, None);
    assert!(close(t_of(1).result.u_b, 0.5 / 6f64.sqrt(), 1e-12));
    assert_eq!(t_of(1).appreciation.as_ref().map(|a| a.value), Some(0.5));
}

#[tokio::test]
async fn the_entered_appreciation_is_ignored_on_other_models() {
    let (pool, _dir) = setup().await;
    let unit = t_quantity(&pool).await.unit;
    let scale = appreciation_scale(&pool, "resolucion", 1.0, &unit).await;
    let entered = t_with_appreciation(&pool, &scale, Some(0.5)).await;
    let default = t_with_appreciation(&pool, &scale, None).await;
    assert_eq!(entered.result.u_b, default.result.u_b);
    assert_eq!(entered.appreciation, None);
}

#[tokio::test]
async fn an_invalid_entered_appreciation_falls_back_to_the_scale_one() {
    let (pool, _dir) = setup().await;
    let unit = t_quantity(&pool).await.unit;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &unit).await;
    let default = t_with_appreciation(&pool, &scale, None).await;
    for bad in [-1.0, 0.0, f64::NAN] {
        let entered = t_with_appreciation(&pool, &scale, Some(bad)).await;
        assert_eq!(entered.result.u_b, default.result.u_b, "{bad}");
        assert_eq!(entered.appreciation, None, "{bad}");
    }
}

#[tokio::test]
async fn an_appreciation_needs_readings_on_the_common_scale_and_keeps_its_unit() {
    let (pool, _dir) = setup_with_course_teacher().await;
    let course = db::create_course(
        &pool,
        db::CreateCourse {
            name: "Curso".into(),
            term: "2026".into(),
            institute_id: None,
        },
    )
    .await
    .unwrap();
    let group = db::create_group(
        &pool,
        &course.id,
        db::CreateGroup {
            name: "Grupo 1".into(),
            subgroup_count: Some(4),
            group_type: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let user = db::users(&pool)
        .await
        .unwrap()
        .into_iter()
        .find(|u| u.email.as_deref() == Some("docente@quantify.local"))
        .unwrap();
    let t = t_quantity(&pool).await;
    let (common_instrument, common_scale) =
        appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let (own_instrument, own_scale) = appreciation_scale(&pool, "apreciacion", 2.0, &t.unit).await;
    let own = InstrumentChoice {
        instrument_id: Some(own_instrument),
        scale_id: Some(own_scale),
        ..Default::default()
    };
    let measurements = vec![MeasurementInput {
        quantity_id: t.id.clone(),
        instrument_id: Some(common_instrument),
        scale_id: Some(common_scale),
        operator_replicas: Some(vec![vec![1.0, 1.1], vec![2.0, 2.1], vec![]]),
        operator_instruments: Some(vec![own.clone(), own]),
        appreciation: Some(0.5),
        ..Default::default()
    }];
    let input = |measurements: &[MeasurementInput]| FormSubmissionInput {
        course_id: course.id.clone(),
        group_id: group.id.clone(),
        practice_id: "p1-estadistica".into(),
        measurements: measurements.to_vec(),
        meta: None,
        subgroup_number: None,
        student_results: vec![],
        student_comment: None,
        practice_version: None,
    };
    let err = create_form_submission(&pool, &user, input(&measurements))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "\"{}\" (T): la apreciación solo se aplica a la escala común de la magnitud.",
            t.name
        )
    );

    let mut measurements = measurements;
    measurements[0].operator_instruments = None;
    sqlx::query("UPDATE instruments SET course_id = ?1")
        .bind(&course.id)
        .execute(&pool)
        .await
        .unwrap();
    let created = create_form_submission(&pool, &user, input(&measurements))
        .await
        .unwrap();
    let id = &created.id;
    let units = || async {
        db::measurements_for(&pool, id)
            .await
            .unwrap()
            .into_iter()
            .map(|m| m.appreciation_unit)
            .collect::<Vec<_>>()
    };
    assert_eq!(units().await, vec![Some(t.unit.clone()); 4]);
    sqlx::query("UPDATE instrument_scales SET unit = 'ms'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM submission_measurements")
        .execute(&pool)
        .await
        .unwrap();
    measurements[0].appreciation_unit = Some(t.unit.clone());
    let mut conn = pool.acquire().await.unwrap();
    submission::insert_measurements(&mut conn, id, &measurements, &Default::default())
        .await
        .unwrap();
    drop(conn);
    assert_eq!(units().await, vec![Some(t.unit.clone()); 4]);
}

#[tokio::test]
async fn appreciations_are_checked_only_where_they_apply() {
    let (pool, _dir) = setup().await;
    let mut def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    let t = t_quantity(&pool).await;
    let (instrument, scale) = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let measurement = |operator_replicas: Vec<Vec<f64>>, appreciation: f64| {
        vec![MeasurementInput {
            quantity_id: t.id.clone(),
            instrument_id: Some(instrument.clone()),
            scale_id: Some(scale.clone()),
            operator_replicas: Some(operator_replicas),
            appreciation: Some(appreciation),
            ..Default::default()
        }]
    };
    submission::check_appreciations(&pool, None, &def, &measurement(vec![vec![], vec![]], 0.0))
        .await
        .unwrap();
    submission::check_appreciations(&pool, None, &def, &measurement(vec![vec![1.0]], 0.5))
        .await
        .unwrap();
    def.quantities
        .iter_mut()
        .find(|q| q.id == t.id)
        .unwrap()
        .is_given = true;
    submission::check_appreciations(&pool, None, &def, &measurement(vec![vec![], vec![]], 0.5))
        .await
        .unwrap();
    let err =
        submission::check_appreciations(&pool, None, &def, &measurement(vec![vec![1.0]], 0.5))
            .await
            .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!("\"{}\" (T): una magnitud dato no usa apreciación.", t.name)
    );
}

#[tokio::test]
async fn a_determination_copying_the_common_scale_uses_the_entered_appreciation() {
    let (pool, _dir) = setup().await;
    let t = t_quantity(&pool).await;
    let (common_instrument, common_scale) =
        appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let (own_instrument, own_scale) = appreciation_scale(&pool, "apreciacion", 2.0, &t.unit).await;
    let measurements = vec![MeasurementInput {
        quantity_id: t.id.clone(),
        instrument_id: Some(common_instrument.clone()),
        scale_id: Some(common_scale.clone()),
        operator_replicas: Some(vec![vec![1.0, 1.0], vec![1.0, 1.0]]),
        operator_instruments: Some(vec![
            InstrumentChoice {
                instrument_id: Some(common_instrument),
                scale_id: Some(common_scale),
                ..Default::default()
            },
            InstrumentChoice {
                instrument_id: Some(own_instrument),
                scale_id: Some(own_scale),
                ..Default::default()
            },
        ]),
        appreciation: Some(0.5),
        ..Default::default()
    }];
    let def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    submission::check_appreciations(&pool, None, &def, &measurements)
        .await
        .unwrap();
    let analysis = analyze(&pool, "p1-estadistica", &measurements)
        .await
        .unwrap();
    let t_of = |k: usize| {
        analysis.determinations[k]
            .quantities
            .iter()
            .find(|q| q.symbol == "T")
            .unwrap()
    };
    assert!(close(t_of(0).result.u_b, 0.5 / 6f64.sqrt(), 1e-12));
    assert_eq!(t_of(0).appreciation.as_ref().map(|a| a.value), Some(0.5));
    assert!(close(t_of(1).result.u_b, 2.0 / 6f64.sqrt(), 1e-12));
    assert_eq!(t_of(1).appreciation, None);
}

fn t_by_determination(
    quantity_id: &str,
    (instrument, scale): &(String, String),
    appreciations: &[Option<f64>],
) -> MeasurementInput {
    MeasurementInput {
        quantity_id: quantity_id.into(),
        operator_replicas: Some(vec![vec![2.0, 2.0]; appreciations.len()]),
        operator_instruments: Some(
            appreciations
                .iter()
                .map(|&appreciation| InstrumentChoice {
                    instrument_id: Some(instrument.clone()),
                    scale_id: Some(scale.clone()),
                    appreciation,
                    ..Default::default()
                })
                .collect(),
        ),
        ..Default::default()
    }
}

fn t_per_determination(analysis: &FormAnalysis) -> Vec<(f64, Option<f64>)> {
    analysis
        .determinations
        .iter()
        .map(|d| d.quantities.iter().find(|q| q.symbol == "T").unwrap())
        .map(|q| (q.result.u_b, q.appreciation.as_ref().map(|a| a.value)))
        .collect()
}

#[tokio::test]
async fn each_determination_uses_its_own_appreciation() {
    let (pool, _dir) = setup().await;
    let t = t_quantity(&pool).await;
    for (unit, factor) in [("s", 1.0), ("ms", 0.001)] {
        let scale = appreciation_scale(&pool, "apreciacion", 1.0, unit).await;
        let m = t_by_determination(&t.id, &scale, &[Some(0.5), None, Some(0.2)]);
        let found = t_per_determination(&analyze(&pool, "p1-estadistica", &[m]).await.unwrap());
        let expected = [(0.5, Some(0.5)), (1.0, None), (0.2, Some(0.2))];
        assert_eq!(found.len(), expected.len());
        for ((u_b, shown), (a, entered)) in found.into_iter().zip(expected) {
            assert!(close(u_b, a * factor / 6f64.sqrt(), 1e-12), "{unit} {a}");
            assert_eq!(shown, entered);
        }
    }
}

#[tokio::test]
async fn an_own_appreciation_wins_over_the_common_one() {
    let (pool, _dir) = setup().await;
    let t = t_quantity(&pool).await;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let m = MeasurementInput {
        instrument_id: Some(scale.0.clone()),
        scale_id: Some(scale.1.clone()),
        appreciation: Some(0.5),
        ..t_by_determination(&t.id, &scale, &[Some(0.2), None, Some(-1.0)])
    };
    let found = t_per_determination(&analyze(&pool, "p1-estadistica", &[m]).await.unwrap());
    for ((u_b, shown), (a, entered)) in
        found
            .into_iter()
            .zip([(0.2, Some(0.2)), (0.5, Some(0.5)), (1.0, None)])
    {
        assert!(close(u_b, a / 6f64.sqrt(), 1e-12), "{a}");
        assert_eq!(shown, entered);
    }
}

#[tokio::test]
async fn the_average_uses_the_appreciation_of_each_determination() {
    let (pool, _dir) = setup().await;
    let mut def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    def.determinations.as_mut().unwrap().average = true;
    let t = t_quantity(&pool).await;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let length = MeasurementInput {
        quantity_id: def
            .quantities
            .iter()
            .find(|q| q.symbol == "L")
            .unwrap()
            .id
            .clone(),
        values: vec![1.0],
        ..Default::default()
    };
    let m = t_by_determination(&t.id, &scale, &[Some(0.5), None, Some(0.2)]);
    let analysis = analyze_definition(&pool, &def, &[m, length]).await.unwrap();
    let average = analysis
        .derived
        .iter()
        .find(|d| d.symbol == "g_medio")
        .unwrap();
    let squares: f64 = [0.5f64, 1.0, 0.2].iter().map(|a| a * a / 6.0).sum();
    let g_over_t = std::f64::consts::PI.powi(2);
    assert!(close(average.u, g_over_t * squares.sqrt() / 3.0, 1e-9));
}

#[tokio::test]
async fn own_appreciations_are_checked_with_their_determination() {
    let (pool, _dir) = setup().await;
    let mut def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    let t = t_quantity(&pool).await;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let other_model = appreciation_scale(&pool, "resolucion", 1.0, &t.unit).await;
    let (course,): (String,) = sqlx::query_as("SELECT course_id FROM instruments WHERE id = ?1")
        .bind(&scale.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let second = |scale_id: Option<&str>, appreciation: f64| {
        let mut m = t_by_determination(&t.id, &scale, &[Some(0.5), Some(appreciation)]);
        m.operator_instruments.as_mut().unwrap()[1].scale_id = scale_id.map(Into::into);
        [m]
    };
    let own = Some(scale.1.as_str());
    let positive = "la apreciación tiene que ser un número mayor que 0";
    for (scale_id, appreciation, course_id, problem) in [
        (own, 0.0, None, positive),
        (own, -1.0, None, positive),
        (own, f64::NAN, None, positive),
        (own, f64::INFINITY, None, positive),
        (None, 0.5, None, "elegiste una apreciación sin escala"),
        (Some("no-existe"), 0.5, None, "la escala elegida no existe"),
        (
            Some(other_model.1.as_str()),
            0.5,
            Some(course.as_str()),
            "la escala elegida no es de este curso",
        ),
        (
            Some(other_model.1.as_str()),
            0.5,
            None,
            "la escala elegida no usa apreciación",
        ),
    ] {
        let err = submission::check_appreciations(
            &pool,
            course_id,
            &def,
            &second(scale_id, appreciation),
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("\"{}\" (T), Operador 2: {problem}.", t.name)
        );
    }
    submission::check_appreciations(&pool, Some(&course), &def, &second(own, 0.2))
        .await
        .unwrap();
    let mut without_readings = second(own, 0.0);
    without_readings[0].operator_replicas.as_mut().unwrap()[1].clear();
    submission::check_appreciations(&pool, None, &def, &without_readings)
        .await
        .unwrap();

    def.determinations.as_mut().unwrap().label = " ".into();
    let err = submission::check_appreciations(&pool, None, &def, &second(own, 0.0))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!("\"{}\" (T), determinación 2: {positive}.", t.name)
    );

    def.determinations.as_mut().unwrap().label = "Operador".into();
    def.quantities
        .iter_mut()
        .find(|q| q.id == t.id)
        .unwrap()
        .is_given = true;
    let mut given = second(own, 0.5);
    given[0].operator_instruments.as_mut().unwrap()[0].appreciation = None;
    let err = submission::check_appreciations(&pool, None, &def, &given)
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "\"{}\" (T), Operador 2: una magnitud dato no usa apreciación.",
            t.name
        )
    );
}

#[tokio::test]
async fn a_common_appreciation_no_determination_uses_is_rejected() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    let t = t_quantity(&pool).await;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let with_common = |own: &[Option<f64>]| {
        [MeasurementInput {
            instrument_id: Some(scale.0.clone()),
            scale_id: Some(scale.1.clone()),
            appreciation: Some(0.5),
            ..t_by_determination(&t.id, &scale, own)
        }]
    };
    submission::check_appreciations(&pool, None, &def, &with_common(&[Some(0.2), None]))
        .await
        .unwrap();
    let mut unread = with_common(&[Some(0.2), None]);
    unread[0].operator_replicas.as_mut().unwrap()[1].clear();
    for unused in [with_common(&[Some(0.2), Some(0.3)]), unread] {
        let err = submission::check_appreciations(&pool, None, &def, &unused)
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "{:?} (T): la apreciación de la magnitud no se usa: cada determinación en la escala común trae la suya.",
                t.name
            )
        );
    }
}

#[tokio::test]
async fn own_appreciations_keep_their_unit() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "p1-estadistica")
        .await
        .unwrap()
        .unwrap();
    let t = t_quantity(&pool).await;
    let scale = appreciation_scale(&pool, "apreciacion", 1.0, "ms").await;
    let mut measurements = [t_by_determination(
        &t.id,
        &scale,
        &[None, Some(0.5), Some(0.2)],
    )];
    let (_, scales) = engines::analyze_with_scales(&pool, &def, &measurements)
        .await
        .unwrap();
    submission::settle_appreciation_units(&def, &mut measurements, &scales, false).unwrap();
    let units: Vec<_> = measurements[0]
        .operator_instruments
        .iter()
        .flatten()
        .map(|c| c.appreciation_unit.as_deref())
        .collect();
    assert_eq!(units, [None, Some("ms"), Some("ms")]);

    measurements[0].operator_instruments.as_mut().unwrap()[1].appreciation_unit = Some("s".into());
    let err = submission::settle_appreciation_units(&def, &mut measurements, &scales, false)
        .unwrap_err()
        .to_string();
    assert!(
        err.starts_with(&format!(
            "\"{}\" (T), Operador 2: la unidad de la escala cambió",
            t.name
        )),
        "{err}"
    );
    measurements[0].operator_replicas.as_mut().unwrap()[1].clear();
    submission::settle_appreciation_units(&def, &mut measurements, &scales, false).unwrap();
}

#[tokio::test]
async fn a_per_point_quantity_exposes_the_entered_appreciation() {
    let (pool, _dir) = setup().await;
    let def = crate::practices::definition(&pool, "viscosidad")
        .await
        .unwrap()
        .unwrap();
    let q = |sym: &str| def.quantities.iter().find(|q| q.symbol == sym).unwrap();
    let t = q("t");
    assert!(t.measured_per_point());
    let (instrument, scale) = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let mk = |sym: &str, values: Vec<f64>, given_u: Option<f64>| MeasurementInput {
        quantity_id: q(sym).id.clone(),
        values,
        given_u,
        ..Default::default()
    };
    let analyze_with = |appreciation: Option<f64>| {
        let measurements = vec![
            mk("R", vec![1e-3, 2e-3], None),
            MeasurementInput {
                quantity_id: t.id.clone(),
                instrument_id: Some(instrument.clone()),
                scale_id: Some(scale.clone()),
                point_replicas: Some(vec![vec![20.0, 20.0, 20.0], vec![5.0, 5.0, 5.0]]),
                appreciation,
                ..Default::default()
            },
            mk("dx", vec![0.20], Some(1e-3)),
            mk("rho_e", vec![7800.0], None),
            mk("rho_f", vec![1260.0], None),
            mk("g", vec![9.8], Some(0.01)),
            mk("Temp", vec![20.0], None),
        ];
        let pool = pool.clone();
        async move { analyze(&pool, "viscosidad", &measurements).await.unwrap() }
    };
    let entered = analyze_with(Some(0.2)).await;
    assert_eq!(
        entered.point_appreciations.get("t"),
        Some(&Appreciation {
            value: 0.2,
            unit: t.unit.clone()
        })
    );
    let default = analyze_with(None).await;
    assert!(default.point_appreciations.is_empty());
}

#[test]
fn point_appreciations_only_list_quantities_the_analysis_uses() {
    let scale = InstrumentScale {
        b_model: "apreciacion".into(),
        appreciation: Some(1.0),
        unit: "mm".into(),
        ..fab_scale()
    };
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), scale)].into();
    let on_scale = |symbol: &str, values: &[f64]| MeasurementInput {
        instrument_id: Some("i1".into()),
        scale_id: Some("s1".into()),
        appreciation: Some(0.5),
        ..measurement(symbol, values)
    };
    let a = compute_regresion_weighted(
        &[quantity("px"), quantity("py"), quantity("pz")],
        &[],
        &[],
        &[],
        &[],
        &scales,
        "px",
        "py",
        &[
            measurement("px", &[1.0, 2.0, 3.0]),
            on_scale("py", &[2.0, 4.1, 5.9]),
            on_scale("pz", &[7.0, 7.0, 7.0]),
        ],
        crate::uncertainty::DEFAULT_K,
        false,
        5.0,
    )
    .unwrap();
    let listed: Vec<&str> = a.point_appreciations.keys().map(String::as_str).collect();
    assert_eq!(listed, ["py"]);
}

#[tokio::test]
async fn a_regression_reports_the_appreciation_of_the_shared_scalars_it_uses() {
    use crate::practices::{PracticeDefinition, PracticePart, PracticeSection};
    let (pool, _dir) = setup().await;
    let (instrument, scale) = appreciation_scale(&pool, "apreciacion", 1.0, "mm").await;
    let scalar = |symbol: &str| PracticeQuantity {
        per_point: false,
        ..quantity(symbol)
    };
    let def = PracticeDefinition {
        analysis_kind: Some("regresion_lineal".into()),
        x_formula: Some("px".into()),
        y_formula: Some("py*b".into()),
        quantities: vec![
            quantity("px"),
            quantity("py"),
            scalar("b"),
            scalar("c"),
            scalar("spare"),
            scalar("empty"),
        ],
        results: vec![result("m", "slope*c"), result("n", "slope + empty")],
        ..Default::default()
    };
    let measurements = |appreciation: Option<f64>| {
        let on_scale = |symbol: &str, values: &[f64]| MeasurementInput {
            instrument_id: Some(instrument.clone()),
            scale_id: Some(scale.clone()),
            appreciation,
            ..measurement(symbol, values)
        };
        vec![
            measurement("px", &[1.0, 2.0, 3.0]),
            measurement("py", &[2.0, 4.1, 5.9]),
            on_scale("b", &[1.0]),
            on_scale("c", &[3.0]),
            on_scale("spare", &[4.0]),
            on_scale("empty", &[]),
        ]
    };
    let listed =
        |a: &FormAnalysis| -> Vec<String> { a.point_appreciations.keys().cloned().collect() };

    let entered = analyze_definition(&pool, &def, &measurements(Some(0.5)))
        .await
        .unwrap();
    let default = analyze_definition(&pool, &def, &measurements(None))
        .await
        .unwrap();
    assert!(entered.derived[0].u < default.derived[0].u);
    assert_eq!(listed(&entered), ["b", "c"]);
    assert_eq!(
        entered.point_appreciations["c"],
        Appreciation {
            value: 0.5,
            unit: "mm".into()
        }
    );
    assert!(default.point_appreciations.is_empty());

    let parted = PracticeDefinition {
        parts: vec![PracticePart {
            id: "a".into(),
            title: "A".into(),
            ..Default::default()
        }],
        sections: vec![PracticeSection {
            id: "s".into(),
            part_id: Some("a".into()),
            quantities: vec!["px".into(), "py".into(), "b".into()],
            results: vec!["m".into(), "n".into()],
            ..Default::default()
        }],
        ..def
    };
    let a = analyze_definition(&pool, &parted, &measurements(Some(0.5)))
        .await
        .unwrap();
    let shared = a.quantities.iter().find(|q| q.symbol == "c").unwrap();
    assert_eq!(shared.appreciation.as_ref().map(|x| x.value), Some(0.5));
    assert_eq!(a.parts[0].analysis_kind, "regresion_lineal");
    assert_eq!(listed(&a.parts[0].analysis), ["b"]);
}

#[test]
fn point_appreciations_skip_quantities_without_readings() {
    let scale = InstrumentScale {
        b_model: "apreciacion".into(),
        appreciation: Some(1.0),
        unit: "mm".into(),
        ..fab_scale()
    };
    let scales: HashMap<String, InstrumentScale> = [("s1".to_string(), scale)].into();
    let listed = |pz: MeasurementInput| -> Vec<String> {
        regression_with(
            &[quantity("px"), quantity("py"), quantity("pz")],
            &[],
            &[],
            &[point_result("twice", "2*pz")],
            &scales,
            &[
                measurement("px", &[1.0, 2.0, 3.0]),
                measurement("py", &[2.0, 4.1, 5.9]),
                MeasurementInput {
                    instrument_id: Some("i1".into()),
                    scale_id: Some("s1".into()),
                    appreciation: Some(0.5),
                    ..pz
                },
            ],
        )
        .point_appreciations
        .into_keys()
        .collect()
    };
    assert_eq!(listed(measurement("pz", &[7.0, 7.0, 7.0])), ["pz"]);
    assert!(listed(measurement("pz", &[])).is_empty());
    let empty_groups = MeasurementInput {
        point_replicas: Some(vec![vec![], vec![], vec![]]),
        ..measurement("pz", &[])
    };
    assert!(listed(empty_groups).is_empty());
}

#[tokio::test]
async fn curve_point_appreciations_skip_quantities_only_on_the_axes() {
    use crate::practices::{PracticeCurve, PracticeDefinition};
    let (pool, _dir) = setup().await;
    let (instrument, scale) = appreciation_scale(&pool, "apreciacion", 1.0, "mm").await;
    let def = PracticeDefinition {
        analysis_kind: Some("curva".into()),
        quantities: vec![quantity("f"), quantity("V")],
        intermediates: vec![intermediate("q", "2*V", false)],
        curves: vec![PracticeCurve {
            x_formula: "f".into(),
            y_formula: "q".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let on_scale = |m: MeasurementInput| MeasurementInput {
        instrument_id: Some(instrument.clone()),
        scale_id: Some(scale.clone()),
        appreciation: Some(0.5),
        ..m
    };
    let measurements = vec![
        on_scale(measurement("f", &[1.0, 2.0, 3.0])),
        on_scale(measurement("V", &[1.0, 2.0, 3.0])),
    ];
    let a = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let listed: Vec<&str> = a.point_appreciations.keys().map(String::as_str).collect();
    assert_eq!(listed, ["V"]);
}

#[tokio::test]
async fn an_appreciation_without_readings_is_not_reported() {
    let (pool, _dir) = setup().await;
    let t = t_quantity(&pool).await;
    let (instrument, scale) = appreciation_scale(&pool, "apreciacion", 1.0, &t.unit).await;
    let measurements = vec![MeasurementInput {
        quantity_id: t.id.clone(),
        instrument_id: Some(instrument),
        scale_id: Some(scale),
        appreciation: Some(0.5),
        ..Default::default()
    }];
    let analysis = analyze(&pool, "p1-estadistica", &measurements)
        .await
        .unwrap();
    let all = analysis
        .quantities
        .iter()
        .chain(analysis.determinations.iter().flat_map(|d| &d.quantities));
    assert!(all
        .filter(|q| q.symbol == "T")
        .all(|q| q.appreciation.is_none()));
}
