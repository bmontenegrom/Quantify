use super::dual::{eval_dual, Dual};
use super::formula::{compile_formula, eval_compiled, CONSTANTS};
use super::{
    AggregateComputation, CurveSpec, DerivedComputation, DeterminationComputation, FormAnalysis,
    LiveValue, MeasurementInput, PartAnalysis, PointResultComputation, QuantityComputation,
    RegressionResult, ScatterResult,
};
use crate::analysis;
use crate::db::{InstrumentScale, PracticeQuantity, PracticeResult};
use crate::practices::{PracticeAggregate, PracticeIntermediate, PracticePointResult};
use crate::uncertainty::{self, BModel, Coverage, ScaleSpec};
use evalexpr::Node;
use std::collections::HashMap;

/// La especificación del tipo B de una escala del catálogo, en la unidad de la escala.
///
/// ```
/// use quantify::db::InstrumentScale;
/// use quantify::uncertainty::BModel;
/// let escala = InstrumentScale {
///     id: "s1".into(),
///     instrument_id: "i1".into(),
///     label: "200 mm".into(),
///     full_scale: Some(200.0),
///     step: 0.01,
///     appreciation: None,
///     internal_res: None,
///     internal_res_u: None,
///     b_model: "resolucion".into(),
///     spec_pct_reading: None,
///     spec_step_coeff: None,
///     spec_fixed: None,
///     u_cal_pct: 0.0,
///     u_cal_fixed: 0.0,
///     unit: "mm".into(),
///     position: 0,
/// };
/// let spec = quantify::computation::scale_spec(&escala).unwrap();
/// assert!(matches!(spec.b_model, BModel::Resolucion));
/// assert_eq!(spec.step, 0.01);
/// ```
pub fn scale_spec(scale: &InstrumentScale) -> anyhow::Result<ScaleSpec> {
    let b_model = match scale.b_model.as_str() {
        "resolucion" => BModel::Resolucion,
        "apreciacion" => BModel::Apreciacion,
        "fabricante" => BModel::Fabricante,
        other => {
            anyhow::bail!("la escala tiene un modelo de incertidumbre desconocido: {other}")
        }
    };
    Ok(ScaleSpec {
        b_model,
        step: scale.step,
        appreciation: scale.appreciation.filter(|a| a.is_finite() && *a > 0.0),
        spec_pct_reading: scale.spec_pct_reading.unwrap_or(0.0),
        spec_step_coeff: scale.spec_step_coeff.unwrap_or(0.0),
        spec_fixed: scale.spec_fixed.unwrap_or(0.0),
        u_cal_pct: scale.u_cal_pct,
        u_cal_fixed: scale.u_cal_fixed,
    })
}

fn scale_to_quantity(scale: &InstrumentScale, unit: &str) -> Result<(f64, f64), String> {
    use crate::units::Mismatch;
    crate::units::conversion(&scale.unit, unit).map_err(|mismatch| {
        let why = match mismatch {
            Mismatch::Incompatible => format!(
                "la escala mide en {} y la magnitud está en {}",
                scale.unit.trim(),
                unit.trim()
            ),
            Mismatch::Unknown(u) => format!("no se reconoce la unidad {u}"),
        };
        format!(
            "{why}: la incertidumbre de la escala \"{}\" no se convirtió",
            scale.label
        )
    })
}

type TypeB = Box<dyn Fn(f64) -> f64>;

fn scale_type_b(
    quantity: &PracticeQuantity,
    scale_id: Option<&str>,
    scales: &HashMap<String, InstrumentScale>,
    appreciation: Option<f64>,
    has_values: bool,
    warnings: &mut Vec<String>,
) -> anyhow::Result<Option<TypeB>> {
    let Some(scale_id) = scale_id else {
        return Ok(None);
    };
    let Some(scale) = scales.get(scale_id) else {
        anyhow::bail!("la escala seleccionada no existe");
    };
    let mut spec = scale_spec(scale)?;
    if matches!(spec.b_model, BModel::Apreciacion) && appreciation.is_some() {
        spec.appreciation = appreciation;
    }
    let (factor, offset) = scale_to_quantity(scale, &quantity.unit).unwrap_or_else(|w| {
        if has_values {
            warnings.push(format!("\"{}\" ({}): {w}.", quantity.name, quantity.symbol));
        }
        (1.0, 0.0)
    });
    Ok(Some(Box::new(move |mean| {
        uncertainty::type_b(&spec, (mean - offset) / factor) * factor
    })))
}

pub(crate) const ENDPOINT_SUFFIXES: [&str; 4] = ["_first", "_first2", "_last", "_last2"];

fn endpoint_of(symbol: &str) -> Option<(&str, &'static str)> {
    ENDPOINT_SUFFIXES
        .into_iter()
        .find_map(|suffix| Some((symbol.strip_suffix(suffix)?, suffix)))
}

type PointUs<'a> = HashMap<&'a str, Vec<(f64, f64, f64)>>;

fn u_at(point_us: &PointUs, symbol: &str, i: usize) -> (f64, f64, f64) {
    point_us
        .get(symbol)
        .and_then(|v| v.get(i).or_else(|| v.last()))
        .copied()
        .unwrap_or((f64::NAN, f64::NAN, f64::INFINITY))
}

fn expanded_quietly(coverage: Coverage, u: f64, nu: f64) -> f64 {
    uncertainty::expand(u, coverage.factor(nu).unwrap_or(uncertainty::DEFAULT_K))
}

fn expanded(
    coverage: Coverage,
    (u, nu): (f64, f64),
    fit_undefined: bool,
    symbol: &str,
    warnings: &mut Vec<String>,
) -> f64 {
    let factor = coverage.factor(nu);
    if fit_undefined && factor.is_none() && u.is_finite() && u > 0.0 {
        let w = format!("{symbol}{T_FALLBACK}");
        if !warnings.contains(&w) {
            warnings.push(w);
        }
    }
    uncertainty::expand(u, factor.unwrap_or(uncertainty::DEFAULT_K))
}

const T_FALLBACK: &str = ": sin grados de libertad para t, U con k = 2.";

fn merge_t_fallback_warnings(warnings: &mut Vec<String>) {
    let Some(at) = warnings.iter().position(|w| w.ends_with(T_FALLBACK)) else {
        return;
    };
    let symbols: Vec<&str> = warnings
        .iter()
        .filter_map(|w| w.strip_suffix(T_FALLBACK))
        .collect();
    let merged = format!(
        "Sin grados de libertad para t ({}): U con k = 2.",
        symbols.join(", ")
    );
    warnings.retain(|w| !w.ends_with(T_FALLBACK));
    warnings.insert(at, merged);
}

fn point_uncertainties<'a>(
    quantities: &[&'a PracticeQuantity],
    by_quantity: &HashMap<&str, &MeasurementInput>,
    scales: &HashMap<String, InstrumentScale>,
    warnings: &mut Vec<String>,
) -> PointUs<'a> {
    let mut out = HashMap::new();
    for &q in quantities {
        let Some(m) = by_quantity.get(q.id.as_str()) else {
            continue;
        };
        let replicas = m.point_replica_matrix();
        let has_values = replicas.iter().any(|r| !r.is_empty());
        let type_b = match scale_type_b(
            q,
            m.instrument_for(None).1,
            scales,
            m.appreciation_for(None),
            has_values,
            warnings,
        ) {
            Ok(type_b) => type_b,
            Err(e) => {
                warnings.push(format!(
                    "\"{}\" ({}): {e}; los resultados que la usan quedan sin incertidumbre.",
                    q.name, q.symbol
                ));
                out.insert(
                    q.symbol.as_str(),
                    vec![(f64::NAN, f64::NAN, f64::INFINITY); replicas.len().max(1)],
                );
                continue;
            }
        };
        let per_point = replicas
            .iter()
            .map(|values| match &type_b {
                Some(type_b) => uncertainty::measured_with(values, uncertainty::DEFAULT_K, type_b),
                None => uncertainty::measured_quantity(values, None, uncertainty::DEFAULT_K),
            })
            .map(|r| (r.u_c, r.u_b, r.nu))
            .collect();
        out.insert(q.symbol.as_str(), per_point);
    }
    out
}

struct RunCtx<'a> {
    compiled: &'a CompiledIntermediates<'a>,
    inputs: PointInputs<'a>,
    per_point: std::collections::HashSet<&'a str>,
    on_means: HashMap<&'a str, bool>,
    formulas: &'a HashMap<&'a str, &'a Node>,
    point_us: &'a PointUs<'a>,
    us: &'a Us,
    means: Option<&'a HashMap<String, f64>>,
    exact: Option<&'a HashMap<&'a str, f64>>,
    factors: &'a [Factor<'a>],
    coverage: Coverage,
}

#[derive(Default)]
struct RunState<'a> {
    reps: HashMap<&'a str, Vec<f64>>,
    failed: std::collections::HashSet<&'a str>,
}

struct RunU {
    u: f64,
    nu: f64,
    kink: bool,
    fit_undefined: bool,
    missing: bool,
    replicas: Vec<f64>,
}

impl RunU {
    fn checked(&self, value: f64, not_derivable: &mut bool, on_kink: &mut bool) -> f64 {
        if !value.is_finite() || self.missing {
            return f64::NAN;
        }
        *not_derivable |= !self.u.is_finite();
        *on_kink |= self.kink && self.u > 0.0;
        self.u
    }
}

impl<'a> RunCtx<'a> {
    fn new(
        inputs: PointInputs<'a>,
        quantities: &'a [PracticeQuantity],
        compiled: &'a CompiledIntermediates<'a>,
        formulas: &'a HashMap<&'a str, &'a Node>,
        point_us: &'a PointUs<'a>,
        us: &'a Us,
        coverage: Coverage,
    ) -> Self {
        Self {
            compiled,
            inputs,
            per_point: per_point_quantity_symbols(quantities).collect(),
            on_means: compiled
                .iter()
                .map(|(it, _)| (it.symbol.as_str(), it.on_means))
                .collect(),
            formulas,
            point_us,
            us,
            means: None,
            exact: None,
            factors: &[],
            coverage,
        }
    }

    fn reached(&self, tree: &Node, state: &RunState, n_reps: usize) -> (bool, bool) {
        let mut stack: Vec<&str> = tree.iter_variable_identifiers().collect();
        let mut seen = std::collections::HashSet::new();
        let (mut unpaired, mut failed) = (false, false);
        while let Some(s) = stack.pop() {
            if !seen.insert(s) {
                continue;
            }
            if let (Some(&on_means), Some(r)) = (self.on_means.get(s), state.reps.get(s)) {
                unpaired |= on_means || (r.len() != n_reps && r.len() != 1);
                failed |= state.failed.contains(s);
            }
            if let Some(t) = self.formulas.get(s) {
                stack.extend(t.iter_variable_identifiers());
            }
        }
        (unpaired, failed)
    }

    fn run_u(
        &self,
        tree: &Node,
        on_means: bool,
        i: usize,
        ctx: &PointContext,
        state: &RunState,
    ) -> RunU {
        let replicas = point_intermediate(on_means, tree, &self.inputs, &state.reps, i);
        let (unpaired, failed) = self.reached(tree, state, replicas.len());
        let per_replica = !on_means && replicas.iter().all(|v| v.is_finite()) && !unpaired;
        let missing = std::cell::Cell::new(failed);
        let varies = |s: &str| {
            per_replica
                && self
                    .inputs
                    .symbol_to_id
                    .get(s)
                    .is_some_and(|id| !self.inputs.broadcastable.contains(id))
        };
        let leaf = |s: &str| {
            let v = self
                .means
                .and_then(|m| m.get(s))
                .or_else(|| ctx.get(s))
                .copied()
                .unwrap_or(f64::NAN);
            let (v, u, nu) = if self.point_us.contains_key(s) {
                let (u_c, u_b, nu) = u_at(self.point_us, s, i);
                if varies(s) {
                    (v, u_b, f64::INFINITY)
                } else {
                    (v, u_c, nu)
                }
            } else if self.per_point.contains(s) {
                (f64::NAN, f64::NAN, f64::INFINITY)
            } else if let Some(&exact) = self.exact.and_then(|e| e.get(s)) {
                (exact, 0.0, f64::INFINITY)
            } else {
                let (u, nu) = self.us.get(s).copied().unwrap_or(NO_U);
                (v, u, nu)
            };
            missing.set(missing.get() || !v.is_finite() || !u.is_finite());
            (v, u, nu)
        };
        let propagated = propagate(tree, self.formulas, &leaf, self.factors);
        let (u, nu) = if per_replica {
            let u_a = uncertainty::type_a(&replicas).2;
            let dof = replicas.len().saturating_sub(1) as f64;
            let parts = [(u_a, dof), (propagated.u, propagated.nu)];
            (
                uncertainty::combine(u_a, propagated.u),
                if propagated.nu.is_nan() {
                    f64::NAN
                } else {
                    uncertainty::welch_satterthwaite(&parts)
                },
            )
        } else {
            (propagated.u, propagated.nu)
        };
        RunU {
            u,
            nu,
            kink: propagated.kink,
            fit_undefined: propagated.fit_undefined,
            missing: missing.get(),
            replicas,
        }
    }
}

struct ReplicaPoints {
    type_a: Vec<(f64, f64)>,
    varied: std::collections::HashSet<String>,
}

type ReplicaGroups<'a> = std::collections::BTreeMap<usize, Vec<(&'a str, &'a [f64])>>;

fn per_replica_points(
    tree: &Node,
    deps: &HashMap<&str, &Node>,
    leaf_point: &HashMap<String, (&str, usize, f64)>,
    run_leaves: &HashMap<String, (usize, bool)>,
    inputs: &PointInputs,
    leaf: &dyn Fn(&str) -> (f64, f64, f64),
) -> ReplicaPoints {
    let (points, on_means) = replica_groups(tree, deps, leaf_point, run_leaves, inputs);
    let mut out = ReplicaPoints {
        type_a: Vec::new(),
        varied: std::collections::HashSet::new(),
    };
    let (order, vars) = dependencies(tree, deps);
    for (k, leaves) in points {
        let n = leaves.iter().map(|(_, r)| r.len()).max().unwrap_or(0);
        if n == 0
            || on_means.contains(&k)
            || leaves.iter().any(|(_, r)| !r.is_empty() && r.len() != n)
        {
            continue;
        }
        let (fixed, varying) = bind_group(&vars, &leaves, leaf);
        let values: Vec<f64> = (0..n)
            .map(|r| replica_value(tree, deps, &order, fixed.clone(), &varying, r))
            .collect();
        if values.iter().all(|v| v.is_finite()) {
            out.type_a
                .push((uncertainty::type_a(&values).2, (n - 1) as f64));
            out.varied.extend(
                leaves
                    .iter()
                    .filter(|(_, r)| !r.is_empty())
                    .map(|(l, _)| l.to_string()),
            );
        }
    }
    out
}

fn replica_groups<'a>(
    tree: &'a Node,
    deps: &HashMap<&str, &'a Node>,
    leaf_point: &HashMap<String, (&str, usize, f64)>,
    run_leaves: &HashMap<String, (usize, bool)>,
    inputs: &'a PointInputs,
) -> (ReplicaGroups<'a>, std::collections::HashSet<usize>) {
    let mut stack: Vec<(&str, bool, Option<usize>)> = tree
        .iter_variable_identifiers()
        .map(|v| (v, false, None))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut points = ReplicaGroups::default();
    let mut on_means = std::collections::HashSet::new();
    let mut add_leaf = |s: &'a str, under_means: bool, run: Option<usize>| {
        let Some(&(id, k, _)) = leaf_point.get(s) else {
            return;
        };
        let g = run.unwrap_or(k);
        if under_means {
            on_means.insert(g);
        }
        let group = points.entry(g).or_default();
        if !group.iter().any(|(l, _)| *l == s) {
            group.push((s, inputs.replicas_at(id, k)));
        }
    };
    while let Some((s, under_means, run)) = stack.pop() {
        if !seen.insert((s, under_means, run)) {
            continue;
        }
        add_leaf(s, under_means, run);
        let (under_means, run) = match run_leaves.get(s) {
            Some(&(i, means)) => (under_means || means, Some(i)),
            None => (under_means, run),
        };
        if let Some(t) = deps.get(s) {
            stack.extend(t.iter_variable_identifiers().map(|v| (v, under_means, run)));
        }
    }
    on_means.extend(shared_groups(&points));
    (points, on_means)
}

fn shared_groups(points: &ReplicaGroups) -> Vec<usize> {
    let mut groups_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for (&g, leaves) in points {
        for (l, _) in leaves.iter().filter(|(_, r)| !r.is_empty()) {
            groups_of.entry(l).or_default().push(g);
        }
    }
    groups_of
        .into_values()
        .filter(|gs| gs.len() > 1)
        .flatten()
        .collect()
}

type BoundGroup<'a> = (HashMap<&'a str, f64>, Vec<(&'a str, &'a [f64])>);

