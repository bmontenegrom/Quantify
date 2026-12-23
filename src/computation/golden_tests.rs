use super::tests::setup;
use super::*;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct GoldenMeasurement {
    symbol: String,
    #[serde(default)]
    values: Vec<f64>,
    #[serde(default)]
    given_u: Option<f64>,
    #[serde(default)]
    point_replicas: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    operator_replicas: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    scale: Option<String>,
}

#[derive(Deserialize)]
struct GoldenInput {
    practice_id: String,
    measurements: Vec<GoldenMeasurement>,
    #[serde(default)]
    expansion: Option<crate::practices::Expansion>,
}

async fn apply_expansion(pool: &sqlx::SqlitePool, input: &GoldenInput) {
    crate::practices::set_expansion(pool, &input.practice_id, None, input.expansion.as_ref())
        .await
        .unwrap();
}

async fn negate_positions(pool: &sqlx::SqlitePool, practice_id: &str) {
    for table in [
        "practice_quantities",
        "practice_results",
        "practice_parts",
        "practice_sections",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET position = -position WHERE practice_id = ?1"
        )))
        .bind(practice_id)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
}

fn strip_ids(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for key in ["quantity_id", "instrument_id", "scale_id"] {
                map.remove(key);
            }
            map.values_mut().for_each(strip_ids);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_ids),
        _ => {}
    }
}

fn sorted_lists(value: &mut Value) {
    match value {
        Value::Object(map) => map.values_mut().for_each(sorted_lists),
        Value::Array(items) => {
            items.iter_mut().for_each(sorted_lists);
            if items
                .iter()
                .all(|item| item.is_object() || item.is_string())
            {
                items.sort_by_key(|item| item.to_string());
            }
        }
        _ => {}
    }
}

fn diff(path: &str, actual: &Value, expected: &Value) -> Option<String> {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            let tol = if e == 0.0 { 1e-12 } else { 1e-9 * e.abs() };
            ((a - e).abs() > tol).then(|| format!("{path}: {a} != {e} (esperado)"))
        }
        (Value::Array(a), Value::Array(e)) => {
            if a.len() != e.len() {
                return Some(format!(
                    "{path}: {} elementos != {} (esperado)",
                    a.len(),
                    e.len()
                ));
            }
            a.iter()
                .zip(e)
                .enumerate()
                .find_map(|(i, (a, e))| diff(&format!("{path}[{i}]"), a, e))
        }
        (Value::Object(a), Value::Object(e)) => {
            let mut keys: Vec<_> = a.keys().chain(e.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find_map(|k| match (a.get(k), e.get(k)) {
                (Some(a), Some(e)) => diff(&format!("{path}.{k}"), a, e),
                (Some(_), None) => Some(format!("{path}.{k}: sobra (no está en el esperado)")),
                _ => Some(format!("{path}.{k}: falta")),
            })
        }
        _ => (actual != expected).then(|| format!("{path}: {actual} != {expected} (esperado)")),
    }
}

type Scales = Vec<(String, String, String)>;

async fn golden_setup() -> (sqlx::SqlitePool, tempfile::TempDir, Scales) {
    let (pool, dir) = setup().await;
    crate::db::seed_academic(&pool).await.unwrap();
    crate::instruments::seed_instruments(&pool, "fisica-experimental-i-2026")
        .await
        .unwrap();
    let scales = sqlx::query_as(
        "SELECT i.name || ' / ' || s.label, i.id, s.id \
         FROM instrument_scales s JOIN instruments i ON i.id = s.instrument_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    (pool, dir, scales)
}

fn golden_inputs() -> Vec<PathBuf> {
    let mut inputs: Vec<PathBuf> = std::fs::read_dir(golden_dir())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".input.json"))
        .collect();
    inputs.sort();
    inputs
}