fn bind_group<'a>(
    vars: &[&'a str],
    leaves: &[(&str, &'a [f64])],
    leaf: &dyn Fn(&str) -> (f64, f64, f64),
) -> BoundGroup<'a> {
    let mut fixed = HashMap::new();
    let mut varying = Vec::new();
    for &s in vars {
        match leaves.iter().find(|(l, _)| *l == s) {
            Some(&(_, reps)) if !reps.is_empty() => varying.push((s, reps)),
            _ => {
                fixed.insert(s, leaf(s).0);
            }
        }
    }
    (fixed, varying)
}

fn replica_value<'a>(
    tree: &Node,
    deps: &HashMap<&str, &Node>,
    order: &[&'a str],
    mut bound: HashMap<&'a str, f64>,
    varying: &[(&'a str, &[f64])],
    r: usize,
) -> f64 {
    bound.extend(varying.iter().map(|&(s, reps)| (s, reps[r])));
    for &name in order {
        let value = eval_compiled(deps[name], &bound);
        bound.insert(name, value);
    }
    eval_compiled(tree, &bound)
}

struct Load<'a> {
    symbol: &'a str,
    u: f64,
    nu: f64,
    slope: f64,
    intercept: f64,
}

fn u_warning(
    (the, of_the): (&str, &str),
    subject: &str,
    not_derivable: bool,
    on_kink: bool,
) -> Option<String> {
    if not_derivable {
        Some(format!(
            "La incertidumbre {of_the} {subject} no se puede calcular en alguna corrida: la fórmula no es derivable ahí (p. ej. una raíz en 0) o falta la de una magnitud."
        ))
    } else if on_kink {
        Some(format!(
            "En alguna corrida, {the} {subject} cae justo en un quiebre de la fórmula (un valor absoluto en 0 o un mínimo/máximo empatado): la incertidumbre se calculó con una sola de las ramas (la de mayor incertidumbre), así que puede no ser exacta."
        ))
    } else {
        None
    }
}

fn intermediate_uncertainties<'a>(
    run: &RunCtx<'a>,
    contexts: &[PointContext],
    warnings: &mut Vec<String>,
) -> (Vec<PointResultComputation>, Vec<RunState<'a>>) {
    let compiled = run.compiled;
    let mut out: Vec<PointResultComputation> = compiled
        .iter()
        .map(|(it, _)| PointResultComputation {
            symbol: it.symbol.clone(),
            name: it.name.clone(),
            unit: it.unit.clone(),
            values: Vec::new(),
            u: Vec::new(),
            u_expanded: Vec::new(),
            nu: Vec::new(),
        })
        .collect();
    let mut not_derivable = vec![false; compiled.len()];
    let mut on_kink = vec![false; compiled.len()];
    let mut runs: HashMap<&str, usize> = HashMap::new();
    for (it, tree) in compiled {
        let own = tree
            .iter_variable_identifiers()
            .filter_map(|v| {
                runs.get(v).copied().or_else(|| {
                    run.per_point.contains(v).then(|| {
                        run.inputs
                            .symbol_to_id
                            .get(v)
                            .and_then(|id| run.inputs.point_values.get(id))
                            .map_or(0, Vec::len)
                    })
                })
            })
            .min()
            .unwrap_or(contexts.len());
        runs.insert(it.symbol.as_str(), own.min(contexts.len()));
    }
    let mut states = Vec::with_capacity(contexts.len());
    for (i, ctx) in contexts.iter().enumerate() {
        let mut state = RunState::default();
        for (k, (it, tree)) in compiled.iter().enumerate() {
            let symbol = it.symbol.as_str();
            if i >= runs[symbol] {
                let replicas = point_intermediate(it.on_means, tree, &run.inputs, &state.reps, i);
                state.reps.insert(symbol, replicas);
                continue;
            }
            let r = run.run_u(tree, it.on_means, i, ctx, &state);
            let value = ctx.get(&it.symbol).copied().unwrap_or(f64::NAN);
            let u = r.checked(value, &mut not_derivable[k], &mut on_kink[k]);
            if !u.is_finite() {
                state.failed.insert(symbol);
            }
            state.reps.insert(symbol, r.replicas);
            out[k].values.push(value);
            out[k].u.push(u);
            let nu = uncertainty::nu_of(u, r.nu);
            out[k].nu.push(nu);
            out[k].u_expanded.push(expanded(
                run.coverage,
                (u, nu),
                r.fit_undefined,
                &it.symbol,
                warnings,
            ));
        }
        states.push(state);
    }
    for (k, (it, _)) in compiled.iter().enumerate() {
        let subject = format!(
            "intermedia \"{}\" ({} = {})",
            it.name, it.symbol, it.formula
        );
        warnings.extend(u_warning(
            ("la", "de la"),
            &subject,
            not_derivable[k],
            on_kink[k],
        ));
    }
    out.retain(|r| !r.values.is_empty());
    (out, states)
}

#[allow(clippy::too_many_arguments)]
fn compute_quantities(
    quantities: &[&PracticeQuantity],
    by_quantity: &HashMap<&str, &MeasurementInput>,
    scales: &HashMap<String, InstrumentScale>,
    operator: Option<usize>,
    coverage: Coverage,
    means: &mut HashMap<String, f64>,
    us: &mut Us,
    warnings: &mut Vec<String>,
) -> anyhow::Result<Vec<QuantityComputation>> {
    let mut computed = Vec::with_capacity(quantities.len());
    for &quantity in quantities {
        let measurement = by_quantity.get(quantity.id.as_str()).copied();
        let instrument = measurement.map_or((None, None), |m| m.instrument_for(operator));
        let values = quantity_values(measurement, operator);
        let appreciation = measurement
            .and_then(|m| m.appreciation_for(operator))
            .filter(|_| !quantity.is_given && !values.is_empty())
            .zip(instrument.1.and_then(|id| scales.get(id)))
            .filter(|(_, s)| s.b_model == "apreciacion")
            .map(|(value, s)| super::Appreciation {
                value,
                unit: s.unit.clone(),
            });
        let mut result = if quantity.is_given {
            given_result(quantity, measurement, values, warnings)
        } else {
            measured_result(
                quantity,
                instrument.1,
                appreciation.as_ref().map(|a| a.value),
                values,
                scales,
                warnings,
            )?
        };
        result.u_expanded = expanded_quietly(coverage, result.u_c, result.nu);
        means.insert(quantity.symbol.clone(), result.mean);
        us.insert(quantity.symbol.clone(), (result.u_c, result.nu));
        computed.push(QuantityComputation {
            quantity_id: quantity.id.clone(),
            symbol: quantity.symbol.clone(),
            name: quantity.name.clone(),
            unit: quantity.unit.clone(),
            instrument_id: instrument.0.map(Into::into),
            scale_id: instrument.1.map(Into::into),
            values: values.to_vec(),
            result,
            appreciation,
        });
    }
    Ok(computed)
}

fn quantity_values(measurement: Option<&MeasurementInput>, operator: Option<usize>) -> &[f64] {
    match operator {
        Some(i) => measurement
            .and_then(|m| m.operator_replicas.as_ref())
            .and_then(|ops| ops.get(i)),
        None => measurement.map(|m| &m.values),
    }
    .map_or(&[][..], Vec::as_slice)
}

fn given_result(
    quantity: &PracticeQuantity,
    measurement: Option<&MeasurementInput>,
    values: &[f64],
    warnings: &mut Vec<String>,
) -> uncertainty::QuantityResult {
    let value = values.first().copied().unwrap_or(f64::NAN);
    let u_exp = if quantity.has_uncertainty {
        measurement.and_then(|m| m.given_u).unwrap_or(0.0)
    } else {
        0.0
    };
    if value.is_nan() {
        warnings.push(format!(
            "El dato \"{}\" ({}) no tiene valor cargado.",
            quantity.name, quantity.symbol
        ));
    }
    let given_k = Some(quantity.given_k)
        .filter(|&k| crate::practices::valid_k(k))
        .unwrap_or(uncertainty::DEFAULT_K);
    uncertainty::measured_given(value, u_exp, given_k)
}

fn measured_result(
    quantity: &PracticeQuantity,
    scale_id: Option<&str>,
    appreciation: Option<f64>,
    values: &[f64],
    scales: &HashMap<String, InstrumentScale>,
    warnings: &mut Vec<String>,
) -> anyhow::Result<uncertainty::QuantityResult> {
    if values.is_empty() {
        warnings.push(format!(
            "La magnitud \"{}\" ({}) no tiene lecturas cargadas.",
            quantity.name, quantity.symbol
        ));
    }
    Ok(
        match scale_type_b(
            quantity,
            scale_id,
            scales,
            appreciation,
            !values.is_empty(),
            warnings,
        )? {
            Some(type_b) => uncertainty::measured_with(values, uncertainty::DEFAULT_K, type_b),
            None => uncertainty::measured_quantity(values, None, uncertainty::DEFAULT_K),
        },
    )
}

/// Análisis estadístico: media e incertidumbre de cada magnitud y propagación a los mensurandos.
///
/// ```
/// # use std::collections::HashMap;
/// # use quantify::computation::{compute, MeasurementInput};
/// # use quantify::db::{PracticeQuantity, PracticeResult};
/// # let q = |symbol: &str, is_given: bool| PracticeQuantity {
/// #     id: symbol.into(), practice_id: "p".into(), symbol: symbol.into(), name: symbol.into(),
/// #     unit: String::new(), repeated: !is_given, quantity: None, position: 0, is_given,
/// #     replicas_per_point: None, per_point: false, has_uncertainty: true, optional: false,
/// #     default_value: None, slot_count: None, ..Default::default()
/// # };
/// # let m = |id: &str, values: Vec<f64>, given_u: Option<f64>| MeasurementInput {
/// #     quantity_id: id.into(), instrument_id: None, scale_id: None, values, given_u,
/// #     point_replicas: None, operator_replicas: None,
/// #     operator_instruments: None,
/// #     ..Default::default()
/// # };
/// let g = PracticeResult {
///     id: "g".into(), practice_id: "p".into(), symbol: "g".into(), name: "g".into(),
///     unit: "m/s2".into(), formula: "4*pi^2*L/T^2".into(), position: 0, tolerance: None,
///     is_final: false, has_uncertainty: true,
///     ..Default::default()
/// };
/// let analysis = compute(
///     &[q("L", true), q("T", false)],
///     &[g],
///     &HashMap::new(),
///     &[m("L", vec![1.0], Some(0.002)), m("T", vec![2.0, 2.0], None)],
///     None,
///     3.0,
/// )
/// .unwrap();
/// assert!((analysis.derived[0].value - std::f64::consts::PI.powi(2)).abs() < 1e-9);
/// assert_eq!(analysis.derived[0].u_expanded, 3.0 * analysis.derived[0].u);
/// ```
pub fn compute(
    quantities: &[PracticeQuantity],
    results: &[PracticeResult],
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
    determinations: Option<&crate::practices::Determinations>,
    coverage: impl Into<Coverage>,
) -> anyhow::Result<FormAnalysis> {
    let coverage = coverage.into();
    let mut warnings = Vec::new();
    let by_quantity: HashMap<&str, &MeasurementInput> = measurements
        .iter()
        .map(|m| (m.quantity_id.as_str(), m))
        .collect();
    let symbols: Vec<String> = quantities.iter().map(|q| q.symbol.clone()).collect();
    if let Some(determinations) = determinations {
        return compute_determinations(
            quantities,
            results,
            scales,
            &by_quantity,
            determinations,
            coverage,
            warnings,
        );
    }

    let all: Vec<&PracticeQuantity> = quantities.iter().collect();
    let mut means = HashMap::new();
    let mut us = Us::new();
    let computed = compute_quantities(
        &all,
        &by_quantity,
        scales,
        None,
        coverage,
        &mut means,
        &mut us,
        &mut warnings,
    )?;
    let (derived, _) =
        derive_results(results, &symbols, &means, &us, &[], coverage, &mut warnings)?;
    Ok(FormAnalysis {
        k: coverage.k(),
        confidence: coverage.confidence(),
        quantities: computed,
        regression: None,
        scatters: Vec::new(),
        derived,
        determinations: Vec::new(),
        intermediates: Vec::new(),
        point_results: Vec::new(),
        aggregates: Vec::new(),
        warnings,
        parts: Vec::new(),
        compatibility: std::collections::BTreeMap::new(),
        point_appreciations: std::collections::BTreeMap::new(),
    })
}

/// Reescribe los identificadores de una fórmula; deja intactas las funciones (`math::ln`).
///
/// ```
/// # use quantify::computation::rename_symbols;
/// let renamed = rename_symbols("math::ln(T)*T2 + 1e5*T", |s| (s == "T").then(|| "T__1".to_string()));
/// assert_eq!(renamed, "math::ln(T__1)*T2 + 1e5*T__1");
/// ```
pub fn rename_symbols(formula: &str, rename: impl Fn(&str) -> Option<String>) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts = (c.is_ascii_alphabetic() || c == '_')
            && (i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_'));
        if !starts {
            out.push(c);
            i += 1;
            continue;
        }
        let end = (i..chars.len())
            .find(|&j| !(chars[j].is_ascii_alphanumeric() || chars[j] == '_'))
            .unwrap_or(chars.len());
        let ident: String = chars[i..end].iter().collect();
        let namespaced = out.ends_with("::") || chars[end..].starts_with(&[':', ':']);
        match rename(&ident).filter(|_| !namespaced) {
            Some(renamed) => out.push_str(&renamed),
            None => out.push_str(&ident),
        }
        i = end;
    }
    out
}

fn rename_outside(
    text: &str,
    protected: &[String],
    rename: impl Fn(&str) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, kept)) = protected
        .iter()
        .filter_map(|p| rest.find(p.as_str()).map(|at| (at, p)))
        .min_by_key(|&(at, _)| at)
    {
        out.push_str(&rename_symbols(&rest[..at], &rename));
        out.push_str(kept);
        rest = &rest[at + kept.len()..];
    }
    out.push_str(&rename_symbols(rest, &rename));
    out
}

fn determination_symbol(symbol: &str, k: usize) -> String {
    format!("{symbol}__{k}")
}

pub(crate) fn per_determination_symbols(
    quantities: &[PracticeQuantity],
    results: &[PracticeResult],
) -> Vec<String> {
    let mut symbols: Vec<String> = quantities
        .iter()
        .filter(|q| q.per_determination)
        .map(|q| q.symbol.clone())
        .collect();
    loop {
        let before = symbols.len();
        for r in results {
            if !symbols.contains(&r.symbol)
                && super::formula_symbols(&r.formula)
                    .iter()
                    .any(|s| symbols.contains(s))
            {
                symbols.push(r.symbol.clone());
            }
        }
        if symbols.len() == before {
            return symbols;
        }
    }
}

fn group_warning(grouped: &mut Vec<(String, Vec<usize>)>, text: String, k: Option<usize>) {
    match grouped.iter_mut().find(|(t, _)| *t == text) {
        Some((_, ks)) => ks.extend(k.filter(|k| !ks.contains(k))),
        None => grouped.push((text, k.into_iter().collect())),
    }
}

fn compute_determinations(
    quantities: &[PracticeQuantity],
    results: &[PracticeResult],
    scales: &HashMap<String, InstrumentScale>,
    by_quantity: &HashMap<&str, &MeasurementInput>,
    determinations: &crate::practices::Determinations,
    coverage: Coverage,
    mut warnings: Vec<String>,
) -> anyhow::Result<FormAnalysis> {
    let count = determinations.count.max(1) as usize;
    let common: Vec<&PracticeQuantity> =
        quantities.iter().filter(|q| !q.per_determination).collect();
    let repeated: Vec<&PracticeQuantity> =
        quantities.iter().filter(|q| q.per_determination).collect();
    let mut ex = Expansion::new(count, &common);
    let common_computed = compute_quantities(
        &common,
        by_quantity,
        scales,
        None,
        coverage,
        &mut ex.means,
        &mut ex.us,
        &mut warnings,
    )?;
    let per_quantities = (1..=count)
        .map(|k| ex.quantities_at(k, &repeated, by_quantity, scales, coverage))
        .collect::<anyhow::Result<Vec<_>>>()?;

    let repeated_symbols = per_determination_symbols(quantities, results);
    let (per_results, plain): (Vec<&PracticeResult>, Vec<&PracticeResult>) = results
        .iter()
        .partition(|r| repeated_symbols.contains(&r.symbol));
    let mut expanded: Vec<PracticeResult> = plain.into_iter().cloned().collect();
    expanded.extend(ex.expand_results(&per_results, &repeated_symbols));
    if determinations.average {
        expanded.extend(ex.average_results(&per_results));
    }

    let mut derive_warnings = Vec::new();
    let (derived, _) = derive_results(
        &expanded,
        &ex.allowed,
        &ex.means,
        &ex.us,
        &[],
        coverage,
        &mut derive_warnings,
    )?;
    ex.regroup_warnings(derive_warnings, &expanded);
    let label = determinations.label.trim();
    warnings.extend(ex.labeled_warnings(label));
    let (by_determination, shared) = ex.split_by_determination(derived, results);

    Ok(FormAnalysis {
        k: coverage.k(),
        confidence: coverage.confidence(),
        quantities: common_computed,
        regression: None,
        scatters: Vec::new(),
        derived: shared,
        determinations: per_quantities
            .into_iter()
            .zip(by_determination)
            .enumerate()
            .map(|(i, (quantities, derived))| DeterminationComputation {
                label: format!("{label} {}", i + 1),
                quantities,
                derived,
            })
            .collect(),
        intermediates: Vec::new(),
        point_results: Vec::new(),
        aggregates: Vec::new(),
        warnings,
        parts: Vec::new(),
        compatibility: std::collections::BTreeMap::new(),
        point_appreciations: std::collections::BTreeMap::new(),
    })
}