fn read_input(path: &Path) -> GoldenInput {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn expected_path(input_path: &Path) -> PathBuf {
    PathBuf::from(
        input_path
            .to_string_lossy()
            .replace(".input.json", ".expected.json"),
    )
}

async fn golden_measurements(
    pool: &sqlx::SqlitePool,
    input: &GoldenInput,
    practice_id: &str,
    scales: &Scales,
) -> Vec<MeasurementInput> {
    let def = crate::practices::definition(pool, practice_id)
        .await
        .unwrap()
        .unwrap_or_else(|| panic!("no existe la práctica {practice_id}"));
    input
        .measurements
        .iter()
        .map(|m| {
            let quantity_id = def
                .quantities
                .iter()
                .find(|q| q.symbol == m.symbol)
                .unwrap_or_else(|| panic!("{practice_id}: no existe {}", m.symbol))
                .id
                .clone();
            let (instrument_id, scale_id) = match &m.scale {
                Some(name) => {
                    let (_, inst, scale) = scales
                        .iter()
                        .find(|(n, _, _)| n == name)
                        .unwrap_or_else(|| panic!("no existe la escala {name}"));
                    (Some(inst.clone()), Some(scale.clone()))
                }
                None => (None, None),
            };
            MeasurementInput {
                quantity_id,
                instrument_id,
                scale_id,
                values: m.values.clone(),
                given_u: m.given_u,
                point_replicas: m.point_replicas.clone(),
                operator_replicas: m.operator_replicas.clone(),
                operator_instruments: None,
                ..Default::default()
            }
        })
        .collect()
}

async fn analysis_value(
    pool: &sqlx::SqlitePool,
    practice_id: &str,
    measurements: &[MeasurementInput],
) -> Value {
    let analysis = analyze(pool, practice_id, measurements)
        .await
        .unwrap_or_else(|e| panic!("{practice_id}: analyze falló: {e:#}"));
    let mut value = serde_json::to_value(&analysis).unwrap();
    strip_ids(&mut value);
    strip_k(&mut value, 2.0);
    value
}

fn rename_parts(value: &mut Value, names: &std::collections::HashMap<String, String>) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v {
                    Value::String(id) if key == "part_id" => {
                        if let Some(name) = names.get(id.as_str()) {
                            *id = name.clone();
                        }
                    }
                    _ => rename_parts(v, names),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rename_parts(v, names)),
        _ => {}
    }
}

#[tokio::test]
async fn golden_practices_match_after_export_import() {
    let (pool, _dir, scales) = golden_setup().await;
    let mut failures = Vec::new();
    for input_path in golden_inputs() {
        let input = read_input(&input_path);
        let source = &input.practice_id;
        apply_expansion(&pool, &input).await;
        let template = crate::practices::export_template(
            &pool,
            source,
            crate::practices::ExportSource::Borrador,
        )
        .await
        .unwrap()
        .unwrap();
        let copy = crate::practices::import_template(&pool, &template, "u1")
            .await
            .unwrap();
        let parts = |id: String| {
            let pool = pool.clone();
            async move {
                let def = crate::practices::definition(&pool, &id)
                    .await
                    .unwrap()
                    .unwrap();
                def.parts.into_iter().map(|p| p.id).collect::<Vec<_>>()
            }
        };
        let names = parts(copy.id.clone())
            .await
            .into_iter()
            .zip(parts(source.clone()).await)
            .collect();
        let measurements = golden_measurements(&pool, &input, &copy.id, &scales).await;
        let mut actual = analysis_value(&pool, &copy.id, &measurements).await;
        rename_parts(&mut actual, &names);
        let expected: Value =
            serde_json::from_str(&std::fs::read_to_string(expected_path(&input_path)).unwrap())
                .unwrap();
        if let Some(d) = diff("", &actual, &expected) {
            failures.push(format!("{source}: {d}"));
        }
    }
    assert!(
        failures.is_empty(),
        "exportar e importar cambió el análisis:\n  {}",
        failures.join("\n  ")
    );
}

#[tokio::test]
async fn golden_practices_match() {
    let (pool, _dir, scales) = golden_setup().await;
    let update = std::env::var("QUANTIFY_UPDATE_GOLDEN").is_ok_and(|v| v == "1");
    let inputs = golden_inputs();
    for practice in crate::db::practices(&pool).await.unwrap() {
        let input = golden_dir().join(format!("{}.input.json", practice.id));
        assert!(
            inputs.contains(&input),
            "falta tests/golden/{}.input.json (cada práctica sembrada necesita su golden)",
            practice.id
        );
    }

    let mut failures = Vec::new();
    for input_path in &inputs {
        let input = read_input(input_path);
        apply_expansion(&pool, &input).await;
        let measurements = golden_measurements(&pool, &input, &input.practice_id, &scales).await;
        let mut actual = analysis_value(&pool, &input.practice_id, &measurements).await;
        let expected_path = expected_path(input_path);
        if update {
            let pretty = serde_json::to_string_pretty(&actual).unwrap() + "\n";
            std::fs::write(&expected_path, pretty).unwrap();
            continue;
        }
        let expected: Value = match std::fs::read_to_string(&expected_path) {
            Ok(text) => serde_json::from_str(&text).unwrap(),
            Err(_) => {
                failures.push(format!(
                    "{}: falta {} (generalo con QUANTIFY_UPDATE_GOLDEN=1)",
                    input.practice_id,
                    expected_path.display()
                ));
                continue;
            }
        };
        if let Some(d) = diff("", &actual, &expected) {
            failures.push(format!("{}: {d}", input.practice_id));
        }

        negate_positions(&pool, &input.practice_id).await;
        let mut reordered = analysis_value(&pool, &input.practice_id, &measurements).await;
        negate_positions(&pool, &input.practice_id).await;
        sorted_lists(&mut reordered);
        sorted_lists(&mut actual);
        if let Some(d) = diff("", &reordered, &actual) {
            failures.push(format!("{}: al reordenar, {d}", input.practice_id));
        }
    }
    assert!(
        failures.is_empty(),
        "el análisis cambió respecto de tests/golden (si es intencional, regenerá con \
         QUANTIFY_UPDATE_GOLDEN=1 cargo test golden):\n  {}",
        failures.join("\n  ")
    );
}

fn collect_derived(
    value: &Value,
    determination: Option<usize>,
    out: &mut std::collections::HashMap<String, (f64, f64)>,
) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                match (key.as_str(), v) {
                    ("determinations", Value::Array(items)) => {
                        for (i, item) in items.iter().enumerate() {
                            collect_derived(item, Some(i + 1), out);
                        }
                    }
                    ("derived", Value::Array(items)) => {
                        for item in items {
                            let symbol = item["symbol"].as_str().unwrap();
                            let name = format!(
                                "{symbol}{}",
                                determination.map(|k| k.to_string()).unwrap_or_default()
                            );
                            let number = |key: &str| item[key].as_f64().unwrap_or(f64::NAN);
                            let previous =
                                out.insert(name.clone(), (number("value"), number("u_expanded")));
                            assert!(
                                previous.is_none(),
                                "{name} aparece dos veces en el análisis"
                            );
                        }
                    }
                    _ => collect_derived(v, determination, out),
                }
            }
        }
        Value::Array(items) => items
            .iter()
            .for_each(|v| collect_derived(v, determination, out)),
        _ => {}
    }
}

#[tokio::test]
async fn determinations_keep_the_numbers_of_the_hand_written_practices() {
    let (pool, _dir, scales) = golden_setup().await;
    let mut found = std::collections::HashMap::new();
    for id in ["p1-estadistica", "hidrostatica"] {
        let input = read_input(&golden_dir().join(format!("{id}.input.json")));
        let measurements = golden_measurements(&pool, &input, id, &scales).await;
        let mut practice = std::collections::HashMap::new();
        collect_derived(
            &analysis_value(&pool, id, &measurements).await,
            None,
            &mut practice,
        );
        for (symbol, v) in practice {
            assert!(
                found.insert(symbol.clone(), v).is_none(),
                "{symbol} aparece en las dos prácticas"
            );
        }
    }
    let today = [
        ("gamma", 0.014546635478697698, 0.0),
        ("Q1", 215.22443645230533, 0.18698322161452516),
        ("g1", 9.80185493545634, 0.025968686128033363),
        ("g2", 9.80478603911126, 0.04259724965624894),
        ("E1", 0.01666, 0.0002786257944588778),
        ("E2", 0.0165816, 0.00027748016575417225),
        ("E3", 0.0166992, 0.0002792079909599565),
        ("E_medio", 0.016646933333333332, 0.0002762012855269959),
        ("rho1", 7338.235294117647, 458.6085225124983),
        ("rho2", 7372.931442080379, 460.7965887076958),
        ("rho3", 7321.0093896713615, 457.52336722666536),
        ("rho_medio", 7344.058708623129, 458.71304845150377),
        ("gamma1", 0.019600000000000003, 0.00022632130553941764),
        ("gamma2", 0.020384000000000003, 0.00022632130550397843),
        ("gamma3", 0.019208000000000003, 0.00022632130553778247),
        ("gamma_medio", 0.01973066666666667, 0.0),
    ];
    for (symbol, value, u) in today {
        let (got_value, got_u) = found
            .get(symbol)
            .unwrap_or_else(|| panic!("falta {symbol}: {:?}", found.keys()));
        assert!(
            close_enough(*got_value, value) && close_enough(*got_u, u),
            "{symbol}: hoy {value} ± {u}, ahora {got_value} ± {got_u}"
        );
    }
}