struct Expansion<'a> {
    count: usize,
    means: HashMap<String, f64>,
    us: Us,
    allowed: Vec<String>,
    renamed: HashMap<String, (String, usize)>,
    averaged: HashMap<String, &'a str>,
    average_texts: Vec<(String, String)>,
    grouped: Vec<(String, Vec<usize>)>,
}

impl<'a> Expansion<'a> {
    fn new(count: usize, common: &[&PracticeQuantity]) -> Self {
        Expansion {
            count,
            means: HashMap::new(),
            us: HashMap::new(),
            allowed: common.iter().map(|q| q.symbol.clone()).collect(),
            renamed: HashMap::new(),
            averaged: HashMap::new(),
            average_texts: Vec::new(),
            grouped: Vec::new(),
        }
    }

    fn quantities_at(
        &mut self,
        k: usize,
        repeated: &[&PracticeQuantity],
        by_quantity: &HashMap<&str, &MeasurementInput>,
        scales: &HashMap<String, InstrumentScale>,
        coverage: Coverage,
    ) -> anyhow::Result<Vec<QuantityComputation>> {
        let mut local_means = HashMap::new();
        let mut local_us = Us::new();
        let mut local_warnings = Vec::new();
        let computed = compute_quantities(
            repeated,
            by_quantity,
            scales,
            Some(k - 1),
            coverage,
            &mut local_means,
            &mut local_us,
            &mut local_warnings,
        )?;
        for w in local_warnings {
            group_warning(&mut self.grouped, w, Some(k));
        }
        for q in repeated {
            let symbol = determination_symbol(&q.symbol, k);
            self.means.insert(symbol.clone(), local_means[&q.symbol]);
            self.us.insert(symbol.clone(), local_us[&q.symbol]);
            self.allowed.push(symbol.clone());
            self.renamed.insert(symbol, (q.symbol.clone(), k));
        }
        Ok(computed)
    }

    fn expand_results(
        &mut self,
        per_results: &[&PracticeResult],
        repeated_symbols: &[String],
    ) -> Vec<PracticeResult> {
        let mut expanded = Vec::with_capacity(per_results.len() * self.count);
        for k in 1..=self.count {
            for r in per_results {
                let symbol = determination_symbol(&r.symbol, k);
                self.renamed.insert(symbol.clone(), (r.symbol.clone(), k));
                expanded.push(PracticeResult {
                    symbol,
                    formula: rename_symbols(&r.formula, |s| {
                        repeated_symbols
                            .iter()
                            .any(|x| x == s)
                            .then(|| determination_symbol(s, k))
                    }),
                    ..(*r).clone()
                });
            }
        }
        expanded
    }

    fn average_results(&mut self, per_results: &[&'a PracticeResult]) -> Vec<PracticeResult> {
        let count = self.count;
        per_results
            .iter()
            .map(|r| {
                let symbol = format!("{}_medio", r.symbol);
                let formula = format!(
                    "({})/{count}",
                    (1..=count)
                        .map(|k| determination_symbol(&r.symbol, k))
                        .collect::<Vec<_>>()
                        .join(" + ")
                );
                self.average_texts.push((
                    formula.clone(),
                    format!("promedio de {} en las {count} determinaciones", r.symbol),
                ));
                self.averaged.insert(symbol.clone(), &r.symbol);
                PracticeResult {
                    symbol,
                    name: format!("{} (promedio)", r.name),
                    formula,
                    ..(*r).clone()
                }
            })
            .collect()
    }

    fn regroup_warnings(&mut self, derive_warnings: Vec<String>, expanded: &[PracticeResult]) {
        let mut names: Vec<String> = expanded.iter().map(|r| format!("\"{}\"", r.name)).collect();
        names.sort_unstable();
        names.dedup();
        for mut w in derive_warnings {
            for (formula, text) in &self.average_texts {
                w = w.replace(formula, text);
            }
            let k = std::cell::Cell::new(None);
            let cleaned = rename_outside(&w, &names, |s| {
                self.renamed.get(s).map(|(base, n)| {
                    k.set(k.get().or(Some(*n)));
                    base.clone()
                })
            });
            group_warning(&mut self.grouped, cleaned, k.get());
        }
    }

    fn labeled_warnings(&mut self, label: &str) -> Vec<String> {
        let count = self.count;
        std::mem::take(&mut self.grouped)
            .into_iter()
            .map(|(text, ks)| {
                if ks.is_empty() || ks.len() == count {
                    return text;
                }
                let list: Vec<String> = ks.iter().map(|k| k.to_string()).collect();
                format!("{label} {}: {text}", list.join(", "))
            })
            .collect()
    }

    fn split_by_determination(
        &self,
        derived: Vec<DerivedComputation>,
        results: &[PracticeResult],
    ) -> (Vec<Vec<DerivedComputation>>, Vec<DerivedComputation>) {
        let formulas: HashMap<&str, &str> = results
            .iter()
            .map(|r| (r.symbol.as_str(), r.formula.as_str()))
            .collect();
        let mut by_determination: Vec<Vec<DerivedComputation>> =
            (0..self.count).map(|_| Vec::new()).collect();
        let mut shared = Vec::new();
        for mut d in derived {
            if let Some(((base, k), formula)) = self
                .renamed
                .get(&d.symbol)
                .and_then(|r| Some((r, *formulas.get(r.0.as_str())?)))
            {
                d.formula = formula.to_string();
                d.symbol = base.clone();
                by_determination[k - 1].push(d);
            } else {
                if let Some(base) = self.averaged.get(&d.symbol) {
                    d.formula = format!("promedio de {base} en las {} determinaciones", self.count);
                }
                shared.push(d);
            }
        }
        (by_determination, shared)
    }
}

type PointSeries = Vec<(f64, f64)>;
type BuiltPoints = (PointSeries, Vec<String>, Vec<PointContext>, [Node; 2]);

pub type PointContext = HashMap<String, f64>;

fn per_point_quantity_symbols(quantities: &[PracticeQuantity]) -> impl Iterator<Item = &str> {
    quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .map(|q| q.symbol.as_str())
}

fn used_point_us<'a>(
    per_point: &[&'a PracticeQuantity],
    used: impl Fn(&str) -> bool,
    by_quantity: &HashMap<&str, &MeasurementInput>,
    scales: &HashMap<String, InstrumentScale>,
    warnings: &mut Vec<String>,
) -> PointUs<'a> {
    let used_per_point: Vec<&PracticeQuantity> = per_point
        .iter()
        .copied()
        .filter(|q| used(&q.symbol))
        .collect();
    point_uncertainties(&used_per_point, by_quantity, scales, warnings)
}

struct PointInputs<'a> {
    point_values: HashMap<&'a str, Vec<f64>>,
    point_matrix: HashMap<&'a str, Vec<Vec<f64>>>,
    broadcastable: std::collections::HashSet<&'a str>,
    symbol_to_id: HashMap<&'a str, &'a str>,
}

impl<'a> PointInputs<'a> {
    fn replicas_at(&self, id: &str, k: usize) -> &[f64] {
        self.point_matrix
            .get(id)
            .and_then(|m| m.get(k))
            .filter(|_| !self.broadcastable.contains(id))
            .map_or(&[][..], Vec::as_slice)
    }

    fn new(quantities: &'a [PracticeQuantity], measurements: &'a [MeasurementInput]) -> Self {
        let given_ids: std::collections::HashSet<&str> = quantities
            .iter()
            .filter(|q| q.is_given)
            .map(|q| q.id.as_str())
            .collect();
        let shared_ids: std::collections::HashSet<&str> = quantities
            .iter()
            .filter(|q| !q.measured_per_point())
            .map(|q| q.id.as_str())
            .collect();
        let shared_repr = |m: &MeasurementInput| -> f64 {
            if given_ids.contains(m.quantity_id.as_str()) {
                m.values.first().copied().unwrap_or(f64::NAN)
            } else {
                mean(&m.point_values())
            }
        };

        let point_values: HashMap<&str, Vec<f64>> = measurements
            .iter()
            .map(|m| {
                let vals = if shared_ids.contains(m.quantity_id.as_str()) {
                    vec![shared_repr(m)]
                } else {
                    m.point_values()
                };
                (m.quantity_id.as_str(), vals)
            })
            .collect();
        let point_matrix: HashMap<&str, Vec<Vec<f64>>> = measurements
            .iter()
            .map(|m| {
                let mat = if shared_ids.contains(m.quantity_id.as_str()) {
                    vec![vec![shared_repr(m)]]
                } else {
                    m.point_replica_matrix()
                };
                (m.quantity_id.as_str(), mat)
            })
            .collect();
        let broadcastable: std::collections::HashSet<&str> = measurements
            .iter()
            .filter(|m| m.point_replicas.is_none() || shared_ids.contains(m.quantity_id.as_str()))
            .map(|m| m.quantity_id.as_str())
            .collect();
        let symbol_to_id: HashMap<&str, &str> = quantities
            .iter()
            .map(|q| (q.symbol.as_str(), q.id.as_str()))
            .collect();
        Self {
            point_values,
            point_matrix,
            broadcastable,
            symbol_to_id,
        }
    }
}

type CompiledIntermediates<'a> = Vec<(&'a PracticeIntermediate, Node)>;

fn compile_intermediates(
    mut allowed: Vec<String>,
    intermediates: &[PracticeIntermediate],
) -> anyhow::Result<(CompiledIntermediates<'_>, Vec<String>)> {
    let mut compiled = Vec::with_capacity(intermediates.len());
    for it in intermediates {
        compiled.push((it, compile_formula(&it.formula, &allowed)?));
        allowed.push(it.symbol.clone());
    }
    Ok((compiled, allowed))
}

pub(crate) fn build_points(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    x_formula: &str,
    y_formula: &str,
    measurements: &[MeasurementInput],
    too_few_msg: &str,
) -> anyhow::Result<BuiltPoints> {
    let mut warnings = Vec::new();
    let magnitude_symbols: Vec<String> = quantities.iter().map(|q| q.symbol.clone()).collect();
    let inputs = PointInputs::new(quantities, measurements);
    let (compiled_intermediates, axis_symbols) =
        compile_intermediates(magnitude_symbols, intermediates)?;
    let x_tree = compile_formula(x_formula, &axis_symbols)?;
    let y_tree = compile_formula(y_formula, &axis_symbols)?;
    let axis_refs: std::collections::HashSet<&str> = x_tree
        .iter_variable_identifiers()
        .chain(y_tree.iter_variable_identifiers())
        .collect();
    let conditioning = conditioning_symbols(quantities, &compiled_intermediates, &axis_refs);
    let n_points = common_point_count(&conditioning, &inputs, &mut warnings);
    if n_points < 2 {
        anyhow::bail!("{too_few_msg}");
    }

    let mut points = Vec::with_capacity(n_points);
    let mut contexts = Vec::with_capacity(n_points);
    for i in 0..n_points {
        let context = point_context(quantities, &compiled_intermediates, &inputs, i);
        let bound: HashMap<&str, f64> = context.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let x = eval_compiled(&x_tree, &bound);
        let y = eval_compiled(&y_tree, &bound);
        if !x.is_finite() || !y.is_finite() {
            anyhow::bail!(
                "un punto produjo un valor no finito al evaluar los ejes (revisa las formulas y las lecturas)"
            );
        }
        points.push((x, y));
        contexts.push(context);
    }
    Ok((points, warnings, contexts, [x_tree, y_tree]))
}

fn needed_intermediates<'a>(
    compiled_intermediates: &'a CompiledIntermediates,
    axis_refs: &std::collections::HashSet<&str>,
) -> std::collections::HashSet<&'a str> {
    let intermediate_symbols: std::collections::HashSet<&str> = compiled_intermediates
        .iter()
        .map(|(it, _)| it.symbol.as_str())
        .collect();
    let mut needed: std::collections::HashSet<&str> = intermediate_symbols
        .iter()
        .copied()
        .filter(|s| axis_refs.contains(s))
        .collect();
    for (it, tree) in compiled_intermediates.iter().rev() {
        if needed.contains(it.symbol.as_str()) {
            needed.extend(
                tree.iter_variable_identifiers()
                    .filter(|v| intermediate_symbols.contains(v)),
            );
        }
    }
    needed
}

fn conditioning_symbols<'a>(
    quantities: &'a [PracticeQuantity],
    compiled_intermediates: &'a CompiledIntermediates,
    axis_refs: &std::collections::HashSet<&'a str>,
) -> std::collections::HashSet<&'a str> {
    let per_point_syms: std::collections::HashSet<&str> =
        per_point_quantity_symbols(quantities).collect();
    let needed = needed_intermediates(compiled_intermediates, axis_refs);
    compiled_intermediates
        .iter()
        .filter(|(it, _)| needed.contains(it.symbol.as_str()))
        .flat_map(|(_, tree)| tree.iter_variable_identifiers())
        .chain(axis_refs.iter().copied())
        .filter(|s| per_point_syms.contains(s))
        .collect()
}

fn common_point_count(
    conditioning: &std::collections::HashSet<&str>,
    inputs: &PointInputs,
    warnings: &mut Vec<String>,
) -> usize {
    let lengths: Vec<usize> = conditioning
        .iter()
        .filter_map(|sym| inputs.symbol_to_id.get(sym))
        .map(|id| inputs.point_values.get(id).map_or(0, |v| v.len()))
        .collect();
    let n_points = lengths.iter().copied().min().unwrap_or(0);
    if lengths.iter().any(|&l| l != n_points) {
        warnings.push(
            "Las magnitudes tienen distinta cantidad de puntos; se usa la menor cantidad comun."
                .into(),
        );
    }
    n_points
}

fn point_context(
    quantities: &[PracticeQuantity],
    compiled_intermediates: &CompiledIntermediates,
    inputs: &PointInputs,
    i: usize,
) -> PointContext {
    let magnitude_at = |id: &str| -> f64 {
        inputs
            .point_values
            .get(id)
            .and_then(|v| v.get(i).or_else(|| v.last()))
            .copied()
            .unwrap_or(f64::NAN)
    };
    let mut context: PointContext = quantities
        .iter()
        .map(|q| (q.symbol.clone(), magnitude_at(q.id.as_str())))
        .collect();
    let mut intermediate_values: HashMap<&str, Vec<f64>> = HashMap::new();
    for (it, tree) in compiled_intermediates {
        let replicas = point_intermediate(it.on_means, tree, inputs, &intermediate_values, i);
        context.insert(it.symbol.clone(), mean(&replicas));
        intermediate_values.insert(it.symbol.as_str(), replicas);
    }
    context
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

enum Source<'a> {
    Value(&'a str, f64),
    Earlier(&'a str, Option<usize>),
    Missing(&'a str),
}

fn replica_sources<'a>(
    on_means: bool,
    tree: &'a Node,
    inputs: &PointInputs,
    earlier_len: &dyn Fn(&str) -> Option<usize>,
    i: usize,
) -> Vec<Vec<Source<'a>>> {
    let PointInputs {
        point_values,
        point_matrix,
        broadcastable,
        symbol_to_id,
    } = inputs;
    let id_of = |sym: &str| symbol_to_id.get(sym).copied();
    let reps_at = |sym: &str| -> &[f64] {
        id_of(sym)
            .and_then(|id| point_matrix.get(id))
            .and_then(|m| m.get(i).or_else(|| m.last()))
            .map_or(&[][..], |v| v.as_slice())
    };
    let mean_at = |sym: &str| {
        id_of(sym)
            .and_then(|id| point_values.get(id))
            .and_then(|v| v.get(i).or_else(|| v.last()))
            .copied()
            .unwrap_or(f64::NAN)
    };
    let is_broadcastable = |sym: &str| id_of(sym).is_some_and(|id| broadcastable.contains(id));
    let n_reps = if on_means {
        1
    } else {
        let vars = || tree.iter_variable_identifiers();
        vars()
            .filter(|v| symbol_to_id.contains_key(v) && !is_broadcastable(v))
            .map(|v| reps_at(v).len())
            .max()
            .or_else(|| vars().filter_map(earlier_len).max())
            .unwrap_or(0)
            .max(1)
    };
    (0..n_reps)
        .map(|r| {
            tree.iter_variable_identifiers()
                .filter(|v| !CONSTANTS.iter().any(|(name, _)| name == v))
                .map(|v| {
                    if !symbol_to_id.contains_key(v) {
                        match earlier_len(v) {
                            Some(len) if !on_means && len == n_reps => Source::Earlier(v, Some(r)),
                            Some(_) => Source::Earlier(v, None),
                            None => Source::Missing(v),
                        }
                    } else if on_means {
                        Source::Value(v, mean_at(v))
                    } else if is_broadcastable(v) {
                        Source::Value(v, reps_at(v).first().copied().unwrap_or(f64::NAN))
                    } else {
                        Source::Value(v, reps_at(v).get(r).copied().unwrap_or(f64::NAN))
                    }
                })
                .collect()
        })
        .collect()
}

fn point_intermediate(
    on_means: bool,
    tree: &Node,
    inputs: &PointInputs,
    earlier: &HashMap<&str, Vec<f64>>,
    i: usize,
) -> Vec<f64> {
    replica_sources(on_means, tree, inputs, &|v| earlier.get(v).map(Vec::len), i)
        .into_iter()
        .map(|sources| {
            let bound: HashMap<&str, f64> = sources
                .into_iter()
                .map(|source| match source {
                    Source::Value(v, x) => (v, x),
                    Source::Earlier(v, Some(r)) => (v, earlier[v][r]),
                    Source::Earlier(v, None) => (v, mean(&earlier[v])),
                    Source::Missing(v) => (v, f64::NAN),
                })
                .collect();
            eval_compiled(tree, &bound)
        })
        .collect()
}

fn mean_dual(duals: &[Dual]) -> Dual {
    let n = duals.len() as f64;
    Dual {
        v: duals.iter().map(|d| d.v).sum::<f64>() / n,
        d: vec![duals.iter().map(|d| d.d[0]).sum::<f64>() / n],
        kink: duals.iter().any(|d| d.kink),
    }
}

fn axis_derivatives(
    axes: &[Node; 2],
    compiled: &CompiledIntermediates,
    inputs: &PointInputs,
    ctx: &PointContext,
    i: usize,
    wrt: &str,
) -> ((f64, f64), bool) {
    let weigh = |d: &[f64]| d[0].abs();
    let seed = |v: &str, x: f64| {
        if v == wrt {
            Dual::variable(x, 0, 1)
        } else {
            Dual::constant(x, 1)
        }
    };
    let mut earlier: HashMap<&str, Vec<Dual>> = HashMap::new();
    for (it, tree) in compiled {
        let reps: Vec<Dual> = replica_sources(
            it.on_means,
            tree,
            inputs,
            &|v| earlier.get(v).map(Vec::len),
            i,
        )
        .into_iter()
        .map(|sources| {
            let bound: HashMap<&str, Dual> = sources
                .into_iter()
                .map(|source| match source {
                    Source::Value(v, x) => (v, seed(v, x)),
                    Source::Earlier(v, Some(r)) => (v, earlier[v][r].clone()),
                    Source::Earlier(v, None) => (v, mean_dual(&earlier[v])),
                    Source::Missing(v) => (v, Dual::constant(f64::NAN, 1)),
                })
                .collect();
            eval_dual(tree, &bound, 1, &weigh)
        })
        .collect();
        earlier.insert(it.symbol.as_str(), reps);
    }
    let d = |axis: &Node| {
        let bound: HashMap<&str, Dual> = axis
            .iter_variable_identifiers()
            .filter(|v| !CONSTANTS.iter().any(|(name, _)| name == v))
            .map(|v| match earlier.get(v) {
                Some(reps) => (v, mean_dual(reps)),
                None => (v, seed(v, ctx.get(v).copied().unwrap_or(f64::NAN))),
            })
            .collect();
        eval_dual(axis, &bound, 1, &weigh)
    };
    let (x, y) = (d(&axes[0]), d(&axes[1]));
    ((x.d[0], y.d[0]), x.kink || y.kink)
}

/// Valores por réplica y promedio de los intermedios con `show_live`, calculados como en el ajuste.
///
/// ```
/// # use quantify::computation::{live_values, MeasurementInput};
/// # use quantify::db::PracticeQuantity;
/// # use quantify::practices::PracticeIntermediate;
/// # let q = |symbol: &str| PracticeQuantity {
/// #     id: symbol.into(), symbol: symbol.into(), per_point: true, has_uncertainty: true,
/// #     ..Default::default()
/// # };
/// # let m = |id: &str, values: Vec<f64>| MeasurementInput {
/// #     quantity_id: id.into(), instrument_id: None, scale_id: None, values, given_u: None,
/// #     point_replicas: None, operator_replicas: None,
/// #     operator_instruments: None,
/// #     ..Default::default()
/// # };
/// let p = PracticeIntermediate {
///     symbol: "P".into(), formula: "I*I*R".into(), show_live: true, ..Default::default()
/// };
/// let rows = live_values(&[q("R"), q("I")], &[p], &[m("R", vec![100.0]), m("I", vec![0.5])]).unwrap();
/// assert_eq!(rows[0][0].mean, Some(25.0));
/// ```
pub fn live_values(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    measurements: &[MeasurementInput],
) -> anyhow::Result<Vec<Vec<LiveValue>>> {
    let inputs = PointInputs::new(quantities, measurements);
    let magnitude_symbols = quantities.iter().map(|q| q.symbol.clone()).collect();
    let (compiled, _) = compile_intermediates(magnitude_symbols, intermediates)?;
    let n_points = per_point_quantity_symbols(quantities)
        .filter_map(|sym| inputs.symbol_to_id.get(sym))
        .filter_map(|id| inputs.point_values.get(id))
        .map(|values| values.len())
        .min()
        .unwrap_or(0);
    let finite = |v: f64| v.is_finite().then_some(v);
    Ok((0..n_points)
        .map(|i| {
            let mut earlier: HashMap<&str, Vec<f64>> = HashMap::new();
            let mut row = Vec::new();
            for (it, tree) in &compiled {
                let replicas = point_intermediate(it.on_means, tree, &inputs, &earlier, i);
                let value = mean(&replicas);
                if it.show_live {
                    row.push(LiveValue {
                        symbol: it.symbol.clone(),
                        replicas: replicas.iter().copied().map(finite).collect(),
                        mean: finite(value),
                    });
                }
                earlier.insert(it.symbol.as_str(), replicas);
            }
            row
        })
        .collect())
}

struct AxisFit<'a> {
    points: &'a [(f64, f64)],
    contexts: &'a [PointContext],
    axis_trees: &'a [Node; 2],
    compiled: &'a CompiledIntermediates<'a>,
}

fn shared_loads<'q>(
    shared: &[&'q PracticeQuantity],
    us: &Us,
    axes: &AxisFit,
    weights: Option<&[f64]>,
    inputs: &PointInputs,
    warnings: &mut Vec<String>,
) -> Vec<Load<'q>> {
    let axis_formulas: HashMap<&str, &Node> = axes
        .compiled
        .iter()
        .map(|(it, tree)| (it.symbol.as_str(), tree))
        .collect();
    let on_axes: std::collections::HashSet<&str> = axes
        .axis_trees
        .iter()
        .flat_map(|t| dependencies(t, &axis_formulas).1)
        .collect();
    shared
        .iter()
        .map(|q| q.symbol.as_str())
        .filter_map(|m| {
            let (u, nu) = us
                .get(m)
                .copied()
                .filter(|(u, _)| u.is_finite() && *u > 0.0)?;
            if !on_axes.contains(m) {
                return None;
            }
            shared_load(m, (u, nu), axes, weights, inputs, warnings)
        })
        .collect()
}

fn shared_load<'q>(
    m: &'q str,
    (u, nu): (f64, f64),
    axes: &AxisFit,
    weights: Option<&[f64]>,
    inputs: &PointInputs,
    warnings: &mut Vec<String>,
) -> Option<Load<'q>> {
    let mut kink = false;
    let d_points: Vec<(f64, f64)> = axes
        .contexts
        .iter()
        .enumerate()
        .map(|(i, ctx)| {
            let (d, k) = axis_derivatives(axes.axis_trees, axes.compiled, inputs, ctx, i, m);
            kink |= k;
            d
        })
        .collect();
    let (slope, intercept) = match weights {
        Some(w) => analysis::weighted_line_sensitivity(axes.points, &d_points, w),
        None => analysis::line_sensitivity(axes.points, &d_points),
    };
    if !(slope.is_finite() && intercept.is_finite()) {
        warnings.push(format!(
            "No se puede calcular cuánto mueve \"{m}\" la recta (la fórmula de un eje no es derivable ahí o le falta un valor en algún punto); su incertidumbre se toma como independiente de la pendiente y la ordenada."
        ));
        return None;
    }
    if kink {
        warnings.push(format!(
            "En algún punto, un eje cae justo en un quiebre de su fórmula respecto de \"{m}\" (un valor absoluto en 0 o un mínimo/máximo empatado): cuánto mueve \"{m}\" la recta se calculó con una sola de las ramas, así que puede no ser exacto."
        ));
    }
    Some(Load {
        symbol: m,
        u,
        nu,
        slope,
        intercept,
    })
}

struct Factor<'a> {
    loads: Vec<(&'a str, f64)>,
    nu: f64,
    source: &'a str,
}

struct LineTotals {
    u_slope: Option<f64>,
    u_intercept: Option<f64>,
    nu_slope: Option<f64>,
    nu_intercept: Option<f64>,
}

fn undefined_nus((nu_slope, nu_mean_y, nu_intercept): (f64, f64, f64)) -> (bool, bool) {
    (
        nu_slope.is_nan(),
        nu_mean_y.is_nan() || nu_intercept.is_nan(),
    )
}

fn line_factors<'q>(
    fit: &analysis::LinearRegression,
    (nu_slope, nu_mean_y, nu_intercept): (f64, f64, f64),
    loads: &[Load<'q>],
) -> (Vec<Factor<'q>>, LineTotals) {
    let mut line = vec![
        Factor {
            loads: vec![
                ("slope", fit.u_slope),
                ("intercept", -fit.mean_x * fit.u_slope),
            ],
            nu: nu_slope,
            source: "",
        },
        Factor {
            loads: vec![("intercept", fit.u_mean_y)],
            nu: nu_mean_y,
            source: "",
        },
    ];
    let mut slope_parts = vec![(fit.u_slope, nu_slope)];
    let mut intercept_parts = vec![(fit.u_intercept, nu_intercept)];
    for l in loads {
        line.push(Factor {
            loads: vec![
                ("slope", l.slope * l.u),
                ("intercept", l.intercept * l.u),
                (l.symbol, l.u),
            ],
            nu: l.nu,
            source: l.symbol,
        });
        slope_parts.push((l.slope * l.u, l.nu));
        intercept_parts.push((l.intercept * l.u, l.nu));
    }
    let total = |parts: &[(f64, f64)], undefined: bool| {
        let u = parts[1..]
            .iter()
            .fold(parts[0].0, |u, &(c, _)| uncertainty::combine(u, c));
        let nu = if undefined {
            f64::NAN
        } else {
            uncertainty::nu_of(u, uncertainty::welch_satterthwaite(parts))
        };
        (u, nu)
    };
    let (slope_undefined, intercept_undefined) = undefined_nus((nu_slope, nu_mean_y, nu_intercept));
    let undefined = |own: bool, sensitivity: fn(&Load) -> f64| {
        own || loads.iter().any(|l| l.nu.is_nan() && sensitivity(l) != 0.0)
    };
    let totals = if loads.is_empty() {
        LineTotals {
            u_slope: None,
            u_intercept: None,
            nu_slope: None,
            nu_intercept: None,
        }
    } else {
        let (u_slope, nu_slope) = total(&slope_parts, undefined(slope_undefined, |l| l.slope));
        let (u_intercept, nu_intercept) = total(
            &intercept_parts,
            undefined(intercept_undefined, |l| l.intercept),
        );
        LineTotals {
            u_slope: Some(u_slope),
            u_intercept: Some(u_intercept),
            nu_slope: Some(nu_slope),
            nu_intercept: Some(nu_intercept),
        }
    };
    (line, totals)
}

fn point_result_symbols(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    derived: &[DerivedComputation],
) -> Vec<String> {
    quantities
        .iter()
        .map(|q| q.symbol.clone())
        .chain(intermediates.iter().map(|it| it.symbol.clone()))
        .chain(derived.iter().map(|d| d.symbol.clone()))
        .chain(["slope".to_string(), "intercept".to_string()])
        .collect()
}

fn compile_point_results<'p>(
    point_results: &'p [PracticePointResult],
    allowed: &[String],
    warnings: &mut Vec<String>,
) -> Vec<(&'p PracticePointResult, Node)> {
    point_results
        .iter()
        .filter_map(|pr| match compile_formula(&pr.formula, allowed) {
            Ok(tree) => Some((pr, tree)),
            Err(e) => {
                warnings.push(skipped("la derivada por punto", &pr.symbol, &e));
                None
            }
        })
        .collect()
}

fn aggregate_roots(aggregates: &[PracticeAggregate]) -> Vec<String> {
    aggregates
        .iter()
        .filter(|a| a.has_uncertainty)
        .flat_map(|a| super::formula_symbols(&a.formula))
        .map(|s| match endpoint_of(&s) {
            Some((base, _)) => base.to_string(),
            None => s,
        })
        .collect()
}

fn reachable_symbols(
    formulas: &HashMap<&str, &Node>,
    roots: Vec<&str>,
) -> std::collections::HashSet<String> {
    let mut stack: Vec<String> = roots.into_iter().map(str::to_string).collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(symbol) = stack.pop() {
        if seen.contains(&symbol) {
            continue;
        }
        if let Some(tree) = formulas.get(symbol.as_str()) {
            stack.extend(tree.iter_variable_identifiers().map(str::to_string));
        }
        seen.insert(symbol);
    }
    seen
}

fn axis_point_us(
    run: &RunCtx,
    axes: &AxisFit,
    states: &[RunState],
    labels: [&str; 2],
    warnings: &mut Vec<String>,
) -> Vec<(f64, f64)> {
    let mut flags = [(false, false); 2];
    let u_points = axes
        .contexts
        .iter()
        .zip(states)
        .zip(axes.points)
        .enumerate()
        .map(|(i, ((ctx, state), &(x, y)))| {
            let mut axis_u = |k: usize, value: f64| {
                let r = run.run_u(&axes.axis_trees[k], false, i, ctx, state);
                let (not_derivable, on_kink) = &mut flags[k];
                uncertainty::expand(r.checked(value, not_derivable, on_kink), run.coverage.z())
            };
            (axis_u(0, x), axis_u(1, y))
        })
        .collect();
    for ((axis, formula), (not_derivable, on_kink)) in
        [("x", labels[0]), ("y", labels[1])].into_iter().zip(flags)
    {
        let subject = format!("eje {axis} ({formula})");
        warnings.extend(u_warning(("el", "del"), &subject, not_derivable, on_kink));
    }
    u_points
}

type WeightedUs = (Vec<(f64, f64)>, Option<String>);

fn y_point_us(
    quantities: &[PracticeQuantity],
    measurements: &[MeasurementInput],
    by_quantity: &HashMap<&str, &MeasurementInput>,
    scales: &HashMap<String, InstrumentScale>,
    means: &HashMap<String, f64>,
    axes: &AxisFit,
    coverage: Coverage,
) -> Result<WeightedUs, String> {
    let mut ignored = Vec::new();
    let per_point: Vec<&PracticeQuantity> = quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .collect();
    let formulas: HashMap<&str, &Node> = axes
        .compiled
        .iter()
        .map(|(it, tree)| (it.symbol.as_str(), tree))
        .collect();
    let on_y = dependencies(&axes.axis_trees[1], &formulas).1;
    let measured_on_y = per_point.iter().any(|q| on_y.contains(&q.symbol.as_str()));
    let point_us = used_point_us(
        &per_point,
        |s| on_y.contains(&s),
        by_quantity,
        scales,
        &mut ignored,
    );
    let no_shared = Us::new();
    let run = RunCtx {
        means: Some(means),
        ..RunCtx::new(
            PointInputs::new(quantities, measurements),
            quantities,
            axes.compiled,
            &formulas,
            &point_us,
            &no_shared,
            coverage,
        )
    };
    let (_, states) = intermediate_uncertainties(&run, axes.contexts, &mut ignored);
    let mut kinks = Vec::new();
    let u_y = axes
        .contexts
        .iter()
        .zip(&states)
        .zip(axes.points)
        .enumerate()
        .map(|(i, ((ctx, state), &(_, y)))| {
            let (mut not_derivable, mut on_kink) = (false, false);
            let r = run.run_u(&axes.axis_trees[1], false, i, ctx, state);
            let u = r.checked(y, &mut not_derivable, &mut on_kink);
            if on_kink {
                kinks.push((i + 1).to_string());
            }
            if u.is_finite() && u > 0.0 {
                Ok((u, r.nu))
            } else if not_derivable {
                Err(weighted_fallback(&format!(
                    "en el punto {} la fórmula del eje y no es derivable",
                    i + 1
                )))
            } else if u == 0.0 && !measured_on_y {
                Err(weighted_fallback(
                    "la incertidumbre de y viene solo de datos de cátedra o magnitudes compartidas, que no entran en los pesos",
                ))
            } else if u == 0.0 {
                Err(weighted_fallback(&format!(
                    "en el punto {} la incertidumbre de y vale 0 (sin instrumento, réplicas iguales o la fórmula del eje y no cambia ahí)",
                    i + 1
                )))
            } else {
                Err(weighted_fallback(&format!(
                    "el punto {} no tiene incertidumbre de y",
                    i + 1
                )))
            }
        })
        .collect::<Result<Vec<_>, String>>()?;
    let kink_warning = (!kinks.is_empty()).then(|| {
        format!(
            "El ajuste ponderado toma la incertidumbre de y en un quiebre de la fórmula del eje y (punto {}); el peso de ese punto es aproximado.",
            kinks.join(", ")
        )
    });
    Ok((u_y, kink_warning))
}