fn close_enough(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1e-12)
}

fn scaled_u(
    path: &str,
    scaled: &Value,
    base: &Value,
    hits: &mut std::collections::BTreeSet<String>,
) {
    let close = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - 1.5 * b).abs() <= 1e-9 * b.abs().max(1.0),
        _ => a == b,
    };
    match (scaled, base) {
        (Value::Object(s), Value::Object(b)) => {
            assert_eq!(s.len(), b.len(), "{path}");
            for (key, value) in s {
                let path = format!("{path}.{key}");
                if key.ends_with("_expanded") || key == "u_points" {
                    let flat = |v: &Value| -> Vec<Value> {
                        match v {
                            Value::Array(items) => items
                                .iter()
                                .flat_map(|i| i.as_array().cloned().unwrap_or(vec![i.clone()]))
                                .collect(),
                            v => vec![v.clone()],
                        }
                    };
                    let (s, b) = (flat(value), flat(&b[key]));
                    assert!(
                        s.len() == b.len() && s.iter().zip(&b).all(|(s, b)| close(s, b)),
                        "{path}: {s:?} no es 1,5 × {b:?}"
                    );
                    let kind = path
                        .split('.')
                        .rev()
                        .find(|s| s.parse::<usize>().is_err() && *s != "result" && *s != key);
                    hits.insert(if key == "u_points" {
                        key.clone()
                    } else {
                        kind.unwrap_or("").to_string()
                    });
                } else {
                    scaled_u(&path, value, &b[key], hits);
                }
            }
        }
        (Value::Array(s), Value::Array(b)) => {
            assert_eq!(s.len(), b.len(), "{path}");
            for (i, (s, b)) in s.iter().zip(b).enumerate() {
                scaled_u(&format!("{path}.{i}"), s, b, hits);
            }
        }
        _ => assert_eq!(scaled, base, "{path}"),
    }
}

fn strip_k(analysis: &mut Value, k: f64) {
    let map = analysis.as_object_mut().unwrap();
    assert_eq!(map.remove("k"), Some(serde_json::json!(k)));
    for part in map
        .get_mut("parts")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        strip_k(&mut part["analysis"], k);
    }
}