fn weighted_fit_failure(u_y: &[f64]) -> String {
    let weights = analysis::relative_weights(u_y);
    weighted_fallback(if weights.iter().all(|w| w.is_finite() && *w > 0.0) {
        "no se pudo calcular el ajuste ponderado con esos pesos"
    } else {
        "las incertidumbres de y son demasiado dispares"
    })
}

fn weighted_fallback(reason: &str) -> String {
    format!("No se pudo hacer el ajuste ponderado: {reason}. Se muestra el ajuste común.")
}

fn chi_squared_warning(chi_squared: f64, dof: u32, alpha: f64) -> Option<String> {
    use statrs::distribution::{ChiSquared, ContinuousCDF};
    let limit = ChiSquared::new(f64::from(dof))
        .ok()?
        .inverse_cdf(1.0 - alpha / 100.0);
    (chi_squared > limit).then(|| {
        format!(
            "Los puntos se apartan de la recta más de lo que explican sus incertidumbres (χ² = {}, ν = {dof}).",
            if !chi_squared.is_finite() {
                "∞".to_string()
            } else if chi_squared >= 1e4 {
                format!("{chi_squared:.3e}").replace('.', ",")
            } else {
                let digits = 3 - chi_squared.log10().floor().clamp(0.0, 3.0) as usize;
                format!("{chi_squared:.digits$}").replace('.', ",")
            }
        )
    })
}

struct PointResultSeries {
    values: Vec<f64>,
    u: Vec<f64>,
    nu: Vec<f64>,
    fit_undefined: Vec<bool>,
    not_derivable: bool,
    on_kink: bool,
}

fn point_series(
    run: &RunCtx,
    tree: &Node,
    contexts: &[PointContext],
    states: &[RunState],
    extras: &HashMap<&str, f64>,
) -> PointResultSeries {
    let mut series = PointResultSeries {
        values: Vec::new(),
        u: Vec::new(),
        nu: Vec::new(),
        fit_undefined: Vec::new(),
        not_derivable: false,
        on_kink: false,
    };
    for (i, (ctx, state)) in contexts.iter().zip(states).enumerate() {
        let mut bound: HashMap<&str, f64> = ctx.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        bound.extend(extras);
        let value = eval_compiled(tree, &bound);
        let r = run.run_u(tree, false, i, ctx, state);
        let u = r.checked(value, &mut series.not_derivable, &mut series.on_kink);
        series.u.push(u);
        series.nu.push(uncertainty::nu_of(u, r.nu));
        series.fit_undefined.push(r.fit_undefined);
        series.values.push(value);
    }
    series
}

fn point_result_outputs(
    run: &RunCtx,
    compiled_points: &[(&PracticePointResult, Node)],
    contexts: &[PointContext],
    states: &[RunState],
    extras: &HashMap<&str, f64>,
    warnings: &mut Vec<String>,
) -> Vec<PointResultComputation> {
    compiled_points
        .iter()
        .map(|(pr, tree)| {
            let series = point_series(run, tree, contexts, states, extras);
            let subject = format!(
                "derivada por punto \"{}\" ({} = {})",
                pr.name, pr.symbol, pr.formula
            );
            warnings.extend(u_warning(
                ("la", "de la"),
                &subject,
                series.not_derivable,
                series.on_kink,
            ));
            PointResultComputation {
                symbol: pr.symbol.clone(),
                name: pr.name.clone(),
                unit: pr.unit.clone(),
                u_expanded: series
                    .u
                    .iter()
                    .zip(&series.nu)
                    .zip(&series.fit_undefined)
                    .map(|((&u, &nu), &fit)| {
                        expanded(run.coverage, (u, nu), fit, &pr.symbol, warnings)
                    })
                    .collect(),
                values: series.values,
                u: series.u,
                nu: series.nu,
            }
        })
        .collect()
}

fn point_leaf(s: &str, k: usize) -> String {
    format!("{s}__p{k}")
}

fn run_leaf(s: &str, i: usize) -> String {
    format!("{s}__c{i}")
}

fn endpoint_index(suffix: &str, n: usize) -> Option<usize> {
    match suffix {
        "_first" => (n > 0).then_some(0),
        "_first2" => (n > 1).then_some(1),
        "_last" => n.checked_sub(1),
        "_last2" => n.checked_sub(2),
        _ => None,
    }
}

struct AggregateEnv<'a> {
    values: HashMap<String, f64>,
    series_len: HashMap<&'a str, usize>,
    intermediates: &'a [PracticeIntermediate],
    n_points: usize,
    point_leaves: HashMap<String, (f64, f64, f64)>,
    leaf_point: HashMap<String, (&'a str, usize, f64)>,
    run_leaves: HashMap<String, (usize, bool)>,
    owned_trees: Vec<(String, Node)>,
    exact_aggregates: std::collections::HashSet<String>,
    referenced: std::collections::HashSet<String>,
}

struct AggregateInputs<'a> {
    formulas: &'a HashMap<&'a str, &'a Node>,
    exact: &'a HashMap<&'a str, f64>,
    us: &'a Us,
    line: &'a [Factor<'a>],
    point_inputs: &'a PointInputs<'a>,
    coverage: Coverage,
}

impl<'a> AggregateEnv<'a> {
    fn build(
        intermediates: &'a [PracticeIntermediate],
        contexts: &[PointContext],
        values: HashMap<String, f64>,
        per_point: &[&'a PracticeQuantity],
        by_quantity: &HashMap<&str, &MeasurementInput>,
        point_us: &PointUs,
        compiled: &CompiledIntermediates,
    ) -> Self {
        let mut env = Self {
            values,
            series_len: HashMap::new(),
            intermediates,
            n_points: contexts.len(),
            point_leaves: HashMap::new(),
            leaf_point: HashMap::new(),
            run_leaves: HashMap::new(),
            owned_trees: Vec::new(),
            exact_aggregates: Default::default(),
            referenced: Default::default(),
        };
        env.add_series(per_point, by_quantity, point_us);
        env.add_intermediate_endpoints(contexts);
        env.add_run_leaves(compiled);
        env
    }

    fn add_series(
        &mut self,
        per_point: &[&'a PracticeQuantity],
        by_quantity: &HashMap<&str, &MeasurementInput>,
        point_us: &PointUs,
    ) {
        for q in per_point {
            let sym = &q.symbol;
            let series = by_quantity
                .get(q.id.as_str())
                .map(|m| m.point_values())
                .unwrap_or_default();
            self.series_len.insert(sym.as_str(), series.len());
            self.insert_endpoints(sym, series.len(), |i| series[i]);
            self.add_point_leaves(q, &series, point_us);
        }
    }

    fn add_intermediate_endpoints(&mut self, contexts: &[PointContext]) {
        for it in self.intermediates {
            let sym = &it.symbol;
            self.insert_endpoints(sym, self.n_points, |i| {
                contexts[i].get(sym).copied().unwrap_or(f64::NAN)
            });
        }
    }

    fn insert_endpoints(&mut self, sym: &str, n: usize, at: impl Fn(usize) -> f64) {
        for suffix in ENDPOINT_SUFFIXES {
            let value = endpoint_index(suffix, n).map_or(f64::NAN, &at);
            self.values.insert(format!("{sym}{suffix}"), value);
        }
    }

    fn add_point_leaves(&mut self, q: &'a PracticeQuantity, series: &[f64], point_us: &PointUs) {
        for (k, &value) in series.iter().enumerate() {
            let (u_c, u_b, nu) = u_at(point_us, &q.symbol, k);
            self.point_leaves
                .insert(point_leaf(&q.symbol, k), (value, u_c, nu));
            self.leaf_point
                .insert(point_leaf(&q.symbol, k), (q.id.as_str(), k, u_b));
        }
        if series.is_empty() {
            self.point_leaves.insert(
                point_leaf(&q.symbol, 0),
                (f64::NAN, f64::NAN, f64::INFINITY),
            );
        }
    }

    fn add_run_leaves(&mut self, compiled: &CompiledIntermediates) {
        let mut runs: Vec<usize> = ENDPOINT_SUFFIXES
            .iter()
            .filter_map(|suffix| endpoint_index(suffix, self.n_points))
            .collect();
        runs.sort_unstable();
        runs.dedup();
        for (it, _) in compiled {
            for &i in &runs {
                let renamed = rename_symbols(&it.formula, |s| self.at_run(s, i));
                self.run_leaves
                    .insert(run_leaf(&it.symbol, i), (i, it.on_means));
                match super::parse(&renamed) {
                    Ok(tree) => self.owned_trees.push((run_leaf(&it.symbol, i), tree)),
                    Err(_) => {
                        self.point_leaves
                            .insert(run_leaf(&it.symbol, i), (f64::NAN, f64::NAN, f64::INFINITY));
                    }
                }
            }
        }
    }

    fn is_intermediate(&self, s: &str) -> bool {
        self.intermediates.iter().any(|i| i.symbol == s)
    }

    fn at_run(&self, s: &str, i: usize) -> Option<String> {
        match self.series_len.get(s) {
            Some(&n) => Some(point_leaf(s, i.min(n.saturating_sub(1)))),
            None => self.is_intermediate(s).then(|| run_leaf(s, i)),
        }
    }

    fn canonical(&self, s: &str) -> Option<String> {
        let (base, suffix) = endpoint_of(s)?;
        match self.series_len.get(base) {
            Some(&n) => endpoint_index(suffix, n).map(|k| point_leaf(base, k)),
            None if self.is_intermediate(base) => {
                endpoint_index(suffix, self.n_points).map(|i| run_leaf(base, i))
            }
            None => None,
        }
    }

    fn leaf(&self, s: &str, inputs: &AggregateInputs) -> (f64, f64, f64) {
        if let Some(&point) = self.point_leaves.get(s) {
            point
        } else if let Some(&v) = inputs.exact.get(s) {
            (v, 0.0, f64::INFINITY)
        } else if self.exact_aggregates.contains(s) {
            (
                self.values.get(s).copied().unwrap_or(f64::NAN),
                0.0,
                f64::INFINITY,
            )
        } else {
            let (u, nu) = inputs.us.get(s).copied().unwrap_or(NO_U);
            (self.values.get(s).copied().unwrap_or(0.0), u, nu)
        }
    }

    fn propagate_with_replicas(&self, tree: &Node, inputs: &AggregateInputs) -> Propagated {
        let deps: HashMap<&str, &Node> = inputs
            .formulas
            .iter()
            .map(|(&s, &t)| (s, t))
            .chain(self.owned_trees.iter().map(|(s, t)| (s.as_str(), t)))
            .collect();
        let leaf = |s: &str| self.leaf(s, inputs);
        let by_point = per_replica_points(
            tree,
            &deps,
            &self.leaf_point,
            &self.run_leaves,
            inputs.point_inputs,
            &leaf,
        );
        let leaf_b = |s: &str| match self.leaf_point.get(s) {
            Some(&(_, _, u_b)) if by_point.varied.contains(s) => (leaf(s).0, u_b, f64::INFINITY),
            _ => leaf(s),
        };
        let mut propagated = propagate(tree, &deps, &leaf_b, inputs.line);
        let mut parts = by_point.type_a;
        let u = parts
            .iter()
            .fold(propagated.u, |u, &(a, _)| uncertainty::combine(u, a));
        parts.push((propagated.u, propagated.nu));
        propagated.u = u;
        if !propagated.nu.is_nan() {
            propagated.nu =
                uncertainty::nu_of(propagated.u, uncertainty::welch_satterthwaite(&parts));
        }
        propagated
    }

    fn propagation(
        &self,
        agg: &PracticeAggregate,
        canonical_tree: Option<&Node>,
        value: f64,
        inputs: &AggregateInputs,
    ) -> Propagated {
        match (canonical_tree, agg.has_uncertainty) {
            (_, false) => Propagated {
                value,
                u: 0.0,
                nu: f64::INFINITY,
                kink: false,
                fit_undefined: false,
            },
            (Some(tree), true) => self.propagate_with_replicas(tree, inputs),
            (None, true) => Propagated {
                value,
                u: f64::NAN,
                nu: f64::NAN,
                kink: false,
                fit_undefined: false,
            },
        }
    }

    fn record(&mut self, agg: &PracticeAggregate, value: f64, canonical_tree: Option<Node>) {
        self.values.insert(agg.symbol.clone(), value);
        match (agg.has_uncertainty, canonical_tree) {
            (false, _) => {
                self.exact_aggregates.insert(agg.symbol.clone());
            }
            (true, Some(tree)) => self.owned_trees.push((agg.symbol.clone(), tree)),
            (true, None) => {
                self.point_leaves
                    .insert(agg.symbol.clone(), (value, f64::NAN, f64::INFINITY));
            }
        }
    }

    fn aggregate(
        &mut self,
        agg: &PracticeAggregate,
        inputs: &AggregateInputs,
        warnings: &mut Vec<String>,
    ) -> Option<AggregateComputation> {
        let allowed: Vec<String> = self.values.keys().cloned().collect();
        let tree = match compile_formula(&agg.formula, &allowed) {
            Ok(tree) => tree,
            Err(e) => {
                warnings.push(skipped("el mensurando agregado", &agg.symbol, &e));
                return None;
            }
        };
        self.referenced
            .extend(tree.iter_variable_identifiers().map(str::to_string));
        let bound: HashMap<&str, f64> = self.values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let value = eval_compiled(&tree, &bound);
        let canonical_tree =
            super::parse(&rename_symbols(&agg.formula, |s| self.canonical(s))).ok();
        let propagated = self.propagation(agg, canonical_tree.as_ref(), value, inputs);
        let u = if value.is_finite() {
            propagated.u
        } else {
            f64::NAN
        };
        warnings.extend(aggregate_warning(agg, value, u, propagated.kink));
        self.record(agg, value, canonical_tree);
        let nu = uncertainty::nu_of(u, propagated.nu);
        Some(AggregateComputation {
            symbol: agg.symbol.clone(),
            name: agg.name.clone(),
            unit: agg.unit.clone(),
            value,
            u,
            u_expanded: expanded(
                inputs.coverage,
                (u, nu),
                propagated.fit_undefined,
                &agg.symbol,
                warnings,
            ),
            has_uncertainty: agg.has_uncertainty,
            nu,
        })
    }

    fn endpoint_mismatch_warnings(
        &self,
        per_point: &[&PracticeQuantity],
        warnings: &mut Vec<String>,
    ) {
        let n_points = self.n_points;
        for q in per_point {
            let sym = q.symbol.as_str();
            let n = self.series_len.get(sym).copied().unwrap_or(0);
            if n == n_points {
                continue;
            }
            let used = ENDPOINT_SUFFIXES
                .iter()
                .any(|suf| self.referenced.contains(&format!("{sym}{suf}")));
            if used {
                warnings.push(format!(
                    "Un mensurando agregado usa un extremo de \"{sym}\", que tiene {n} punto(s) frente a {n_points} del ajuste; el extremo se toma de la serie completa de \"{sym}\". Revisa que las cantidades de puntos coincidan."
                ));
            }
        }
    }
}

fn aggregate_warning(agg: &PracticeAggregate, value: f64, u: f64, kink: bool) -> Option<String> {
    if !value.is_finite() {
        Some(format!(
            "El mensurando agregado \"{}\" ({} = {}) no dio un valor finito; revisa la formula y las lecturas (p. ej. division por cero).",
            agg.name, agg.symbol, agg.formula
        ))
    } else if !u.is_finite() {
        Some(format!(
            "La incertidumbre del mensurando agregado \"{}\" ({} = {}) no se puede calcular con estos valores: la fórmula no es derivable ahí (p. ej. una raíz en 0) o falta la de una magnitud.",
            agg.name, agg.symbol, agg.formula
        ))
    } else if kink && u > 0.0 {
        Some(format!(
            "El mensurando agregado \"{}\" ({} = {}) cae justo en un quiebre de la fórmula (un valor absoluto en 0 o un mínimo/máximo empatado): la incertidumbre se calculó con una sola de las ramas (la de mayor incertidumbre), así que puede no ser exacta.",
            agg.name, agg.symbol, agg.formula
        ))
    } else {
        None
    }
}

/// Regresión lineal sobre los puntos que dan las fórmulas de eje, con mensurandos y agregados.
///
/// ```
/// # use std::collections::HashMap;
/// # use quantify::computation::{compute_regresion, MeasurementInput};
/// # use quantify::db::PracticeQuantity;
/// # let q = |symbol: &str| PracticeQuantity {
/// #     id: symbol.into(), practice_id: "p".into(), symbol: symbol.into(), name: symbol.into(),
/// #     unit: String::new(), repeated: false, quantity: None, position: 0, is_given: false,
/// #     replicas_per_point: None, per_point: true, has_uncertainty: true, optional: false,
/// #     default_value: None, slot_count: None, ..Default::default()
/// # };
/// # let m = |id: &str, values: Vec<f64>| MeasurementInput {
/// #     quantity_id: id.into(), instrument_id: None, scale_id: None, values, given_u: None,
/// #     point_replicas: None, operator_replicas: None,
/// #     operator_instruments: None,
/// #     ..Default::default()
/// # };
/// let analysis = compute_regresion(
///     &[q("x"), q("y")], &[], &[], &[], &[], &HashMap::new(), "x", "y",
///     &[m("x", vec![1.0, 2.0, 3.0]), m("y", vec![2.0, 4.0, 6.0])], 2.0,
/// )
/// .unwrap();
/// assert!((analysis.regression.unwrap().slope - 2.0).abs() < 1e-12);
/// ```
#[allow(clippy::too_many_arguments)]
pub fn compute_regresion(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    results: &[PracticeResult],
    point_results: &[PracticePointResult],
    aggregates: &[PracticeAggregate],
    scales: &HashMap<String, InstrumentScale>,
    x_formula: &str,
    y_formula: &str,
    measurements: &[MeasurementInput],
    coverage: impl Into<Coverage>,
) -> anyhow::Result<FormAnalysis> {
    compute_regresion_weighted(
        quantities,
        intermediates,
        results,
        point_results,
        aggregates,
        scales,
        x_formula,
        y_formula,
        measurements,
        coverage,
        false,
        crate::practices::DEFAULT_ALPHA,
    )
}

/// Como `compute_regresion`; con `weighted` ajusta con pesos 1/u(y)² (ISO/TS 28037 §6).
///
/// ```
/// # use std::collections::HashMap;
/// # use quantify::computation::{compute_regresion_weighted, MeasurementInput};
/// # use quantify::db::PracticeQuantity;
/// # let q = |symbol: &str| PracticeQuantity {
/// #     id: symbol.into(), practice_id: "p".into(), symbol: symbol.into(), name: symbol.into(),
/// #     unit: String::new(), repeated: false, quantity: None, position: 0, is_given: false,
/// #     replicas_per_point: None, per_point: true, has_uncertainty: true, optional: false,
/// #     default_value: None, slot_count: None, ..Default::default()
/// # };
/// # let m = |id: &str, values: Vec<f64>| MeasurementInput {
/// #     quantity_id: id.into(), instrument_id: None, scale_id: None, values, given_u: None,
/// #     point_replicas: None, operator_replicas: None,
/// #     operator_instruments: None,
/// #     ..Default::default()
/// # };
/// let analysis = compute_regresion_weighted(
///     &[q("x"), q("y")], &[], &[], &[], &[], &HashMap::new(), "x", "y",
///     &[m("x", vec![1.0, 2.0, 3.0]), m("y", vec![2.0, 4.0, 6.0])], 2.0, true, 5.0,
/// )
/// .unwrap();
/// assert!(!analysis.regression.unwrap().weighted);
/// assert!(analysis.warnings[0].contains("incertidumbre de y vale 0"));
/// ```
#[allow(clippy::too_many_arguments)]
pub fn compute_regresion_weighted(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    results: &[PracticeResult],
    point_results: &[PracticePointResult],
    aggregates: &[PracticeAggregate],
    scales: &HashMap<String, InstrumentScale>,
    x_formula: &str,
    y_formula: &str,
    measurements: &[MeasurementInput],
    coverage: impl Into<Coverage>,
    weighted: bool,
    alpha: f64,
) -> anyhow::Result<FormAnalysis> {
    let coverage = coverage.into();
    let (points, mut warnings, contexts, axis_trees) = build_points(
        quantities,
        intermediates,
        x_formula,
        y_formula,
        measurements,
        "se necesitan al menos 2 puntos para el ajuste lineal",
    )?;

    let no_fit = || anyhow::anyhow!("no se pudo ajustar la recta (¿todos los x iguales?)");
    let plain_fit = analysis::linear_regression("x", "y", &points).ok_or_else(no_fit)?;

    let by_quantity: HashMap<&str, &MeasurementInput> = measurements
        .iter()
        .map(|m| (m.quantity_id.as_str(), m))
        .collect();
    let shared: Vec<&PracticeQuantity> = quantities
        .iter()
        .filter(|q| !q.measured_per_point())
        .collect();
    let mut means: HashMap<String, f64> = HashMap::new();
    let mut us = Us::new();
    let computed = compute_quantities(
        &shared,
        &by_quantity,
        scales,
        None,
        coverage,
        &mut means,
        &mut us,
        &mut warnings,
    )?;
    let quantity_symbols: Vec<String> = quantities.iter().map(|q| q.symbol.clone()).collect();
    let (compiled_intermediates, _) = compile_intermediates(quantity_symbols, intermediates)?;
    let axes = AxisFit {
        points: &points,
        contexts: &contexts,
        axis_trees: &axis_trees,
        compiled: &compiled_intermediates,
    };
    let weighted_fit = weighted.then(|| {
        let (u_y, kink_warning) = y_point_us(
            quantities,
            measurements,
            &by_quantity,
            scales,
            &means,
            &axes,
            coverage,
        )?;
        let (u_y, nu_y): (Vec<f64>, Vec<f64>) = u_y.into_iter().unzip();
        let (fit, chi_squared) = analysis::weighted_linear_regression("x", "y", &points, &u_y)
            .ok_or_else(|| weighted_fit_failure(&u_y))?;
        warnings.extend(kink_warning);
        let weights = analysis::relative_weights(&u_y);
        let nus = analysis::weighted_fit_nus(&points, &u_y, &nu_y);
        Ok::<_, String>((fit, (weights, nus), chi_squared))
    });
    let (fit, weights, chi_squared) = match weighted_fit {
        Some(Ok((fit, weights, chi_squared))) => (fit, Some(weights), chi_squared),
        Some(Err(warning)) => {
            warnings.push(warning);
            (plain_fit, None, None)
        }
        None => (plain_fit, None, None),
    };
    let weighted = weights.is_some();
    let chi_squared_dof = chi_squared.map(|_| (points.len() - 2) as u32);
    if let (Some(chi2), Some(dof)) = (chi_squared, chi_squared_dof) {
        warnings.extend(chi_squared_warning(chi2, dof, alpha));
    }
    let chi_squared = chi_squared.filter(|c| c.is_finite());
    let chi_squared_dof = chi_squared.and(chi_squared_dof);
    means.insert("slope".into(), fit.slope);
    means.insert("intercept".into(), fit.intercept);
    let mut allowed: Vec<String> = shared.iter().map(|q| q.symbol.clone()).collect();
    allowed.push("slope".into());
    allowed.push("intercept".into());
    let point_inputs = PointInputs::new(quantities, measurements);
    let loads = shared_loads(
        &shared,
        &us,
        &axes,
        weights.as_ref().map(|(w, _)| w.as_slice()),
        &point_inputs,
        &mut warnings,
    );
    let nus = match (&weights, points.len()) {
        (Some((_, nus)), _) => *nus,
        (None, n) if n > 2 => ((n - 2) as f64, (n - 2) as f64, (n - 2) as f64),
        _ => (f64::NAN, f64::NAN, f64::NAN),
    };
    let fit_nu = |u: f64, nu: f64| {
        if u == 0.0 && !nu.is_nan() {
            f64::INFINITY
        } else {
            uncertainty::nu_of(u, nu)
        }
    };
    let (line, totals) = line_factors(&fit, nus, &loads);
    let (derived, result_trees) = derive_results(
        results,
        &allowed,
        &means,
        &us,
        &line,
        coverage,
        &mut warnings,
    )?;

    let mut extras: HashMap<&str, f64> = HashMap::new();
    extras.insert("slope", fit.slope);
    extras.insert("intercept", fit.intercept);
    for d in &derived {
        extras.insert(d.symbol.as_str(), d.value);
    }
    let exact: HashMap<&str, f64> = derived
        .iter()
        .filter(|d| !d.has_uncertainty)
        .map(|d| (d.symbol.as_str(), d.value))
        .collect();
    let formulas: HashMap<&str, &Node> = compiled_intermediates
        .iter()
        .map(|(it, tree)| (it.symbol.as_str(), tree))
        .chain(
            result_trees
                .iter()
                .filter(|(s, _)| !exact.contains_key(s.as_str()))
                .map(|(s, tree)| (s.as_str(), tree)),
        )
        .collect();
    let compiled_points = compile_point_results(
        point_results,
        &point_result_symbols(quantities, intermediates, &derived),
        &mut warnings,
    );
    let roots = aggregate_roots(aggregates);
    let used = reachable_symbols(
        &formulas,
        compiled_points
            .iter()
            .flat_map(|(_, tree)| tree.iter_variable_identifiers())
            .chain(roots.iter().map(String::as_str))
            .chain(intermediates.iter().map(|it| it.symbol.as_str()))
            .chain(axis_trees.iter().flat_map(Node::iter_variable_identifiers))
            .collect(),
    );
    let per_point: Vec<&PracticeQuantity> = quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .collect();
    let point_us = used_point_us(
        &per_point,
        |s| used.contains(s),
        &by_quantity,
        scales,
        &mut warnings,
    );
    let in_formulas: std::collections::HashSet<&str> = formulas
        .values()
        .flat_map(|tree| tree.iter_variable_identifiers())
        .collect();
    let mut appreciations =
        point_appreciations(&per_point, |s| used.contains(s), &by_quantity, scales);
    appreciations.extend(
        computed
            .into_iter()
            .filter(|q| used.contains(&q.symbol) || in_formulas.contains(q.symbol.as_str()))
            .filter_map(|q| Some((q.symbol, q.appreciation?))),
    );
    let run = RunCtx {
        means: Some(&means),
        exact: Some(&exact),
        factors: &line,
        ..RunCtx::new(
            point_inputs,
            quantities,
            &compiled_intermediates,
            &formulas,
            &point_us,
            &us,
            coverage,
        )
    };
    let (intermediates_out, mut states) =
        intermediate_uncertainties(&run, &contexts, &mut warnings);
    for state in &mut states {
        state
            .reps
            .extend(extras.iter().map(|(&s, &v)| (s, vec![v])));
    }
    let u_points = axis_point_us(&run, &axes, &states, [x_formula, y_formula], &mut warnings);
    let point_results_out = point_result_outputs(
        &run,
        &compiled_points,
        &contexts,
        &states,
        &extras,
        &mut warnings,
    );

    let mut agg_values: HashMap<String, f64> = means.clone();
    for d in &derived {
        agg_values.insert(d.symbol.clone(), d.value);
    }
    let mut env = AggregateEnv::build(
        intermediates,
        &contexts,
        agg_values,
        &per_point,
        &by_quantity,
        &point_us,
        &compiled_intermediates,
    );
    let inputs = AggregateInputs {
        formulas: &formulas,
        exact: &exact,
        us: &us,
        line: &line,
        point_inputs: &run.inputs,
        coverage,
    };
    let aggregates_out: Vec<AggregateComputation> = aggregates
        .iter()
        .filter_map(|agg| env.aggregate(agg, &inputs, &mut warnings))
        .collect();
    env.endpoint_mismatch_warnings(&per_point, &mut warnings);
    let (nu_slope, nu_intercept) = (fit_nu(fit.u_slope, nus.0), fit_nu(fit.u_intercept, nus.2));
    let (slope_undefined, intercept_undefined) = undefined_nus(nus);
    let u_slope_total_expanded = totals.u_slope.map(|u| {
        expanded(
            coverage,
            (u, totals.nu_slope.unwrap_or(f64::NAN)),
            slope_undefined,
            "pendiente total",
            &mut warnings,
        )
    });
    let u_intercept_total_expanded = totals.u_intercept.map(|u| {
        expanded(
            coverage,
            (u, totals.nu_intercept.unwrap_or(f64::NAN)),
            intercept_undefined,
            "intercepto total",
            &mut warnings,
        )
    });
    merge_t_fallback_warnings(&mut warnings);

    Ok(FormAnalysis {
        k: coverage.k(),
        confidence: coverage.confidence(),
        quantities: Vec::new(),
        regression: Some(RegressionResult {
            points,
            slope: fit.slope,
            intercept: fit.intercept,
            u_slope: fit.u_slope,
            u_intercept: fit.u_intercept,
            u_slope_expanded: expanded_quietly(coverage, fit.u_slope, nu_slope),
            u_intercept_expanded: expanded_quietly(coverage, fit.u_intercept, nu_intercept),
            u_slope_total_expanded,
            u_intercept_total_expanded,
            u_slope_total: totals.u_slope,
            u_intercept_total: totals.u_intercept,
            nu_slope,
            nu_intercept,
            nu_slope_total: totals.nu_slope,
            nu_intercept_total: totals.nu_intercept,
            shared: loads.iter().map(|l| l.symbol.to_string()).collect(),
            r_squared: fit.r_squared,
            u_points,
            x_label: x_formula.to_string(),
            y_label: y_formula.to_string(),
            weighted,
            chi_squared,
            chi_squared_dof,
        }),
        scatters: Vec::new(),
        derived,
        determinations: Vec::new(),
        intermediates: intermediates_out,
        point_results: point_results_out,
        aggregates: aggregates_out,
        warnings,
        parts: Vec::new(),
        compatibility: std::collections::BTreeMap::new(),
        point_appreciations: appreciations,
    })
}

/// Curvas sin ajuste: un gráfico de puntos por cada curva, sobre el mismo barrido.
///
/// ```
/// # use quantify::computation::{compute_curva, CurveSpec, MeasurementInput};
/// # use quantify::db::PracticeQuantity;
/// # let q = |symbol: &str| PracticeQuantity {
/// #     id: symbol.into(), practice_id: "p".into(), symbol: symbol.into(), name: symbol.into(),
/// #     unit: String::new(), repeated: false, quantity: None, position: 0, is_given: false,
/// #     replicas_per_point: None, per_point: true, has_uncertainty: true, optional: false,
/// #     default_value: None, slot_count: None, ..Default::default()
/// # };
/// # let m = |id: &str, values: Vec<f64>| MeasurementInput {
/// #     quantity_id: id.into(), instrument_id: None, scale_id: None, values, given_u: None,
/// #     point_replicas: None, operator_replicas: None,
/// #     operator_instruments: None,
/// #     ..Default::default()
/// # };
/// let curve = CurveSpec { x_formula: "R", y_formula: "I*I*R", x_log: false };
/// let (analysis, _) = compute_curva(
///     &[q("R"), q("I")], &[], &[curve],
///     &[m("R", vec![1.0, 2.0]), m("I", vec![1.0, 0.5])], 2.0,
/// )
/// .unwrap();
/// assert_eq!(analysis.scatters[0].points, vec![(1.0, 1.0), (2.0, 0.5)]);
/// ```
pub fn compute_curva(
    quantities: &[PracticeQuantity],
    intermediates: &[PracticeIntermediate],
    curves: &[CurveSpec],
    measurements: &[MeasurementInput],
    coverage: impl Into<Coverage>,
) -> anyhow::Result<(FormAnalysis, Vec<PointContext>)> {
    let coverage = coverage.into();
    let mut scatters = Vec::with_capacity(curves.len());
    let mut warnings = Vec::new();
    let mut contexts: Vec<PointContext> = Vec::new();
    for curve in curves {
        let (points, mut curve_warnings, ctx, _) = build_points(
            quantities,
            intermediates,
            curve.x_formula,
            curve.y_formula,
            measurements,
            "se necesitan al menos 2 puntos para graficar la curva",
        )?;
        if contexts.is_empty() {
            contexts = ctx;
        }

        if curve.x_log && points.iter().any(|(x, _)| *x <= 0.0) {
            anyhow::bail!("el eje x es logaritmico pero un punto tiene x <= 0");
        }

        scatters.push(ScatterResult {
            points,
            x_label: curve.x_formula.to_string(),
            y_label: curve.y_formula.to_string(),
            x_log: curve.x_log,
        });
        for w in curve_warnings.drain(..) {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
    }

    let analysis = FormAnalysis {
        k: coverage.k(),
        confidence: coverage.confidence(),
        quantities: Vec::new(),
        regression: None,
        scatters,
        derived: Vec::new(),
        determinations: Vec::new(),
        intermediates: Vec::new(),
        point_results: Vec::new(),
        aggregates: Vec::new(),
        warnings,
        parts: Vec::new(),
        compatibility: std::collections::BTreeMap::new(),
        point_appreciations: std::collections::BTreeMap::new(),
    };
    Ok((analysis, contexts))
}

fn skipped(what: &str, symbol: &str, error: &anyhow::Error) -> String {
    format!("No se calculó {what} {symbol}: {error}. Revisá su fórmula en la práctica.")
}

type CompiledResults = Vec<(String, Node)>;

struct Propagated {
    value: f64,
    u: f64,
    nu: f64,
    kink: bool,
    fit_undefined: bool,
}

type Us = HashMap<String, (f64, f64)>;

const NO_U: (f64, f64) = (0.0, f64::INFINITY);

fn dependencies<'a>(
    tree: &'a Node,
    formulas: &HashMap<&'a str, &'a Node>,
) -> (Vec<&'a str>, Vec<&'a str>) {
    fn visit<'a>(
        name: &str,
        formulas: &HashMap<&'a str, &'a Node>,
        seen: &mut Vec<&'a str>,
        order: &mut Vec<&'a str>,
    ) {
        let Some((&key, tree)) = formulas.get_key_value(name) else {
            return;
        };
        if seen.contains(&key) {
            return;
        }
        seen.push(key);
        for v in tree.iter_variable_identifiers() {
            visit(v, formulas, seen, order);
        }
        order.push(key);
    }
    let (mut seen, mut order) = (Vec::new(), Vec::new());
    for v in tree.iter_variable_identifiers() {
        visit(v, formulas, &mut seen, &mut order);
    }
    let vars: Vec<&str> = order
        .iter()
        .map(|name| formulas[name])
        .chain(std::iter::once(tree))
        .flat_map(|t| t.iter_variable_identifiers())
        .filter(|v| !CONSTANTS.iter().any(|(name, _)| name == v) && !formulas.contains_key(v))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    (order, vars)
}

fn propagate(
    tree: &Node,
    formulas: &HashMap<&str, &Node>,
    leaf: &dyn Fn(&str) -> (f64, f64, f64),
    factors: &[Factor],
) -> Propagated {
    let (order, vars) = dependencies(tree, formulas);
    let leaves: Vec<(f64, f64, f64)> = vars.iter().map(|v| leaf(v)).collect();
    let means: Vec<f64> = leaves.iter().map(|l| l.0).collect();
    let mut us: Vec<f64> = leaves.iter().map(|l| l.1).collect();
    let position = |symbol: &str| vars.iter().position(|v| *v == symbol);
    let factor_loads: Vec<Vec<(usize, f64)>> = factors
        .iter()
        .map(|factor| {
            factor
                .loads
                .iter()
                .filter_map(|&(s, load)| Some((position(s)?, load)))
                .collect()
        })
        .collect();
    for &(i, _) in factor_loads.iter().flatten() {
        us[i] = 0.0;
    }
    let n = vars.len();
    let weigh = |d: &[f64]| uncertainty::propagated_u(d, &us, &factor_loads);
    let mut plain: HashMap<&str, f64> = vars.iter().copied().zip(means.iter().copied()).collect();
    let mut duals: HashMap<&str, Dual> = vars
        .iter()
        .zip(&means)
        .enumerate()
        .map(|(k, (&s, &v))| (s, Dual::variable(v, k, n)))
        .collect();
    for &name in &order {
        let dep = formulas[name];
        plain.insert(name, eval_compiled(dep, &plain));
        duals.insert(name, eval_dual(dep, &duals, n, &weigh));
    }
    let value = eval_compiled(tree, &plain);
    let outcome = eval_dual(tree, &duals, n, &weigh);
    let u = if value.is_finite() {
        uncertainty::propagated_u(&outcome.d, &us, &factor_loads)
    } else {
        f64::NAN
    };
    let mut sources: Vec<(&str, f64, f64, bool)> = Vec::new();
    for (loads, factor) in factor_loads.iter().zip(factors) {
        let c = loads
            .iter()
            .map(|&(i, l)| uncertainty::unless_zero(outcome.d[i], l))
            .sum::<f64>();
        let sensitive = loads.iter().any(|&(i, _)| outcome.d[i] != 0.0);
        match sources.iter_mut().find(|(s, ..)| *s == factor.source) {
            Some(entry) => {
                if entry.2.total_cmp(&factor.nu).is_ne() {
                    entry.2 = f64::NAN;
                }
                entry.1 = uncertainty::combine(entry.1, c);
                entry.3 |= sensitive;
            }
            None => sources.push((factor.source, c, factor.nu, sensitive)),
        }
    }
    let undefined = outcome
        .d
        .iter()
        .zip(&us)
        .zip(&leaves)
        .any(|((&g, &u), l)| uncertainty::unless_zero(g, u) != 0.0 && l.2.is_nan())
        || sources
            .iter()
            .any(|&(_, _, nu, sensitive)| sensitive && nu.is_nan());
    let contributions: Vec<(f64, f64)> = outcome
        .d
        .iter()
        .zip(&us)
        .zip(&leaves)
        .map(|((&g, &u), l)| (uncertainty::unless_zero(g, u), l.2))
        .chain(sources.iter().map(|&(_, c, nu, _)| (c, nu)))
        .collect();
    Propagated {
        value,
        u,
        nu: if undefined {
            f64::NAN
        } else {
            uncertainty::nu_of(u, uncertainty::welch_satterthwaite(&contributions))
        },
        kink: outcome.kink,
        fit_undefined: sources
            .iter()
            .any(|&(source, _, nu, sensitive)| source.is_empty() && sensitive && nu.is_nan()),
    }
}

fn derive_results(
    results: &[PracticeResult],
    allowed: &[String],
    means_by_symbol: &HashMap<String, f64>,
    u_by_symbol: &Us,
    factors: &[Factor],
    coverage: Coverage,
    warnings: &mut Vec<String>,
) -> anyhow::Result<(Vec<DerivedComputation>, CompiledResults)> {
    let mut scope = allowed.to_vec();
    scope.extend(results.iter().map(|r| r.symbol.clone()));
    let trees = compile_results(results, &scope, warnings);
    let (order, blocked) = super::formula::chain_order(&result_uses(results, &trees));
    for &i in blocked.iter().filter(|&&i| trees[i].is_some()) {
        warnings.push(format!(
            "No se calculó el mensurando {}: depende de sí mismo o de un mensurando que no se pudo calcular. Revisá su fórmula en la práctica.",
            results[i].symbol
        ));
    }

    let mut computed: Vec<Option<DerivedComputation>> = (0..results.len()).map(|_| None).collect();
    let mut notes: Vec<Option<String>> = vec![None; results.len()];
    {
        let formulas: HashMap<&str, &Node> = results
            .iter()
            .enumerate()
            .filter(|(i, r)| !blocked.contains(i) && r.has_uncertainty)
            .filter_map(|(i, r)| Some((r.symbol.as_str(), trees[i].as_ref()?)))
            .collect();
        let mut exact: HashMap<&str, f64> = HashMap::new();
        for &i in &order {
            let result = &results[i];
            let Some(tree) = trees[i].as_ref() else {
                continue;
            };
            let leaf = |s: &str| match exact.get(s) {
                Some(&value) => (value, 0.0, f64::INFINITY),
                None => {
                    let (u, nu) = u_by_symbol.get(s).copied().unwrap_or(NO_U);
                    (means_by_symbol.get(s).copied().unwrap_or(0.0), u, nu)
                }
            };
            let propagated = propagate(tree, &formulas, &leaf, factors);
            notes[i] = result_note(result, &propagated);
            let Propagated {
                value,
                u,
                nu,
                fit_undefined,
                ..
            } = propagated;
            if !result.has_uncertainty {
                exact.insert(result.symbol.as_str(), value);
            }
            let nu = if result.has_uncertainty {
                nu
            } else {
                uncertainty::nu_of(value, f64::INFINITY)
            };
            computed[i] = Some(DerivedComputation {
                symbol: result.symbol.clone(),
                name: result.name.clone(),
                unit: result.unit.clone(),
                has_uncertainty: result.has_uncertainty,
                formula: result.formula.clone(),
                value,
                u,
                u_expanded: expanded(coverage, (u, nu), fit_undefined, &result.symbol, warnings),
                nu,
            });
        }
    }
    warnings.extend(notes.into_iter().flatten());
    let compiled: CompiledResults = trees
        .into_iter()
        .zip(&computed)
        .zip(results)
        .filter_map(|((tree, done), r)| Some((r.symbol.clone(), tree.filter(|_| done.is_some())?)))
        .collect();
    let derived = computed.into_iter().flatten().collect();
    Ok((derived, compiled))
}

fn compile_results(
    results: &[PracticeResult],
    scope: &[String],
    warnings: &mut Vec<String>,
) -> Vec<Option<Node>> {
    results
        .iter()
        .map(|result| match compile_formula(&result.formula, scope) {
            Ok(tree) => Some(tree),
            Err(e) => {
                warnings.push(skipped("el mensurando", &result.symbol, &e));
                None
            }
        })
        .collect()
}

fn result_uses(results: &[PracticeResult], trees: &[Option<Node>]) -> Vec<Vec<usize>> {
    let index: HashMap<&str, usize> = results
        .iter()
        .enumerate()
        .map(|(i, r)| (r.symbol.as_str(), i))
        .collect();
    trees
        .iter()
        .enumerate()
        .map(|(i, tree)| {
            let Some(tree) = tree else {
                return vec![i];
            };
            tree.iter_variable_identifiers()
                .filter(|v| !CONSTANTS.iter().any(|(name, _)| name == v))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .filter_map(|v| index.get(v).copied())
                .collect()
        })
        .collect()
}

fn result_note(result: &PracticeResult, propagated: &Propagated) -> Option<String> {
    let Propagated { value, u, kink, .. } = *propagated;
    let PracticeResult {
        name,
        symbol,
        formula,
        has_uncertainty,
        ..
    } = result;
    if !value.is_finite() {
        Some(format!(
            "El mensurando \"{name}\" ({symbol} = {formula}) no dio un valor finito; revisa la formula y las lecturas (p. ej. division por cero)."
        ))
    } else if *has_uncertainty && !u.is_finite() {
        Some(format!(
            "La incertidumbre del mensurando \"{name}\" ({symbol} = {formula}) no se puede calcular con estos valores: la fórmula no es derivable ahí (p. ej. una raíz en 0)."
        ))
    } else if *has_uncertainty && kink && u > 0.0 {
        Some(format!(
            "El mensurando \"{name}\" ({symbol} = {formula}) cae justo en un quiebre de la fórmula (un valor absoluto en 0 o un mínimo/máximo empatado): la incertidumbre se calculó con una sola de las ramas (la de mayor incertidumbre), así que puede no ser exacta."
        ))
    } else {
        None
    }
}

#[cfg(test)]
pub async fn analyze(
    pool: &sqlx::SqlitePool,
    practice_id: &str,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    let definition = crate::practices::definition(pool, practice_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("la practica no existe"))?;
    let definition: crate::practices::PracticeDefinition =
        serde_json::from_str(&serde_json::to_string(&definition)?)?;
    analyze_definition(pool, &definition, measurements).await
}

pub async fn analyze_definition(
    pool: &sqlx::SqlitePool,
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    Ok(analyze_with_scales(pool, definition, measurements).await?.0)
}

pub(super) async fn analyze_with_scales(
    pool: &sqlx::SqlitePool,
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> anyhow::Result<(FormAnalysis, HashMap<String, InstrumentScale>)> {
    let by_id: HashMap<&str, &PracticeQuantity> = definition
        .quantities
        .iter()
        .map(|q| (q.id.as_str(), q))
        .collect();
    let mut seen = std::collections::HashSet::new();
    for measurement in measurements {
        let Some(quantity) = by_id.get(measurement.quantity_id.as_str()) else {
            anyhow::bail!("una de las mediciones no corresponde a una magnitud de esta practica");
        };
        if !seen.insert(measurement.quantity_id.as_str()) {
            anyhow::bail!(
                "\"{}\" ({}) viene más de una vez en la entrega",
                quantity.name,
                quantity.symbol
            );
        }
        check_measurement(definition, quantity, measurement)?;
    }
    let scales = load_scales(pool, measurements).await?;
    check_scales(measurements, &scales)?;
    let mut analysis = if definition.parts.is_empty() {
        run_kind(definition, &scales, measurements)?
    } else {
        analyze_parts(definition, &scales, measurements)?
    };
    set_compatibilities(definition, &mut analysis);
    Ok((analysis, scales))
}

type Compatibilities = std::collections::BTreeMap<String, crate::uncertainty::Compatibility>;

fn set_compatibilities(
    definition: &crate::practices::PracticeDefinition,
    analysis: &mut FormAnalysis,
) {
    let comparisons = definition.comparisons();
    let alpha = definition.alpha();
    let test = |measured: &[&QuantityComputation], d: &DerivedComputation| {
        let comparison = comparisons.get(&d.symbol).filter(|c| c.convertible)?;
        let m = &measured
            .iter()
            .rev()
            .find(|q| q.symbol == comparison.with)?
            .result;
        let tails = definition
            .results
            .iter()
            .find(|r| r.symbol == d.symbol)
            .map_or("dos", |r| r.tails.as_str());
        let measured_u = definition
            .quantities
            .iter()
            .find(|q| q.symbol == comparison.with)
            .is_none_or(|q| q.has_uncertainty);
        let (u_m, nu_m) = if measured_u {
            (m.u_c * comparison.factor.abs(), m.nu)
        } else {
            (0.0, f64::INFINITY)
        };
        let (u_t, nu_t) = if d.has_uncertainty {
            (d.u, d.nu)
        } else {
            (0.0, f64::INFINITY)
        };
        crate::uncertainty::compatibility(
            m.mean * comparison.factor - d.value,
            u_m,
            nu_m,
            u_t,
            nu_t,
            tails,
            alpha,
        )
        .map(|c| crate::uncertainty::Compatibility {
            with: comparison.with.clone(),
            ..c
        })
    };
    let section = |a: &FormAnalysis,
                   measured: Vec<&QuantityComputation>,
                   theoretical: Vec<&DerivedComputation>| {
        let mut out = Compatibilities::new();
        if a.regression.is_some() {
            return out;
        }
        for d in theoretical {
            out.extend(test(&measured, d).map(|c| (d.symbol.clone(), c)));
        }
        if !a.scatters.is_empty() {
            return out;
        }
        for (k, det) in a.determinations.iter().enumerate() {
            let measured: Vec<&QuantityComputation> =
                measured.iter().copied().chain(&det.quantities).collect();
            for d in &det.derived {
                out.extend(test(&measured, d).map(|c| (format!("{}#{}", d.symbol, k + 1), c)));
            }
        }
        out
    };
    let top_quantities: Vec<&str> = analysis
        .quantities
        .iter()
        .map(|q| q.symbol.as_str())
        .collect();
    let top_derived: Vec<&str> = analysis.derived.iter().map(|d| d.symbol.as_str()).collect();
    let shown_above = |d: &&DerivedComputation| {
        top_derived.contains(&d.symbol.as_str())
            && comparisons
                .get(&d.symbol)
                .is_some_and(|c| top_quantities.contains(&c.with.as_str()))
    };
    let parts: Vec<Compatibilities> = analysis
        .parts
        .iter()
        .map(|p| {
            let a = &p.analysis;
            let shared = |symbol: &String| {
                top_quantities.contains(&symbol.as_str()) || top_derived.contains(&symbol.as_str())
            };
            let has_shared = a.quantities.iter().any(|q| shared(&q.symbol))
                || a.derived.iter().any(|d| shared(&d.symbol));
            let (measured, theoretical): (Vec<_>, Vec<_>) = if has_shared {
                (a.quantities.iter().collect(), a.derived.iter().collect())
            } else {
                (
                    analysis.quantities.iter().chain(&a.quantities).collect(),
                    analysis.derived.iter().chain(&a.derived).collect(),
                )
            };
            let theoretical = theoretical
                .into_iter()
                .filter(|d| !shown_above(d))
                .collect();
            section(a, measured, theoretical)
        })
        .collect();
    let top = section(
        analysis,
        analysis.quantities.iter().collect(),
        analysis.derived.iter().collect(),
    );
    analysis.compatibility = top;
    for (part, map) in analysis.parts.iter_mut().zip(parts) {
        part.analysis.compatibility = map;
    }
}

fn check_measurement(
    definition: &crate::practices::PracticeDefinition,
    quantity: &PracticeQuantity,
    measurement: &MeasurementInput,
) -> anyhow::Result<()> {
    let determinations = quantity
        .per_determination
        .then(|| definition.quantity_determinations(&quantity.symbol))
        .flatten();
    if measurement.operator_replicas.is_some() && determinations.is_none() {
        anyhow::bail!(
            "\"{}\" ({}) no se carga por determinación: va como un único grupo de lecturas",
            quantity.name,
            quantity.symbol
        );
    }
    check_instruments(quantity, measurement)?;
    if let Some(d) = determinations {
        check_determinations(definition, quantity, measurement, d)?;
    }
    if let Some(n) = quantity.slot_count {
        check_slots(quantity, measurement, n)?;
    }
    Ok(())
}

fn check_instruments(
    quantity: &PracticeQuantity,
    measurement: &MeasurementInput,
) -> anyhow::Result<()> {
    if measurement.operator_instruments.is_some()
        && (!quantity.per_determination || quantity.is_given)
    {
        anyhow::bail!(
            "\"{}\" ({}) no lleva un instrumento por determinación",
            quantity.name,
            quantity.symbol
        );
    }
    let instruments = measurement
        .operator_instruments
        .as_ref()
        .map_or(0, Vec::len);
    if instruments > measurement.operator_replicas.as_ref().map_or(0, Vec::len) {
        anyhow::bail!(
            "\"{}\" ({}) trae instrumentos para más determinaciones que lecturas",
            quantity.name,
            quantity.symbol
        );
    }
    Ok(())
}

fn check_determinations(
    definition: &crate::practices::PracticeDefinition,
    quantity: &PracticeQuantity,
    measurement: &MeasurementInput,
    d: &crate::practices::Determinations,
) -> anyhow::Result<()> {
    if !measurement.values.is_empty() || measurement.point_replicas.is_some() {
        anyhow::bail!(
            "\"{}\" ({}) se carga en cada determinación ({} 1, {} 2…), no como un único valor",
            quantity.name,
            quantity.symbol,
            d.label.trim(),
            d.label.trim()
        );
    }
    let groups = measurement.operator_replicas.as_ref().map_or(0, Vec::len);
    if groups > d.count as usize {
        let place = definition
            .part_of_quantity(&quantity.symbol)
            .map_or("la práctica".to_string(), |p| {
                format!("la parte \"{}\"", p.title)
            });
        anyhow::bail!(
            "\"{}\" ({}) trae lecturas para {groups} determinaciones, pero {place} tiene {}",
            quantity.name,
            quantity.symbol,
            d.count
        );
    }
    Ok(())
}

fn check_slots(
    quantity: &PracticeQuantity,
    measurement: &MeasurementInput,
    n: i64,
) -> anyhow::Result<()> {
    let nested = [&measurement.point_replicas, &measurement.operator_replicas];
    let all = measurement
        .values
        .iter()
        .chain(nested.into_iter().flatten().flatten().flatten());
    for &v in all {
        if v.fract() != 0.0 || !(1.0..=n as f64).contains(&v) {
            anyhow::bail!(
                "\"{}\" ({}) tiene que ser una de las ranuras, un entero de 1 a {n} (se cargó {v})",
                quantity.name,
                quantity.symbol
            );
        }
    }
    Ok(())
}

fn check_scales(
    measurements: &[MeasurementInput],
    scales: &HashMap<String, InstrumentScale>,
) -> anyhow::Result<()> {
    for (instrument_id, scale_id) in measurements.iter().flat_map(|m| m.all_instruments()) {
        if let (Some(instrument_id), Some(scale)) =
            (instrument_id, scale_id.and_then(|s| scales.get(s)))
        {
            if scale.instrument_id != instrument_id {
                anyhow::bail!("la escala elegida no pertenece al instrumento seleccionado");
            }
        }
    }
    Ok(())
}

fn analyze_parts(
    definition: &crate::practices::PracticeDefinition,
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    let shared = definition.shared_view();
    let mut analysis = run_kind(&shared, scales, &measurements_of(&shared, measurements))?;
    let shared_symbols: Vec<&str> = shared
        .quantities
        .iter()
        .map(|q| q.symbol.as_str())
        .collect();
    let shared_results: Vec<&str> = shared.results.iter().map(|r| r.symbol.as_str()).collect();
    for part in definition
        .parts
        .iter()
        .filter(|p| definition.part_has_content(p))
    {
        let view = definition.part_view(part);
        let mut part_analysis = match run_kind(&view, scales, &measurements_of(&view, measurements))
        {
            Ok(part_analysis) => part_analysis,
            Err(e) => {
                analysis.warnings.push(format!(
                    "No se pudo calcular la parte \"{}\": {e}. Revisá su configuración en la práctica.",
                    part.title
                ));
                continue;
            }
        };
        let coverage = view.coverage();
        if coverage == shared.coverage() {
            part_analysis
                .quantities
                .retain(|q| !shared_symbols.contains(&q.symbol.as_str()));
        } else {
            let missing: Vec<QuantityComputation> = analysis
                .quantities
                .iter()
                .filter(|s| {
                    !part_analysis
                        .quantities
                        .iter()
                        .any(|q| q.symbol == s.symbol)
                })
                .map(|s| {
                    let mut q = s.clone();
                    q.result.u_expanded = expanded_quietly(coverage, q.result.u_c, q.result.nu);
                    q
                })
                .collect();
            part_analysis.quantities.splice(0..0, missing);
        }
        part_analysis
            .point_appreciations
            .retain(|s, _| !shared_symbols.contains(&s.as_str()));
        part_analysis
            .derived
            .retain(|d| !shared_results.contains(&d.symbol.as_str()));
        if coverage != shared.coverage() {
            let derived: Vec<DerivedComputation> = analysis
                .derived
                .iter()
                .map(|d| DerivedComputation {
                    u_expanded: expanded_quietly(coverage, d.u, d.nu),
                    ..d.clone()
                })
                .collect();
            part_analysis.derived.splice(0..0, derived);
        }
        part_analysis
            .warnings
            .retain(|w| !analysis.warnings.contains(w));
        analysis.parts.push(PartAnalysis {
            part_id: part.id.clone(),
            title: part.title.clone(),
            analysis_kind: definition.part_kind(part).to_string(),
            analysis: part_analysis,
        });
    }
    Ok(analysis)
}

fn run_kind(
    definition: &crate::practices::PracticeDefinition,
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    let mut analysis = run_kind_raw(definition, scales, measurements)?;
    let mut seen = std::collections::HashSet::new();
    analysis.warnings.retain(|w| seen.insert(w.clone()));
    Ok(analysis)
}

fn point_appreciations(
    per_point: &[&PracticeQuantity],
    used: impl Fn(&str) -> bool,
    by_quantity: &HashMap<&str, &MeasurementInput>,
    scales: &HashMap<String, InstrumentScale>,
) -> std::collections::BTreeMap<String, super::Appreciation> {
    per_point
        .iter()
        .filter(|q| used(&q.symbol))
        .filter_map(|q| {
            let m = by_quantity
                .get(q.id.as_str())
                .filter(|m| m.point_replica_matrix().iter().any(|r| !r.is_empty()))?;
            let value = m.appreciation_for(None)?;
            let scale = scales.get(m.scale_id.as_deref()?)?;
            (scale.b_model == "apreciacion").then(|| {
                (
                    q.symbol.clone(),
                    super::Appreciation {
                        value,
                        unit: scale.unit.clone(),
                    },
                )
            })
        })
        .collect()
}

fn measurements_of(
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> Vec<MeasurementInput> {
    measurements
        .iter()
        .filter(|m| definition.quantities.iter().any(|q| q.id == m.quantity_id))
        .cloned()
        .collect()
}

fn run_kind_raw(
    definition: &crate::practices::PracticeDefinition,
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    match definition.analysis_kind.as_deref() {
        Some("regresion_lineal") => run_regresion(definition, scales, measurements),
        Some("curva") => run_curva(definition, scales, measurements),
        _ => compute(
            &definition.quantities,
            &definition.results,
            scales,
            measurements,
            definition.determinations.as_ref(),
            definition.coverage(),
        ),
    }
}

fn run_regresion(
    definition: &crate::practices::PracticeDefinition,
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    let (Some(x_formula), Some(y_formula)) = (
        definition.x_formula.as_deref(),
        definition.y_formula.as_deref(),
    ) else {
        anyhow::bail!(
            "la practica es de regresion pero no tiene definidas las formulas de los ejes"
        );
    };
    compute_regresion_weighted(
        &definition.quantities,
        &definition.intermediates,
        &definition.results,
        &definition.point_results,
        &definition.aggregates,
        scales,
        x_formula,
        y_formula,
        measurements,
        definition.coverage(),
        definition.regression.as_ref().is_some_and(|r| r.weighted),
        definition.alpha(),
    )
}

fn run_curva(
    definition: &crate::practices::PracticeDefinition,
    scales: &HashMap<String, InstrumentScale>,
    measurements: &[MeasurementInput],
) -> anyhow::Result<FormAnalysis> {
    if definition.curves.is_empty() {
        anyhow::bail!("la practica es de curva pero no tiene curvas definidas");
    }
    let curves: Vec<CurveSpec> = definition
        .curves
        .iter()
        .map(|c| CurveSpec {
            x_formula: &c.x_formula,
            y_formula: &c.y_formula,
            x_log: c.x_log,
        })
        .collect();
    let (mut analysis, contexts) = compute_curva(
        &definition.quantities,
        &definition.intermediates,
        &curves,
        measurements,
        definition.coverage(),
    )?;
    let coverage = definition.coverage();
    let scalar_qtys: Vec<&PracticeQuantity> = definition
        .quantities
        .iter()
        .filter(|q| !q.measured_per_point())
        .collect();
    let mut symbols: Vec<String> = scalar_qtys.iter().map(|q| q.symbol.clone()).collect();
    let by_quantity: HashMap<&str, &MeasurementInput> = measurements
        .iter()
        .map(|m| (m.quantity_id.as_str(), m))
        .collect();
    let mut means = HashMap::new();
    let mut us = Us::new();
    analysis.quantities = compute_quantities(
        &scalar_qtys,
        &by_quantity,
        scales,
        None,
        coverage,
        &mut means,
        &mut us,
        &mut analysis.warnings,
    )?;
    let (compiled_intermediates, _) = compile_intermediates(
        definition
            .quantities
            .iter()
            .map(|q| q.symbol.clone())
            .collect(),
        &definition.intermediates,
    )?;
    let used: std::collections::HashSet<&str> = compiled_intermediates
        .iter()
        .flat_map(|(_, tree)| tree.iter_variable_identifiers())
        .collect();
    let per_point: Vec<&PracticeQuantity> = definition
        .quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .collect();
    let point_us = used_point_us(
        &per_point,
        |s| used.contains(s),
        &by_quantity,
        scales,
        &mut analysis.warnings,
    );
    analysis.point_appreciations =
        point_appreciations(&per_point, |s| used.contains(s), &by_quantity, scales);
    let formulas: HashMap<&str, &Node> = compiled_intermediates
        .iter()
        .map(|(it, tree)| (it.symbol.as_str(), tree))
        .collect();
    let run = RunCtx::new(
        PointInputs::new(&definition.quantities, measurements),
        &definition.quantities,
        &compiled_intermediates,
        &formulas,
        &point_us,
        &us,
        coverage,
    );
    (analysis.intermediates, _) =
        intermediate_uncertainties(&run, &contexts, &mut analysis.warnings);
    let per_point_syms: Vec<String> = per_point_quantity_symbols(&definition.quantities)
        .map(String::from)
        .chain(definition.intermediates.iter().map(|it| it.symbol.clone()))
        .collect();
    for s in &per_point_syms {
        add_curve_maximum(
            s,
            &per_point_syms,
            &contexts,
            &mut means,
            &mut us,
            &mut symbols,
        );
    }
    analysis.derived = derive_results(
        &definition.results,
        &symbols,
        &means,
        &us,
        &[],
        coverage,
        &mut analysis.warnings,
    )?
    .0;
    Ok(analysis)
}

fn add_curve_maximum(
    s: &str,
    per_point_syms: &[String],
    contexts: &[PointContext],
    means: &mut HashMap<String, f64>,
    us: &mut Us,
    symbols: &mut Vec<String>,
) {
    let mut best: Option<(usize, f64)> = None;
    for (i, ctx) in contexts.iter().enumerate() {
        if let Some(&v) = ctx.get(s) {
            if v.is_finite() && best.is_none_or(|(_, bv)| v > bv) {
                best = Some((i, v));
            }
        }
    }
    let Some((idx, max_value)) = best else {
        return;
    };
    let mut put = |symbol: String, value: f64| {
        means.insert(symbol.clone(), value);
        us.insert(symbol.clone(), NO_U);
        symbols.push(symbol);
    };
    put(format!("{s}_max"), max_value);
    for t in per_point_syms.iter().filter(|t| *t != s) {
        if let Some(&tv) = contexts[idx].get(t) {
            put(format!("{t}_at_{s}_max"), tv);
        }
    }
}

async fn load_scales(
    pool: &sqlx::SqlitePool,
    measurements: &[MeasurementInput],
) -> anyhow::Result<HashMap<String, InstrumentScale>> {
    let mut scales = HashMap::new();
    for scale_id in measurements
        .iter()
        .flat_map(|m| m.all_instruments())
        .filter_map(|(_, s)| s)
    {
        if scales.contains_key(scale_id) {
            continue;
        }
        let scale = crate::instruments::find_scale(pool, scale_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("la escala seleccionada no existe"))?;
        scales.insert(scale_id.to_string(), scale);
    }
    Ok(scales)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nan_nu_at_the_mean_x_leaves_the_slope_total_defined() {
        let points = [(1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
        let nus = analysis::weighted_fit_nus(&points, &[1.0, 1.0, 1.0], &[5.0, f64::NAN, 5.0]);
        assert!(
            !nus.0.is_nan() && nus.1.is_nan() && nus.2.is_nan(),
            "{nus:?}"
        );
        let fit = analysis::linear_regression("x", "y", &points).unwrap();
        let load = Load {
            symbol: "c",
            u: 0.1,
            nu: f64::INFINITY,
            slope: 1.0,
            intercept: 1.0,
        };
        let (_, totals) = line_factors(&fit, nus, &[load]);
        assert!(!totals.nu_slope.unwrap().is_nan(), "{:?}", totals.nu_slope);
        assert!(totals.nu_intercept.unwrap().is_nan());
    }

    #[test]
    fn each_total_is_undefined_only_by_its_own_nus() {
        let (inf, nan) = (f64::INFINITY, f64::NAN);
        assert_eq!(undefined_nus((inf, 3.0, inf)), (false, false));
        assert_eq!(undefined_nus((inf, nan, inf)), (false, true));
        assert_eq!(undefined_nus((inf, inf, nan)), (false, true));
        assert_eq!(undefined_nus((nan, inf, inf)), (true, false));
        assert_eq!(undefined_nus((nan, nan, nan)), (true, true));
    }

    #[test]
    fn a_failed_weighted_fit_says_disparate_only_when_the_weights_underflow() {
        assert_eq!(
            weighted_fit_failure(&[1.0, 1e-200]),
            "No se pudo hacer el ajuste ponderado: las incertidumbres de y son demasiado dispares. Se muestra el ajuste común."
        );
        assert_eq!(
            weighted_fit_failure(&[1.0, 2.0]),
            "No se pudo hacer el ajuste ponderado: no se pudo calcular el ajuste ponderado con esos pesos. Se muestra el ajuste común."
        );
    }

    #[test]
    fn an_overflowing_chi_squared_still_warns() {
        assert_eq!(
            chi_squared_warning(f64::INFINITY, 2, 5.0).as_deref(),
            Some("Los puntos se apartan de la recta más de lo que explican sus incertidumbres (χ² = ∞, ν = 2).")
        );
        let shown = |chi: f64| {
            let w = chi_squared_warning(chi, 2, 5.0).unwrap();
            w[w.find("χ² = ").unwrap() + "χ² = ".len()..w.find(", ν").unwrap()].to_string()
        };
        assert_eq!(shown(12.34567), "12,35");
        assert_eq!(shown(123.4567), "123,5");
        assert_eq!(shown(6543.21), "6543");
        assert_eq!(shown(1.234567e7), "1,235e7");
    }

    #[test]
    fn a_source_whose_factors_disagree_on_nu_is_undefined() {
        let tree = compile_formula("a + b", &["a".to_string(), "b".to_string()]).unwrap();
        let leaf = |_: &str| (1.0, 0.1, f64::INFINITY);
        let factor = |s: &'static str, nu: f64| Factor {
            loads: vec![(s, 0.1)],
            nu,
            source: "c",
        };
        let same = propagate(
            &tree,
            &HashMap::new(),
            &leaf,
            &[factor("a", 3.0), factor("b", 3.0)],
        );
        assert!((same.nu - 3.0).abs() < 1e-9, "{}", same.nu);
        let mixed = propagate(
            &tree,
            &HashMap::new(),
            &leaf,
            &[factor("a", 3.0), factor("b", 5.0)],
        );
        assert!(mixed.u.is_finite() && mixed.nu.is_nan(), "{}", mixed.nu);
    }
}