#[tokio::test]
async fn the_practice_k_expands_every_uncertainty() {
    let (pool, _dir, scales) = golden_setup().await;
    let k3: crate::practices::Expansion = crate::uncertainty::Coverage::K(3.0).into();
    let mut hits = std::collections::BTreeSet::new();
    for input_path in &golden_inputs() {
        let input = read_input(input_path);
        if input.expansion.is_some() {
            continue;
        }
        let id = input.practice_id.as_str();
        let measurements = golden_measurements(&pool, &input, id, &scales).await;
        let base = analysis_value(&pool, id, &measurements).await;
        crate::practices::set_expansion(&pool, id, None, Some(&k3))
            .await
            .unwrap();
        let def = crate::practices::definition(&pool, id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(def.coverage().k(), 3.0);
        let analysis = analyze(&pool, id, &measurements).await.unwrap();
        let mut scaled = serde_json::to_value(&analysis).unwrap();
        strip_ids(&mut scaled);
        strip_k(&mut scaled, 3.0);
        scaled_u(id, &scaled, &base, &mut hits);
    }
    for kind in [
        "quantities",
        "derived",
        "aggregates",
        "u_points",
        "point_results",
        "intermediates",
    ] {
        assert!(hits.contains(kind), "ningún golden cubre {kind}: {hits:?}");
    }
}

#[tokio::test]
async fn golden_p1_estadistica_degrees_of_freedom_by_hand() {
    let (pool, _dir, scales) = golden_setup().await;
    let input = read_input(&golden_dir().join("p1-estadistica.input.json"));
    let measurements = golden_measurements(&pool, &input, &input.practice_id, &scales).await;
    let analysis = analyze(&pool, &input.practice_id, &measurements)
        .await
        .unwrap();
    for q in &analysis.quantities {
        assert_eq!(q.result.nu, f64::INFINITY, "{}", q.symbol);
    }
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs();
    assert_eq!(analysis.determinations.len(), 3);
    for (k, det) in analysis.determinations.iter().enumerate() {
        let t = &det.quantities[0].result;
        let derived = |s: &str| det.derived.iter().find(|d| d.symbol == s).unwrap();
        assert!(!derived("Q").has_uncertainty);
        if t.n == 0 {
            assert!(derived("Q").nu.is_nan());
            assert!(t.nu.is_nan());
            assert!(derived("g").nu.is_nan());
            continue;
        }
        assert_eq!(derived("Q").nu, f64::INFINITY);
        let nu_t = t.u_c.powi(4) / (t.u_a.powi(4) / (t.n - 1) as f64);
        assert!(close(t.nu, nu_t), "operador {}: {} vs {nu_t}", k + 1, t.nu);
        let g = derived("g");
        let c_t = 2.0 * g.value * t.u_c / t.mean;
        let nu = g.u.powi(4) * nu_t / c_t.powi(4);
        assert!(close(g.nu, nu), "g operador {}: {} vs {nu}", k + 1, g.nu);
    }
    let gamma = analysis
        .derived
        .iter()
        .find(|d| d.symbol == "gamma")
        .unwrap();
    assert_eq!(gamma.nu, f64::INFINITY);
}

#[tokio::test]
async fn golden_t_mode_by_hand() {
    let (pool, _dir, scales) = golden_setup().await;
    let run = |name: &'static str| {
        let (pool, scales) = (pool.clone(), scales.clone());
        async move {
            let input = read_input(&golden_dir().join(format!("{name}.input.json")));
            apply_expansion(&pool, &input).await;
            let measurements =
                golden_measurements(&pool, &input, &input.practice_id, &scales).await;
            analyze(&pool, &input.practice_id, &measurements)
                .await
                .unwrap()
        }
    };
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs();
    let p1 = run("p1-estadistica-t").await;
    let l = &p1
        .quantities
        .iter()
        .find(|q| q.symbol == "L")
        .unwrap()
        .result;
    assert!(close(l.u_c, 0.001) && close(l.u_expanded, 1.959963984540054 * 0.001));
    let empty = &p1.determinations[2].quantities[0].result;
    assert_eq!(empty.n, 0);
    assert!(close(empty.u_expanded, 2.0 * empty.u_c));
    assert!(
        p1.warnings
            .iter()
            .all(|w| !w.contains("grados de libertad para t")),
        "{:?}",
        p1.warnings
    );
    let t = &p1.determinations[1].quantities[0].result;
    let (u_a, u_b) = (0.001913112646970911, 0.001 / (2.0 * 3.0_f64.sqrt()));
    let u_c = f64::hypot(u_a, u_b);
    let nu = u_c.powi(4) / (u_a.powi(4) / 4.0);
    assert!(close(t.u_c, u_c) && close(t.nu, nu) && close(nu, 4.184223011867908));
    assert!(close(t.u_expanded, 2.7764451051977987 * u_c));
    assert!(close(t.u_expanded, 0.0053717815341233766));

    let p2 = run("p2-cc-t").await;
    let r1 = &p2
        .quantities
        .iter()
        .find(|q| q.symbol == "R1")
        .unwrap()
        .result;
    let u_r1 = (0.008 * 998.0 + 2.0) / 2.0;
    assert!(close(r1.u_c, u_r1) && close(r1.u_expanded, 1.959963984540054 * u_r1));
    let serie = &p2
        .parts
        .iter()
        .find(|p| p.title == "Serie")
        .unwrap()
        .analysis;
    let ra = &serie
        .quantities
        .iter()
        .find(|q| q.symbol == "RA_s")
        .unwrap()
        .result;
    assert!(close(ra.u_c, 0.5) && close(ra.u_expanded, 0.979981992270027));
}

#[tokio::test]
async fn a_regression_part_with_t_shows_the_shared_quantities_with_t() {
    let (pool, _dir, scales) = golden_setup().await;
    let input = read_input(&golden_dir().join("p3-relajacion.input.json"));
    let mut measurements = golden_measurements(&pool, &input, &input.practice_id, &scales).await;
    let mut def = crate::practices::definition(&pool, &input.practice_id)
        .await
        .unwrap()
        .unwrap();
    def.quantities.push(crate::db::PracticeQuantity {
        id: "c0".into(),
        practice_id: input.practice_id.clone(),
        symbol: "c0".into(),
        name: "c0".into(),
        repeated: true,
        has_uncertainty: true,
        ..Default::default()
    });
    measurements.push(MeasurementInput {
        quantity_id: "c0".into(),
        values: vec![1.0, 2.0, 3.0],
        ..Default::default()
    });
    let r = def
        .quantities
        .iter()
        .find(|q| q.symbol == "R")
        .unwrap()
        .clone();
    def.quantities.push(crate::db::PracticeQuantity {
        id: "c1".into(),
        symbol: "c1".into(),
        name: "c1".into(),
        unit: r.unit.clone(),
        ..def.quantities.last().unwrap().clone()
    });
    let r_measurement = measurements.iter().find(|m| m.quantity_id == r.id).unwrap();
    measurements.push(MeasurementInput {
        quantity_id: "c1".into(),
        instrument_id: r_measurement.instrument_id.clone(),
        scale_id: r_measurement.scale_id.clone(),
        ..Default::default()
    });
    def.results.push(crate::db::PracticeResult {
        id: "d0".into(),
        practice_id: input.practice_id.clone(),
        symbol: "d0".into(),
        name: "d0".into(),
        formula: "2*c0".into(),
        has_uncertainty: true,
        ..Default::default()
    });
    let part = def
        .parts
        .iter_mut()
        .find(|p| p.title == "Parte 2: Desfasaje")
        .unwrap();
    part.expansion = Some(crate::uncertainty::Coverage::T(95.0).into());
    let analysis = analyze_definition(&pool, &def, &measurements)
        .await
        .unwrap();
    let shared = &analysis
        .quantities
        .iter()
        .find(|q| q.symbol == "c0")
        .unwrap()
        .result;
    let u = 1.0 / 3.0_f64.sqrt();
    assert!((shared.u_expanded - 2.0 * u).abs() < 1e-12);
    let regression = analysis
        .parts
        .iter()
        .find(|p| p.title == "Parte 2: Desfasaje")
        .unwrap();
    assert_eq!(regression.analysis_kind, "regresion_lineal");
    let c0 = &regression
        .analysis
        .quantities
        .iter()
        .find(|q| q.symbol == "c0")
        .unwrap()
        .result;
    assert!((c0.u_expanded - 4.302652729696142 * u).abs() < 1e-9);
    let d0 = regression
        .analysis
        .derived
        .iter()
        .find(|d| d.symbol == "d0")
        .unwrap();
    assert!((d0.u - 2.0 * u).abs() < 1e-12 && (d0.nu - 2.0).abs() < 1e-9);
    assert!((d0.u_expanded - 4.302652729696142 * 2.0 * u).abs() < 1e-9);
    let c1 = &regression
        .analysis
        .quantities
        .iter()
        .find(|q| q.symbol == "c1")
        .unwrap()
        .result;
    assert!(c1.n == 0 && c1.u_c > 0.0 && c1.nu.is_nan());
    assert_eq!(c1.u_expanded, 2.0 * c1.u_c);
    let warnings: Vec<&String> = analysis
        .warnings
        .iter()
        .chain(analysis.parts.iter().flat_map(|p| &p.analysis.warnings))
        .collect();
    assert!(
        warnings
            .iter()
            .all(|w| !w.contains("grados de libertad para t")),
        "{warnings:?}"
    );
    let other = analysis
        .parts
        .iter()
        .find(|p| p.title == "Parte 1: Relajación directa")
        .unwrap();
    assert!(other.analysis.quantities.iter().all(|q| q.symbol != "c0"));
    assert!(other.analysis.derived.iter().all(|d| d.symbol != "d0"));
}

#[tokio::test]
async fn golden_p2_cc_compatibility_by_hand() {
    let (pool, _dir, scales) = golden_setup().await;
    let input = read_input(&golden_dir().join("p2-cc.input.json"));
    let measurements = golden_measurements(&pool, &input, &input.practice_id, &scales).await;
    let analysis = analyze(&pool, &input.practice_id, &measurements)
        .await
        .unwrap();
    let all: std::collections::BTreeMap<_, _> = std::iter::once(&analysis.compatibility)
        .chain(analysis.parts.iter().map(|p| &p.analysis.compatibility))
        .flatten()
        .collect();
    let c = all[&"VR1_s_t".to_string()];
    let t = (1.536 - 1.533497234173325) / f64::hypot(0.00484, 0.010978391384667174);
    assert!((c.statistic - t).abs() < 1e-9 && (t - 0.2086).abs() < 1e-4);
    assert!((c.critical - 1.959963984540054).abs() < 1e-9);
    assert_eq!(
        (c.nu, c.tails.as_str(), c.alpha),
        (f64::INFINITY, "dos", 5.0)
    );
    assert!(c.compatible);
    assert_eq!(all.len(), 6);
}
