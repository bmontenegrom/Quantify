use super::{
    chosen_institute, current_user, ensure_sees_practice, ensure_submission_access,
    require_manager, require_practice_editor, require_practice_viewer, require_staff, Health,
    SharedState,
};
use crate::{
    computation, db,
    error::AppError,
    practices::{
        self, AggregateInput, CurveInput, IntermediateInput, PointResultInput, QuantityInput,
        ResultInput,
    },
};
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    Json,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub(super) struct SetAnalysisKindBody {
    analysis_kind: String,
}

async fn ensure_practice(state: &SharedState, practice_id: &str) -> Result<(), AppError> {
    practices::practice(&state.pool, practice_id)
        .await?
        .map(|_| ())
        .ok_or_else(|| AppError::not_found("practica no encontrada"))
}

type PracticeMutex = std::sync::Arc<tokio::sync::Mutex<()>>;

static PRACTICE_LOCKS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, PracticeMutex>>,
> = std::sync::LazyLock::new(Default::default);

fn practice_locks(
) -> std::sync::MutexGuard<'static, std::collections::HashMap<String, PracticeMutex>> {
    PRACTICE_LOCKS.lock().unwrap_or_else(|e| e.into_inner())
}

struct PracticeLock {
    practice_id: String,
    mutex: Option<PracticeMutex>,
}

impl PracticeLock {
    fn new(practice_id: &str) -> Self {
        let mutex = practice_locks()
            .entry(practice_id.to_string())
            .or_default()
            .clone();
        Self {
            practice_id: practice_id.to_string(),
            mutex: Some(mutex),
        }
    }

    fn mutex(&self) -> &tokio::sync::Mutex<()> {
        self.mutex.as_ref().expect("el mutex vive hasta el drop")
    }
}

impl Drop for PracticeLock {
    fn drop(&mut self) {
        let mut locks = practice_locks();
        drop(self.mutex.take());
        if locks
            .get(&self.practice_id)
            .is_some_and(|mutex| std::sync::Arc::strong_count(mutex) == 1)
        {
            locks.remove(&self.practice_id);
        }
    }
}

pub(super) async fn serialize_practice_edits(
    State(state): State<SharedState>,
    params: axum::extract::RawPathParams,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::{extract::FromRequest, response::IntoResponse};
    let Some(practice_id) = params
        .iter()
        .find(|(key, _)| *key == "id")
        .map(|(_, value)| value.to_string())
    else {
        return AppError::from(anyhow::anyhow!(
            "ruta de edición sin {{id}}: {}",
            request.uri().path()
        ))
        .into_response();
    };
    let (parts, body) = request.into_parts();
    if let Err(error) = require_practice_editor(&state, &parts.headers, &practice_id).await {
        return error.into_response();
    }
    let mut buffered = axum::extract::Request::new(body);
    *buffered.extensions_mut() = parts.extensions.clone();
    let body = match axum::body::Bytes::from_request(buffered, &()).await {
        Ok(body) => body,
        Err(rejection) if rejection.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE => {
            return AppError::payload_too_large("el pedido es demasiado grande").into_response();
        }
        Err(_) => return AppError::bad_request("no se pudo leer el pedido").into_response(),
    };
    let request = axum::extract::Request::from_parts(parts, axum::body::Body::from(body));
    let lock = PracticeLock::new(&practice_id);
    let _guard = lock.mutex().lock().await;
    next.run(request).await
}

async fn load_definition(
    state: &SharedState,
    practice_id: &str,
) -> Result<practices::PracticeDefinition, AppError> {
    practices::definition(&state.pool, practice_id)
        .await?
        .ok_or_else(|| AppError::not_found("practica no encontrada"))
}

use practices::ANALYSIS_KINDS;

fn validate_practice_name(name: &str) -> Result<(), AppError> {
    if name.trim().is_empty() {
        return Err(AppError::bad_request("La practica necesita un nombre."));
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct InstituteTarget {
    #[serde(default)]
    institute_id: Option<String>,
}

async fn target_institute(
    state: &SharedState,
    user: &db::AuthUser,
    target: InstituteTarget,
) -> Result<String, AppError> {
    let allowed = db::practice_institutes(&state.pool, user).await?;
    chosen_institute(state, target.institute_id, allowed).await
}

pub(super) async fn create_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Query(target): Query<InstituteTarget>,
    Json(input): Json<practices::NewPracticeInput>,
) -> Result<Json<db::Practice>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let institute = target_institute(&state, &user, target).await?;
    validate_practice_name(&input.name)?;
    if !ANALYSIS_KINDS.contains(&input.analysis_kind.trim()) {
        return Err(AppError::bad_request(
            "analysis_kind debe ser estadistico, regresion_lineal o curva",
        ));
    }
    Ok(Json(
        practices::create_practice(&state.pool, &input, &user.id, &institute).await?,
    ))
}

pub(super) async fn update_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<practices::PracticeInfoInput>,
) -> Result<Json<db::Practice>, AppError> {
    require_manager(&state, &headers).await?;
    validate_practice_name(&input.name)?;
    practices::update_practice(&state.pool, &id, &input)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("practica no encontrada"))
}

#[derive(Debug, Deserialize)]
pub(super) struct DuplicateBody {
    #[serde(default)]
    name: Option<String>,
}

pub(super) async fn duplicate_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<DuplicateBody>,
) -> Result<Json<db::Practice>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let source = practices::practice(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("practica no encontrada"))?;
    let name = body
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("Copia de {}", source.name));
    let copy = practices::duplicate_practice(&state.pool, &id, &name, &user.id)
        .await?
        .ok_or_else(|| AppError::not_found("practica no encontrada"))?;
    let (pool, dir, copy_id) = (
        state.pool.clone(),
        state.upload_dir.clone(),
        copy.id.clone(),
    );
    let copied = crate::files::detached(async move {
        crate::files::copy_owned(&pool, &dir, &id, &copy_id, &user.id).await
    })
    .await
    .and_then(|copied| copied);
    if let Err(err) = copied {
        tracing::warn!(error = ?err, practice = copy.id, "no se pudieron copiar las guías");
    }
    Ok(Json(copy))
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ExportQuery {
    #[serde(default)]
    version: practices::ExportSource,
}

pub(super) async fn export_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Result<Json<practices::PracticeTemplate>, AppError> {
    require_practice_viewer(&state, &headers, &id).await?;
    if let Some(template) = practices::export_template(&state.pool, &id, query.version).await? {
        return Ok(Json(template));
    }
    Err(match query.version {
        practices::ExportSource::Publicada
            if practices::practice(&state.pool, &id).await?.is_some() =>
        {
            AppError::not_found("La práctica no tiene una versión publicada.")
        }
        _ => AppError::not_found("practica no encontrada"),
    })
}

pub(super) async fn import_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Query(target): Query<InstituteTarget>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<db::Practice>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let institute = target_institute(&state, &user, target).await?;
    let not_a_template =
        || AppError::bad_request("El archivo no es una práctica exportada de Quantify.");
    let version = body
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(not_a_template)?;
    if version != u64::from(practices::TEMPLATE_VERSION) {
        return Err(AppError::bad_request(practices::version_error(version)));
    }
    let template: practices::PracticeTemplate = serde_json::from_value(body).map_err(|_| {
        AppError::bad_request(
            "El archivo es una práctica exportada, pero tiene un dato con un formato inválido.",
        )
    })?;
    practices::check_template(&template).map_err(AppError::bad_request)?;
    validate_template_items(&template)?;
    Ok(Json(
        practices::import_template_in(&state.pool, &template, &user.id, Some(&institute)).await?,
    ))
}

#[derive(Debug, Serialize)]
pub(super) struct LibraryEntry {
    key: &'static str,
    name: String,
    description: String,
    analysis_kind: Option<String>,
}

pub(super) async fn list_library(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<LibraryEntry>>, AppError> {
    require_staff(&state, &headers).await?;
    let mut entries = Vec::new();
    for (key, _) in practices::LIBRARY {
        let Some(template) = practices::library_template(key) else {
            continue;
        };
        let t = template?;
        entries.push(LibraryEntry {
            key,
            name: t.name,
            description: t.description,
            analysis_kind: t.analysis_kind,
        });
    }
    Ok(Json(entries))
}

pub(super) async fn create_from_library(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(key): Path<String>,
    Query(target): Query<InstituteTarget>,
) -> Result<Json<db::Practice>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let institute = target_institute(&state, &user, target).await?;
    let mut template = practices::library_template(&key)
        .ok_or_else(|| AppError::not_found("plantilla no encontrada"))??;
    practices::check_template(&template).map_err(AppError::bad_request)?;
    validate_template_items(&template)?;
    template.name = format!("{} (desde plantilla)", template.name);
    Ok(Json(
        practices::import_template_in(&state.pool, &template, &user.id, Some(&institute)).await?,
    ))
}

fn validate_template_items(t: &practices::PracticeTemplate) -> Result<(), AppError> {
    for row in t.symbol_rows() {
        validate_symbol_format(row.symbol)?;
        validate_symbol_not_reserved(row.symbol)?;
        validate_display_symbol(row.display)?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub(super) struct StatusBody {
    status: String,
}

fn publish_problems(def: &practices::PracticeDefinition) -> Vec<String> {
    draft_problems(def).into_iter().map(|p| p.message).collect()
}

#[derive(Debug, Serialize)]
pub(super) struct Problem {
    message: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    warning: bool,
}

fn unit_warnings(def: &practices::PracticeDefinition) -> Vec<Problem> {
    let quantities = def
        .quantities
        .iter()
        .map(|q| ("la magnitud", &q.symbol, &q.unit, "quantity", &q.id));
    let results = def
        .results
        .iter()
        .filter(|r| r.is_final || !r.compare_with.is_empty())
        .map(|r| ("el mensurando", &r.symbol, &r.unit, "result", &r.id));
    quantities
        .chain(results)
        .filter(|(_, _, unit, _, _)| !crate::units::known(unit))
        .map(|(what, symbol, unit, kind, id)| Problem {
            message: format!(
                "{what} {symbol}: la unidad \"{}\" no se reconoce, así que no se ofrecen \
                 otras unidades ni se convierte.",
                unit.trim()
            ),
            kind,
            id: Some(id.clone()),
            warning: true,
        })
        .collect()
}

fn dimension_warnings(def: &practices::PracticeDefinition) -> Vec<Problem> {
    use crate::dimensions::{divide, infer, of_unit, text, Dim, Inference};
    use std::collections::HashMap;
    let elements: Vec<(&str, &str, &str, &str, &'static str, &String)> = def
        .results
        .iter()
        .map(|r| {
            (
                "el mensurando",
                r.symbol.as_str(),
                r.unit.as_str(),
                r.formula.as_str(),
                "result",
                &r.id,
            )
        })
        .chain(def.intermediates.iter().map(|i| {
            (
                "la intermedia",
                i.symbol.as_str(),
                i.unit.as_str(),
                i.formula.as_str(),
                "intermediate",
                &i.id,
            )
        }))
        .chain(def.point_results.iter().map(|p| {
            (
                "la derivada por punto",
                p.symbol.as_str(),
                p.unit.as_str(),
                p.formula.as_str(),
                "pointResult",
                &p.id,
            )
        }))
        .chain(def.aggregates.iter().map(|g| {
            (
                "el agregado",
                g.symbol.as_str(),
                g.unit.as_str(),
                g.formula.as_str(),
                "aggregate",
                &g.id,
            )
        }))
        .collect();
    let declared: HashMap<&str, Dim> = def
        .quantities
        .iter()
        .map(|q| (q.symbol.as_str(), q.unit.as_str()))
        .chain(elements.iter().map(|e| (e.1, e.2)))
        .map(|(symbol, unit)| (symbol, of_unit(unit)))
        .collect();
    let base = |name: &str| -> Dim {
        if let Some(dim) = declared.get(name) {
            return *dim;
        }
        let suffixed = ENDPOINT_SUFFIXES
            .iter()
            .chain(&["_medio", "_max"])
            .find_map(|suffix| name.strip_suffix(suffix))
            .and_then(|s| declared.get(s));
        let at = || {
            name.rmatch_indices("_at_")
                .find_map(|(i, _)| declared.get(&name[..i]))
        };
        suffixed.or_else(at).copied().unwrap_or(Dim::Unknown)
    };
    let kinds = if def.parts.is_empty() {
        vec![def.analysis_kind.clone().unwrap_or_default()]
    } else {
        def.part_kinds()
    };
    let regression = kinds.iter().any(|k| k == "regresion_lineal");
    let curve = kinds.iter().any(|k| k == "curva");
    let checked = |kind: &str| match kind {
        "intermediate" => regression || curve,
        "pointResult" | "aggregate" => regression,
        _ => true,
    };
    let problems = |what: &str, symbol: &str, unit: Option<&str>, inferred: &Inference| {
        let mut messages = Vec::new();
        if let Some((a, b)) = inferred.mixed {
            messages.push(format!(
                "la fórmula suma o resta términos con dimensiones distintas ({} y {}).",
                text(a),
                text(b)
            ));
        }
        if let Some((argument, d)) = &inferred.argument {
            messages.push(format!("{argument} no es adimensional ({}).", text(*d)));
        }
        if let (Some(unit), Dim::Known(got)) = (unit, inferred.dim) {
            if let Dim::Known(want) = of_unit(unit) {
                if got != want {
                    let shown = if unit.trim().is_empty() {
                        "vacía"
                    } else {
                        unit.trim()
                    };
                    messages.push(format!(
                        "la fórmula da {} y la unidad declarada ({shown}) es {}.",
                        text(got),
                        text(want)
                    ));
                }
            }
        }
        messages
            .into_iter()
            .map(|m| format!("{what} {symbol}: {m}"))
            .collect::<Vec<_>>()
    };
    let warning = |message: String, kind: &'static str, id: Option<&String>| Problem {
        message,
        kind,
        id: id.cloned(),
        warning: true,
    };
    let axis = |formula: &Option<String>| {
        formula
            .as_deref()
            .filter(|_| regression)
            .map(|f| infer(f, &base))
    };
    let (x, y) = (axis(&def.x_formula), axis(&def.y_formula));
    let mut warnings: Vec<Problem> = [("lineal (eje x)", &x), ("lineal (eje y)", &y)]
        .into_iter()
        .filter_map(|(symbol, inferred)| inferred.as_ref().map(|i| (symbol, i)))
        .flat_map(|(symbol, inferred)| problems("el ajuste", symbol, None, inferred))
        .map(|m| warning(m, "axes", None))
        .collect();
    for c in def.curves.iter().filter(|_| curve) {
        for (axis, formula) in [("eje x", &c.x_formula), ("eje y", &c.y_formula)] {
            let label = format!("{} vs {} ({axis})", c.y_formula, c.x_formula);
            warnings.extend(
                problems("la curva", &label, None, &infer(formula, &base))
                    .into_iter()
                    .map(|m| warning(m, "curve", Some(&c.id))),
            );
        }
    }
    let dim_of = |a: &Option<Inference>| a.as_ref().map_or(Dim::Unknown, |a| a.dim);
    let (x, y) = (dim_of(&x), dim_of(&y));
    let slope = divide(y, x);
    let lookup = |name: &str| match name {
        "slope" => slope,
        "intercept" => y,
        _ => base(name),
    };
    for &(what, symbol, unit, formula, kind, id) in elements.iter().filter(|e| checked(e.4)) {
        let inferred = infer(formula, &lookup);
        warnings.extend(
            problems(what, symbol, Some(unit), &inferred)
                .into_iter()
                .map(|m| warning(m, kind, Some(id))),
        );
    }
    warnings
}

fn line_correlation_warnings(def: &practices::PracticeDefinition) -> Vec<Problem> {
    use crate::computation::formula_symbols;
    let regression = if def.parts.is_empty() {
        def.analysis_kind.as_deref() == Some("regresion_lineal")
    } else {
        def.part_kinds().iter().any(|k| k == "regresion_lineal")
    };
    if !regression {
        return Vec::new();
    }
    let formulas: std::collections::HashMap<&str, &str> = def
        .intermediates
        .iter()
        .map(|i| (i.symbol.as_str(), i.formula.as_str()))
        .chain(
            def.results
                .iter()
                .filter(|r| r.has_uncertainty)
                .map(|r| (r.symbol.as_str(), r.formula.as_str())),
        )
        .chain(
            def.aggregates
                .iter()
                .filter(|a| a.has_uncertainty)
                .map(|a| (a.symbol.as_str(), a.formula.as_str())),
        )
        .collect();
    let base = |symbol: String| {
        if formulas.contains_key(symbol.as_str()) {
            return symbol;
        }
        ENDPOINT_SUFFIXES
            .iter()
            .find_map(|suffix| symbol.strip_suffix(suffix))
            .map_or(symbol.clone(), str::to_string)
    };
    let reach = |roots: Vec<String>| {
        let (mut stack, mut seen) = (roots, Vec::<String>::new());
        while let Some(symbol) = stack.pop() {
            let symbol = base(symbol);
            if seen.contains(&symbol) {
                continue;
            }
            if let Some(formula) = formulas.get(symbol.as_str()) {
                stack.extend(formula_symbols(formula));
            }
            seen.push(symbol);
        }
        seen
    };
    let axes = [&def.x_formula, &def.y_formula]
        .into_iter()
        .flatten()
        .flat_map(|f| formula_symbols(f))
        .collect();
    let on_axes: Vec<String> = reach(axes)
        .into_iter()
        .filter(|s| {
            def.quantities
                .iter()
                .any(|q| q.symbol == *s && q.measured_per_point())
        })
        .collect();
    let point_results = def.point_results.iter().map(|pr| {
        (
            "la derivada por punto",
            &pr.symbol,
            &pr.formula,
            "pointResult",
            &pr.id,
        )
    });
    let aggregates = def
        .aggregates
        .iter()
        .filter(|a| a.has_uncertainty)
        .map(|a| ("el agregado", &a.symbol, &a.formula, "aggregate", &a.id));
    point_results
        .chain(aggregates)
        .filter_map(|(what, symbol, formula, kind, id)| {
            let leaves = reach(formula_symbols(formula));
            if !leaves.iter().any(|s| s == "slope" || s == "intercept") {
                return None;
            }
            let mut shared: Vec<&str> = on_axes
                .iter()
                .filter(|s| leaves.contains(s))
                .map(String::as_str)
                .collect();
            if shared.is_empty() {
                return None;
            }
            shared.sort_unstable();
            Some(Problem {
                message: format!(
                    "{what} {symbol}: su incertidumbre toma la recta como independiente de las \
                     magnitudes de los ejes que también usa ({}), así que puede no ser exacta \
                     (en general la sobreestima).",
                    shared.join(", ")
                ),
                kind,
                id: Some(id.clone()),
                warning: true,
            })
        })
        .collect()
}

struct ElementProblem {
    check: &'static str,
    element: String,
    message: String,
    kind: &'static str,
    id: Option<String>,
}

fn draft_problems(def: &practices::PracticeDefinition) -> Vec<Problem> {
    let structure = located_structure_problems(def)
        .into_iter()
        .map(|(message, kind)| Problem {
            message,
            kind,
            id: None,
            warning: false,
        });
    let mut seen = Vec::new();
    let elements = element_problems(def)
        .into_iter()
        .filter(|p| {
            let key = (p.check, p.id.clone(), p.element.clone());
            let new = !seen.contains(&key);
            seen.push(key);
            new
        })
        .map(|p| Problem {
            message: format!("{}: {}", p.element, p.message),
            kind: p.kind,
            id: p.id,
            warning: false,
        });
    structure.chain(elements).collect()
}

pub(super) async fn practice_problems(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<Problem>>, AppError> {
    require_practice_viewer(&state, &headers, &id).await?;
    let def = load_definition(&state, &id).await?;
    let mut problems = draft_problems(&def);
    problems.extend(unit_warnings(&def));
    problems.extend(dimension_warnings(&def));
    problems.extend(line_correlation_warnings(&def));
    Ok(Json(problems))
}

fn structure_problems(def: &practices::PracticeDefinition) -> Vec<String> {
    located_structure_problems(def)
        .into_iter()
        .map(|(message, _)| message)
        .collect()
}

fn located_structure_problems(def: &practices::PracticeDefinition) -> Vec<(String, &'static str)> {
    let mut problems = Vec::new();
    if def.quantities.is_empty() {
        problems.push(("no tiene magnitudes de entrada".to_string(), "quantity"));
    }
    if def.parts.is_empty() {
        if def.determinations.is_some() && practices::is_point_based(def.analysis_kind.as_deref()) {
            problems.push((
                "tiene determinaciones pero ya no es estadística".to_string(),
                "layout",
            ));
        }
        problems.extend(kind_problems(def));
        return problems;
    }
    for part in def
        .parts
        .iter()
        .filter(|p| p.determinations.is_some() && def.part_kind(p) != "estadistico")
    {
        problems.push((
            format!(
                "la parte \"{}\" tiene determinaciones pero ya no es estadística",
                part.title
            ),
            "layout",
        ));
    }
    if def.results.is_empty()
        && def.curves.is_empty()
        && def.point_results.is_empty()
        && def.aggregates.is_empty()
    {
        problems.push(("no tiene mensurandos".to_string(), "result"));
    }
    if let Some(series) = def.stray_series() {
        problems.push((
            format!(
                "tiene magnitudes por punto fuera de la parte \"{}\", que es la de la serie",
                series.title
            ),
            "layout",
        ));
    }
    for part in def
        .parts
        .iter()
        .filter(|p| def.part_has_content(p) && def.part_kind(p) != "estadistico")
    {
        problems.extend(
            kind_problems(&def.part_view(part))
                .into_iter()
                .map(|(p, kind)| (format!("la parte \"{}\" {p}", part.title), kind)),
        );
    }
    problems
}

fn kind_problems(def: &practices::PracticeDefinition) -> Vec<(String, &'static str)> {
    let mut problems = Vec::new();
    match def.analysis_kind.as_deref() {
        Some("curva") if def.curves.is_empty() => {
            problems.push(("es de tipo curva y no tiene curvas".to_string(), "curve"));
        }
        Some("regresion_lineal") if def.x_formula.is_none() || def.y_formula.is_none() => {
            problems.push((
                "es de regresion y le faltan las formulas de los ejes".to_string(),
                "axes",
            ));
        }
        Some("curva") => {}
        _ if def.results.is_empty() => {
            problems.push(("no tiene mensurandos".to_string(), "result"));
        }
        _ => {}
    }
    problems
}

pub(super) async fn set_practice_status(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<StatusBody>,
) -> Result<Json<db::Practice>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let status = body.status.trim();
    if status == "publicada" {
        match practices::publish_draft(&state.pool, &id, Some(&user.id), publish_problems).await? {
            practices::DraftPublish::Published => {
                return practices::practice(&state.pool, &id)
                    .await?
                    .map(Json)
                    .ok_or_else(|| AppError::not_found("practica no encontrada"));
            }
            practices::DraftPublish::Rejected(problems) => {
                return Err(AppError::bad_request(format!(
                    "Todavia no se puede publicar: {}.",
                    problems.join("; ")
                )));
            }
            practices::DraftPublish::NotFound => {
                return Err(AppError::not_found("practica no encontrada"));
            }
            practices::DraftPublish::NotDraft => {
                if let Some(version) = practices::current_version(&state.pool, &id).await? {
                    let problems = publish_problems(&version.definition);
                    if !problems.is_empty() {
                        return Err(AppError::bad_request(format!(
                            "No se puede restaurar la versión {}: {}.",
                            version.number,
                            problems.join("; ")
                        )));
                    }
                }
            }
        }
    }
    match practices::set_practice_status(&state.pool, &id, status).await? {
        practices::StatusChange::Done => practices::practice(&state.pool, &id)
            .await?
            .map(Json)
            .ok_or_else(|| AppError::not_found("practica no encontrada")),
        practices::StatusChange::NotFound => Err(AppError::not_found("practica no encontrada")),
        practices::StatusChange::NotAllowed(current) => Err(AppError::bad_request(format!(
            "Una practica {current} no puede pasar a {status}."
        ))),
    }
}

#[derive(Debug, Serialize)]
pub(super) struct PublishedVersion {
    number: i64,
    new_version: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct PublishVersionBody {
    #[serde(default)]
    expected_fingerprint: Option<String>,
}

pub(super) async fn publish_practice_version(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<PublishVersionBody>,
) -> Result<Json<PublishedVersion>, AppError> {
    let user = require_manager(&state, &headers).await?;
    match practices::publish_checked(
        &state.pool,
        &id,
        Some(&user.id),
        body.expected_fingerprint.as_deref(),
        publish_problems,
    )
    .await?
    {
        practices::Publish::Published { number } => Ok(Json(PublishedVersion {
            number,
            new_version: true,
        })),
        practices::Publish::UpdatedCurrent { number } => Ok(Json(PublishedVersion {
            number,
            new_version: false,
        })),
        practices::Publish::DraftChanged => Err(AppError::bad_request(
            "El borrador cambió desde que se mostró el aviso: revisá el resumen y volvé a publicar.",
        )),
        practices::Publish::Rejected(problems) => Err(AppError::bad_request(format!(
            "Todavía no se puede publicar una versión nueva: {}.",
            problems.join("; ")
        ))),
        practices::Publish::Unchanged(number) => Err(AppError::bad_request(format!(
            "No hay cambios desde la versión {number}: no hace falta publicar otra."
        ))),
        practices::Publish::IsDraft => Err(AppError::bad_request(
            "La práctica es un borrador: publicala para crear su primera versión.",
        )),
        practices::Publish::NotFound => Err(AppError::not_found("practica no encontrada")),
    }
}

pub(super) async fn practice_draft_changes(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Option<practices::DraftChanges>>, AppError> {
    require_practice_viewer(&state, &headers, &id).await?;
    Ok(Json(practices::draft_changes(&state.pool, &id).await?))
}

pub(super) async fn delete_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let (pool, dir) = (state.pool.clone(), state.upload_dir.clone());
    let deleted = crate::files::detached(async move {
        let deleted = practices::delete_practice(&pool, &id).await?;
        if let practices::DeletePractice::Deleted(files) = &deleted {
            for file in files {
                crate::files::remove_from_disk(&dir, file).await;
            }
        }
        anyhow::Ok(deleted)
    })
    .await??;
    match deleted {
        practices::DeletePractice::Deleted(_) => Ok(Json(Health { status: "ok" })),
        practices::DeletePractice::NotFound => Err(AppError::not_found("practica no encontrada")),
        practices::DeletePractice::NotDraft => Err(AppError::bad_request(
            "Solo se puede eliminar un borrador; una practica publicada se archiva.",
        )),
        practices::DeletePractice::HasSubmissions => Err(AppError::bad_request(
            "La practica tiene entregas: no se puede eliminar.",
        )),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct DefinitionQuery {
    #[serde(default)]
    published: bool,
}

pub(super) async fn practice_definition(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<DefinitionQuery>,
) -> Result<Json<DefinitionView>, AppError> {
    let user = current_user(&state, &headers).await?;
    let role = ensure_student_can_see(&state, &user, &id, &["publicada", "archivada"]).await?;
    if role.is_staff() && !query.published {
        let definition = load_definition(&state, &id).await?;
        return Ok(Json(DefinitionView {
            compare_options: Some(definition.compare_options()),
            formula_scopes: Some(formula_scopes(&definition)),
            definition: practices::ClientDefinition::from(definition),
        }));
    }
    Ok(Json(DefinitionView {
        definition: published_definition(&state, &id).await?.into(),
        compare_options: None,
        formula_scopes: None,
    }))
}

#[derive(Debug, Serialize)]
pub(super) struct DefinitionView {
    #[serde(flatten)]
    definition: practices::ClientDefinition,
    #[serde(skip_serializing_if = "Option::is_none")]
    compare_options: Option<practices::CompareOptions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    formula_scopes: Option<FormulaScopes>,
}

#[derive(Debug, Serialize)]
pub(super) struct FormulaScopes {
    results: Vec<String>,
    part_results: BTreeMap<String, Vec<String>>,
    existing_results: BTreeMap<String, Vec<String>>,
    intermediates: BTreeMap<String, Vec<String>>,
    aggregates: BTreeMap<String, Vec<String>>,
    point_results: Vec<String>,
    axes: Vec<String>,
    functions: &'static [(&'static str, &'static str)],
}

fn formula_scopes(def: &practices::PracticeDefinition) -> FormulaScopes {
    let views = view_scopes(def);
    let averaged = def.averaged_results();
    let uses = result_uses(def, &averaged);
    let view = def.point_view();
    let key = |id: Option<&str>| id.unwrap_or_default().to_string();
    FormulaScopes {
        results: views
            .iter()
            .find(|v| v.part_id.is_none())
            .map(|v| v.scope.clone())
            .unwrap_or_default(),
        part_results: views
            .iter()
            .filter_map(|v| Some((v.part_id.clone()?, v.scope.clone())))
            .collect(),
        existing_results: def
            .results
            .iter()
            .map(|r| {
                (
                    r.symbol.clone(),
                    existing_result_scope(&views, &uses, &averaged, &r.symbol),
                )
            })
            .collect(),
        intermediates: std::iter::once(None)
            .chain(view.intermediates.iter().map(|it| Some(it.id.as_str())))
            .map(|id| (key(id), intermediate_scope(&view, id)))
            .collect(),
        aggregates: std::iter::once(None)
            .chain(view.aggregates.iter().map(|a| Some(a.id.as_str())))
            .map(|id| (key(id), aggregate_scope(&view, id)))
            .collect(),
        point_results: point_result_scope(&view),
        axes: axis_scope(&view),
        functions: computation::FUNCTIONS,
    }
}

async fn published_definition(
    state: &SharedState,
    practice_id: &str,
) -> Result<practices::PracticeDefinition, AppError> {
    practices::published_definition(&state.pool, practice_id)
        .await?
        .ok_or_else(|| AppError::not_found("practica no encontrada"))
}

pub(super) async fn ensure_student_can_see(
    state: &SharedState,
    user: &db::AuthUser,
    practice_id: &str,
    allowed: &[&str],
) -> Result<db::Role, AppError> {
    if user.role.is_staff() {
        match ensure_sees_practice(state, user, practice_id).await {
            Ok(()) => return Ok(user.role),
            Err(err) if err.status() != axum::http::StatusCode::NOT_FOUND => return Err(err),
            Err(_) => {}
        }
    }
    match practices::practice(&state.pool, practice_id).await? {
        Some(p)
            if allowed.contains(&p.status.as_str())
                && db::student_sees_practice(&state.pool, &user.id, practice_id).await? =>
        {
            Ok(db::Role::Estudiante)
        }
        _ => Err(AppError::not_found("practica no encontrada")),
    }
}

#[derive(serde::Deserialize)]
pub(super) struct AnalyzePreviewBody {
    measurements: Vec<computation::MeasurementInput>,
    #[serde(default)]
    submission_id: Option<String>,
    #[serde(default)]
    practice_version: Option<i64>,
    #[serde(default)]
    draft: bool,
}

async fn preview_definition(
    state: &SharedState,
    user: &db::AuthUser,
    id: &str,
    body: &AnalyzePreviewBody,
) -> Result<(practices::PracticeDefinition, db::Role), AppError> {
    let needs_staff = |role: db::Role| {
        if body.draft && !role.is_staff() {
            return Err(AppError::forbidden("se requiere rol docente"));
        }
        Ok(role)
    };
    let mut role = db::Role::Estudiante;
    if body.draft || body.submission_id.is_none() {
        role = needs_staff(ensure_student_can_see(state, user, id, &["publicada"]).await?)?;
    }
    let mut submitted = None;
    if let Some(submission_id) = &body.submission_id {
        role = needs_staff(ensure_submission_access(state, user, submission_id).await?)?;
        let definition = practices::submission_definition(&state.pool, submission_id)
            .await?
            .filter(|d| d.practice_id == id)
            .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
        submitted = Some(definition);
    }
    let definition = match submitted {
        _ if body.draft => load_definition(state, id).await?,
        Some(definition) => definition,
        None if body.practice_version.is_some() => {
            practices::version_for_form(&state.pool, id, body.practice_version)
                .await
                .map_err(AppError::from_domain_or_db)?
                .definition
        }
        None => published_definition(state, id).await?,
    };
    Ok((definition, role))
}

pub(super) async fn analyze_preview(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<AnalyzePreviewBody>,
) -> Result<Json<computation::FormAnalysis>, AppError> {
    let user = current_user(&state, &headers).await?;
    let (definition, role) = preview_definition(&state, &user, &id, &body).await?;
    let measurements = computation::with_fixed_values(&definition.quantities, &body.measurements);
    let mut analysis = computation::analyze_definition(&state.pool, &definition, &measurements)
        .await
        .map_err(AppError::from_domain_or_db)?;
    if !role.is_staff() {
        analysis.compatibility.clear();
        for part in &mut analysis.parts {
            part.analysis.compatibility.clear();
        }
    }
    Ok(Json(analysis))
}

pub(super) async fn live_values(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<AnalyzePreviewBody>,
) -> Result<Json<Vec<Vec<computation::LiveValue>>>, AppError> {
    let user = current_user(&state, &headers).await?;
    let (definition, _) = preview_definition(&state, &user, &id, &body).await?;
    let view = definition.point_view();
    let measurements = computation::with_fixed_values(&view.quantities, &body.measurements);
    let rows = computation::live_values(&view.quantities, &view.intermediates, &measurements)
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(Json(rows))
}

pub(super) async fn set_practice_analysis_kind(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<SetAnalysisKindBody>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let kind = parse_analysis_kind(&body.analysis_kind)?;
    let before = load_definition(&state, &id).await?;
    if !before.parts.is_empty() {
        return Err(AppError::bad_request(
            "La práctica tiene partes: el tipo de análisis se elige en cada parte, en \"Partes\".",
        ));
    }
    if practices::is_point_based(Some(kind)) && before.determinations.is_some() {
        return Err(AppError::bad_request(DETERMINATIONS_ARE_STATISTICAL));
    }
    let mut after = before.clone();
    after.analysis_kind = Some(kind.to_string());
    guard_change(&before, &after, "cambiar el tipo de analisis")?;
    if !practices::set_analysis_kind(&state.pool, &id, kind).await? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(Debug, Deserialize)]
pub(super) struct RegressionFormulasBody {
    x_formula: String,
    y_formula: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct DeterminationsBody {
    #[serde(default)]
    determinations: Option<practices::Determinations>,
}

const DETERMINATIONS_ARE_STATISTICAL: &str =
    "Tiene determinaciones, que son solo para análisis estadístico: quitalas antes de cambiar el tipo.";

async fn save_determinations(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
    part_id: Option<&str>,
    body: DeterminationsBody,
) -> Result<Json<Health>, AppError> {
    require_manager(state, headers).await?;
    let def = load_definition(state, id).await?;
    let determinations = body.determinations.map(|d| practices::Determinations {
        label: d.label.trim().to_string(),
        ..d
    });
    if let Some(d) = &determinations {
        d.validate().map_err(AppError::bad_request)?;
    }
    let mut after = def.clone();
    match part_id {
        None => {
            if determinations.is_some() {
                if !def.parts.is_empty() {
                    return Err(AppError::bad_request(
                        "La práctica tiene partes: las determinaciones se configuran en cada parte.",
                    ));
                }
                if practices::is_point_based(def.analysis_kind.as_deref()) {
                    return Err(AppError::bad_request(
                        "Las determinaciones son para una práctica estadística.",
                    ));
                }
            }
            after.determinations = determinations.clone();
        }
        Some(pid) => {
            let part = def
                .parts
                .iter()
                .find(|p| p.id == pid)
                .ok_or_else(|| AppError::not_found("parte no encontrada"))?;
            if determinations.is_some() && def.part_kind(part) != "estadistico" {
                return Err(AppError::bad_request(
                    "Las determinaciones son para una parte estadística.",
                ));
            }
            if let Some(p) = after.parts.iter_mut().find(|p| p.id == pid) {
                p.determinations = determinations.clone();
            }
        }
    }
    guard_change(&def, &after, "guardar las determinaciones")?;
    if !practices::set_determinations(&state.pool, id, part_id, determinations.as_ref()).await? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_practice_determinations(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<DeterminationsBody>,
) -> Result<Json<Health>, AppError> {
    save_determinations(&state, &headers, &id, None, body).await
}

pub(super) async fn set_part_determinations(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<DeterminationsBody>,
) -> Result<Json<Health>, AppError> {
    save_determinations(&state, &headers, &id, Some(&pid), body).await
}

fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

fn parse_body<T: serde::de::DeserializeOwned>(body: serde_json::Value) -> Result<T, AppError> {
    serde_json::from_value(body).map_err(|e| AppError::bad_request(format!("Cuerpo inválido: {e}")))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExpansionBody {
    #[serde(deserialize_with = "nullable")]
    expansion: Option<practices::Expansion>,
}

async fn save_expansion(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
    part_id: Option<&str>,
    body: serde_json::Value,
) -> Result<Json<Health>, AppError> {
    require_manager(state, headers).await?;
    let body: ExpansionBody = parse_body(body)?;
    if let Some(e) = &body.expansion {
        e.validate().map_err(AppError::bad_request)?;
    }
    let def = load_definition(state, id).await?;
    let mut after = def.clone();
    match part_id {
        None => after.expansion = body.expansion.clone(),
        Some(pid) => {
            after
                .parts
                .iter_mut()
                .find(|p| p.id == pid)
                .ok_or_else(|| AppError::not_found("parte no encontrada"))?
                .expansion = body.expansion.clone();
        }
    }
    guard_change(&def, &after, "cambiar la incertidumbre expandida")?;
    if !practices::set_expansion(&state.pool, id, part_id, body.expansion.as_ref()).await? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_practice_expansion(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    save_expansion(&state, &headers, &id, None, body).await
}

pub(super) async fn set_part_expansion(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    save_expansion(&state, &headers, &id, Some(&pid), body).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegressionBody {
    #[serde(deserialize_with = "nullable")]
    regression: Option<practices::RegressionConfig>,
}

async fn save_regression(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
    part_id: Option<&str>,
    body: serde_json::Value,
) -> Result<Json<Health>, AppError> {
    require_manager(state, headers).await?;
    let body: RegressionBody = parse_body(body)?;
    let mut tx = crate::db::begin_write(&state.pool).await?;
    let def = practices::definition_in(&mut tx, id)
        .await?
        .ok_or_else(|| AppError::not_found("practica no encontrada"))?;
    let mut after = def.clone();
    let kind = match part_id {
        None => {
            after.regression = body.regression.clone();
            def.analysis_kind.as_deref().unwrap_or_default()
        }
        Some(pid) => {
            let part = after
                .parts
                .iter_mut()
                .find(|p| p.id == pid)
                .ok_or_else(|| AppError::not_found("parte no encontrada"))?;
            part.regression = body.regression.clone();
            def.part_kind(part)
        }
    };
    let chosen = match part_id {
        None => body.regression.as_ref().is_some_and(|r| r.weighted),
        Some(_) => body.regression.is_some(),
    };
    if chosen && kind != practices::REGRESSION_KIND {
        return Err(AppError::bad_request(
            "El ajuste ponderado solo se puede elegir en una regresión lineal.",
        ));
    }
    guard_change(&def, &after, "cambiar la regresión")?;
    practices::set_regression(&mut *tx, id, part_id, body.regression.as_ref()).await?;
    tx.commit().await?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_practice_regression(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    save_regression(&state, &headers, &id, None, body).await
}

pub(super) async fn set_part_regression(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    save_regression(&state, &headers, &id, Some(&pid), body).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompatibilityBody {
    #[serde(deserialize_with = "nullable")]
    compatibility: Option<practices::Compatibility>,
}

pub(super) async fn set_practice_compatibility(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let body: CompatibilityBody = parse_body(body)?;
    if let Some(c) = &body.compatibility {
        c.validate().map_err(AppError::bad_request)?;
    }
    let def = load_definition(&state, &id).await?;
    let mut after = def.clone();
    after.compatibility = body.compatibility.clone();
    guard_change(&def, &after, "cambiar la significación")?;
    if !practices::set_compatibility(&state.pool, &id, body.compatibility.as_ref()).await? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_practice_regression_formulas(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<RegressionFormulasBody>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    check_axes(&def, &body.x_formula, &body.y_formula)?;
    let mut after = def.clone();
    after.x_formula = practices::axis(Some(&body.x_formula));
    after.y_formula = practices::axis(Some(&body.y_formula));
    if let (Some(x), Some(y)) = (&after.x_formula, &after.y_formula) {
        uses_series(&def, x, y)?;
    }
    guard_change(&def, &after, "guardar los ejes")?;
    if !practices::set_regression_formulas(&state.pool, &id, &body.x_formula, &body.y_formula)
        .await?
    {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn create_quantity(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(mut input): Json<QuantityInput>,
) -> Result<Json<db::PracticeQuantity>, AppError> {
    require_manager(&state, &headers).await?;
    input.per_point = input.stored_per_point();
    validate_quantity_in(&load_definition(&state, &id).await?, &input, None)?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        None,
    )
    .await?;
    Ok(Json(
        practices::create_quantity(&state.pool, &id, input).await?,
    ))
}

fn with_updated_quantity(
    def: &practices::PracticeDefinition,
    quantity_id: &str,
    input: &QuantityInput,
) -> Option<practices::PracticeDefinition> {
    let mut after = def.clone();
    let q = after.quantities.iter_mut().find(|q| q.id == quantity_id)?;
    let old_symbol = std::mem::replace(&mut q.symbol, input.symbol.trim().to_string());
    q.name = input.name.trim().to_string();
    q.unit = input.unit.trim().to_string();
    q.repeated = input.repeated;
    q.quantity = input.magnitude();
    q.per_point = input.per_point;
    q.is_given = input.is_given;
    q.has_uncertainty = input.has_uncertainty;
    q.optional = input.optional;
    q.slot_count = input.slot_count;
    q.replicas_per_point = input.replicas_per_point;
    q.per_determination = input.per_determination;
    q.fixed = input.fixed;
    q.default_value = input.default_value.unwrap_or(q.default_value);
    q.default_u = input.default_u.unwrap_or(q.default_u);
    q.given_k = input.given_k.unwrap_or(q.given_k);
    if let Some(mode) = &input.label_mode {
        q.label_mode.clone_from(mode);
    }
    let timed = q.quantity.as_deref() == Some("tiempo") && !input.is_given;
    q.input_widget = match &input.input_widget {
        Some(widget) if timed => widget.clone(),
        _ if timed => q.input_widget.clone(),
        _ => practices::DEFAULT_INPUT_WIDGET.to_string(),
    };
    let new_symbol = q.symbol.clone();
    for section in &mut after.sections {
        for symbol in &mut section.quantities {
            if *symbol == old_symbol {
                symbol.clone_from(&new_symbol);
            }
        }
    }
    for result in &mut after.results {
        if result.compare_with == old_symbol {
            result.compare_with.clone_from(&new_symbol);
        }
    }
    Some(after)
}

pub(super) async fn update_quantity(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((practice_id, qid)): Path<(String, String)>,
    Json(mut input): Json<QuantityInput>,
) -> Result<Json<db::PracticeQuantity>, AppError> {
    require_manager(&state, &headers).await?;
    input.per_point = input.stored_per_point();
    let before = load_definition(&state, &practice_id).await?;
    if let Some(saved) = before.quantities.iter().find(|q| q.id == qid) {
        input.default_value.get_or_insert(saved.default_value);
        input.default_u.get_or_insert(saved.default_u);
    }
    let after = with_updated_quantity(&before, &qid, &input)
        .ok_or_else(|| AppError::not_found("magnitud no encontrada en la practica"))?;
    validate_quantity_in(&after, &input, Some(&qid))?;
    guard_symbol(
        &state.pool,
        &practice_id,
        &input.symbol,
        Some(&qid),
        None,
        None,
        None,
        None,
    )
    .await?;
    guard_change(&before, &after, "guardar la magnitud")?;
    let updated = practices::update_quantity(&state.pool, &qid, input)
        .await
        .map_err(AppError::from_domain_or_db)?
        .ok_or_else(|| AppError::not_found("magnitud no encontrada"))?;
    Ok(Json(updated))
}

#[derive(Debug, Serialize)]
pub(super) struct RemovedQuantity {
    retired: bool,
}

pub(super) async fn delete_quantity(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, qid)): Path<(String, String)>,
) -> Result<Json<RemovedQuantity>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    let removed = before
        .quantities
        .iter()
        .find(|q| q.id == qid)
        .ok_or_else(|| AppError::not_found("magnitud no encontrada en la practica"))?;
    after.quantities.retain(|q| q.id != qid);
    for result in &mut after.results {
        if result.compare_with == removed.symbol {
            result.compare_with.clear();
        }
    }
    guard_change(&before, &after, "eliminar la magnitud")?;
    match practices::remove_quantity(&state.pool, &id, &qid).await? {
        practices::QuantityRemoval::NotFound => Err(AppError::not_found("magnitud no encontrada")),
        practices::QuantityRemoval::Retired => Ok(Json(RemovedQuantity { retired: true })),
        practices::QuantityRemoval::HasMeasurements => Err(AppError::bad_request(
            "La magnitud tiene mediciones guardadas en entregas sin versión, así que no se puede borrar. Publicá la práctica primero.",
        )),
        practices::QuantityRemoval::Deleted => Ok(Json(RemovedQuantity { retired: false })),
    }
}

pub(super) async fn create_curve(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<CurveInput>,
) -> Result<Json<practices::PracticeCurve>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_curve(&def, &input)?;
    Ok(Json(
        practices::create_curve(&state.pool, &id, input).await?,
    ))
}

pub(super) async fn update_curve(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, cid)): Path<(String, String)>,
    Json(input): Json<CurveInput>,
) -> Result<Json<practices::PracticeCurve>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_curve(&def, &input)?;
    let updated = practices::update_curve(&state.pool, &id, &cid, input)
        .await?
        .ok_or_else(|| AppError::not_found("curva no encontrada"))?;
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
pub(super) struct MoveBody {
    #[serde(default)]
    up: bool,
}

async fn move_in_list(
    state: &SharedState,
    headers: &HeaderMap,
    list: practices::Orderable,
    practice_id: &str,
    item_id: &str,
    up: bool,
) -> Result<Json<Health>, AppError> {
    require_manager(state, headers).await?;
    let action = "cambiar el orden";
    move_guarded(&state.pool, list, practice_id, item_id, up, action).await?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn move_curve(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, cid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    move_in_list(
        &state,
        &headers,
        practices::Orderable::Curves,
        &id,
        &cid,
        body.up,
    )
    .await
}

pub(super) async fn move_quantity(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, qid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    move_in_list(
        &state,
        &headers,
        practices::Orderable::Quantities,
        &id,
        &qid,
        body.up,
    )
    .await
}

pub(super) async fn move_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, rid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    move_in_list(
        &state,
        &headers,
        practices::Orderable::Results,
        &id,
        &rid,
        body.up,
    )
    .await
}

pub(super) async fn create_intermediate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<IntermediateInput>,
) -> Result<Json<practices::PracticeIntermediate>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_intermediate(&def, &input, None)?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        None,
    )
    .await?;
    Ok(Json(
        practices::create_intermediate(&state.pool, &id, input).await?,
    ))
}

pub(super) async fn update_intermediate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, iid)): Path<(String, String)>,
    Json(input): Json<IntermediateInput>,
) -> Result<Json<practices::PracticeIntermediate>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_intermediate(&def, &input, Some(&iid))?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        Some(&iid),
        None,
        None,
    )
    .await?;
    let mut after = def.clone();
    let item = after
        .intermediates
        .iter_mut()
        .find(|x| x.id == iid)
        .ok_or_else(|| AppError::not_found("magnitud intermedia no encontrada"))?;
    item.symbol = input.symbol.trim().to_string();
    item.formula = input.formula.trim().to_string();
    item.show_live = input.show_live;
    item.on_means = input.on_means;
    guard_change(&def, &after, "guardar la magnitud intermedia")?;
    let updated = practices::update_intermediate(&state.pool, &id, &iid, input)
        .await?
        .ok_or_else(|| AppError::not_found("magnitud intermedia no encontrada"))?;
    Ok(Json(updated))
}

pub(super) async fn delete_intermediate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, iid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.intermediates.retain(|x| x.id != iid);
    if after.intermediates.len() == before.intermediates.len() {
        return Err(AppError::not_found("magnitud intermedia no encontrada"));
    }
    guard_change(&before, &after, "eliminar la magnitud intermedia")?;
    if !practices::delete_intermediate(&state.pool, &id, &iid).await? {
        return Err(AppError::not_found("magnitud intermedia no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

fn validate_intermediate(
    def: &practices::PracticeDefinition,
    input: &IntermediateInput,
    exclude_id: Option<&str>,
) -> Result<(), AppError> {
    validate_display_symbol(&input.display_symbol)?;
    let view = def.point_view();
    let def = &view;
    let symbol = input.symbol.trim();
    let formula = input.formula.trim();
    if symbol.is_empty() || formula.is_empty() {
        return Err(AppError::bad_request(
            "La magnitud intermedia necesita un simbolo y una formula.",
        ));
    }
    validate_symbol_format(symbol)?;
    validate_symbol_not_reserved(symbol)?;
    computation::check_formula(formula, &intermediate_scope(def, exclude_id))
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(())
}

fn intermediate_scope(
    view: &practices::PracticeDefinition,
    exclude_id: Option<&str>,
) -> Vec<String> {
    let self_pos = exclude_id.and_then(|id| {
        view.intermediates
            .iter()
            .find(|it| it.id == id)
            .map(|it| it.position)
    });
    let mut allowed: Vec<String> = view.quantities.iter().map(|q| q.symbol.clone()).collect();
    for it in &view.intermediates {
        if Some(it.id.as_str()) == exclude_id {
            continue;
        }
        if self_pos.is_none_or(|p| it.position < p) {
            allowed.push(it.symbol.clone());
        }
    }
    allowed
}

pub(super) async fn create_point_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<PointResultInput>,
) -> Result<Json<practices::PracticePointResult>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_point_result(&def, &input)?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        None,
    )
    .await?;
    Ok(Json(
        practices::create_point_result(&state.pool, &id, input).await?,
    ))
}

pub(super) async fn update_point_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(input): Json<PointResultInput>,
) -> Result<Json<practices::PracticePointResult>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_point_result(&def, &input)?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        Some(&pid),
        None,
    )
    .await?;
    let mut after = def.clone();
    let item = after
        .point_results
        .iter_mut()
        .find(|x| x.id == pid)
        .ok_or_else(|| AppError::not_found("magnitud derivada por punto no encontrada"))?;
    item.symbol = input.symbol.trim().to_string();
    item.formula = input.formula.trim().to_string();
    guard_change(&def, &after, "guardar la magnitud derivada por punto")?;
    let updated = practices::update_point_result(&state.pool, &id, &pid, input)
        .await?
        .ok_or_else(|| AppError::not_found("magnitud derivada por punto no encontrada"))?;
    Ok(Json(updated))
}

pub(super) async fn delete_point_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.point_results.retain(|x| x.id != pid);
    if after.point_results.len() == before.point_results.len() {
        return Err(AppError::not_found(
            "magnitud derivada por punto no encontrada",
        ));
    }
    guard_change(&before, &after, "eliminar la magnitud derivada por punto")?;
    if !practices::delete_point_result(&state.pool, &id, &pid).await? {
        return Err(AppError::not_found(
            "magnitud derivada por punto no encontrada",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

fn validate_point_result(
    def: &practices::PracticeDefinition,
    input: &PointResultInput,
) -> Result<(), AppError> {
    validate_display_symbol(&input.display_symbol)?;
    let view = def.point_view();
    let def = &view;
    let symbol = input.symbol.trim();
    let formula = input.formula.trim();
    if symbol.is_empty() || formula.is_empty() {
        return Err(AppError::bad_request(
            "La magnitud derivada por punto necesita un simbolo y una formula.",
        ));
    }
    validate_symbol_format(symbol)?;
    validate_symbol_not_reserved(symbol)?;
    computation::check_formula(formula, &point_result_scope(def))
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(())
}

fn point_result_scope(view: &practices::PracticeDefinition) -> Vec<String> {
    let mut allowed: Vec<String> = view.quantities.iter().map(|q| q.symbol.clone()).collect();
    allowed.extend(view.intermediates.iter().map(|it| it.symbol.clone()));
    allowed.extend(view.results.iter().map(|r| r.symbol.clone()));
    allowed.push("slope".into());
    allowed.push("intercept".into());
    allowed
}

pub(super) async fn create_aggregate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<AggregateInput>,
) -> Result<Json<practices::PracticeAggregate>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_aggregate(&def, &input, None)?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        None,
    )
    .await?;
    Ok(Json(
        practices::create_aggregate(&state.pool, &id, input).await?,
    ))
}

pub(super) async fn update_aggregate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, aid)): Path<(String, String)>,
    Json(input): Json<AggregateInput>,
) -> Result<Json<practices::PracticeAggregate>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &id).await?;
    validate_aggregate(&def, &input, Some(&aid))?;
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        Some(&aid),
    )
    .await?;
    let mut after = def.clone();
    let item = after
        .aggregates
        .iter_mut()
        .find(|x| x.id == aid)
        .ok_or_else(|| AppError::not_found("mensurando agregado no encontrado"))?;
    item.symbol = input.symbol.trim().to_string();
    item.formula = input.formula.trim().to_string();
    guard_change(&def, &after, "guardar el agregado")?;
    let updated = practices::update_aggregate(&state.pool, &id, &aid, input)
        .await?
        .ok_or_else(|| AppError::not_found("mensurando agregado no encontrado"))?;
    Ok(Json(updated))
}

pub(super) async fn delete_aggregate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.aggregates.retain(|x| x.id != aid);
    if after.aggregates.len() == before.aggregates.len() {
        return Err(AppError::not_found("mensurando agregado no encontrado"));
    }
    guard_change(&before, &after, "eliminar el agregado")?;
    if !practices::delete_aggregate(&state.pool, &id, &aid).await? {
        return Err(AppError::not_found("mensurando agregado no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

fn validate_aggregate(
    def: &practices::PracticeDefinition,
    input: &AggregateInput,
    exclude_id: Option<&str>,
) -> Result<(), AppError> {
    validate_display_symbol(&input.display_symbol)?;
    let view = def.point_view();
    let def = &view;
    let symbol = input.symbol.trim();
    let formula = input.formula.trim();
    if symbol.is_empty() || formula.is_empty() {
        return Err(AppError::bad_request(
            "El mensurando agregado necesita un simbolo y una formula.",
        ));
    }
    validate_symbol_format(symbol)?;
    validate_symbol_not_reserved(symbol)?;
    computation::check_formula(formula, &aggregate_scope(def, exclude_id))
        .map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(())
}

fn aggregate_scope(view: &practices::PracticeDefinition, exclude_id: Option<&str>) -> Vec<String> {
    let mut allowed: Vec<String> = view
        .quantities
        .iter()
        .filter(|q| !q.measured_per_point())
        .map(|q| q.symbol.clone())
        .collect();
    allowed.extend(view.results.iter().map(|r| r.symbol.clone()));
    allowed.push("slope".into());
    allowed.push("intercept".into());
    let self_pos = exclude_id.and_then(|id| {
        view.aggregates
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.position)
    });
    for a in &view.aggregates {
        if Some(a.id.as_str()) == exclude_id {
            continue;
        }
        if self_pos.is_none_or(|p| a.position < p) {
            allowed.push(a.symbol.clone());
        }
    }
    let endpoint_bases = view
        .quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .map(|q| q.symbol.clone())
        .chain(view.intermediates.iter().map(|it| it.symbol.clone()));
    for base in endpoint_bases {
        for suffix in ["first", "first2", "last", "last2"] {
            allowed.push(format!("{base}_{suffix}"));
        }
    }
    allowed
}

fn validate_curve(def: &practices::PracticeDefinition, input: &CurveInput) -> Result<(), AppError> {
    if input.x_formula.trim().is_empty() || input.y_formula.trim().is_empty() {
        return Err(AppError::bad_request(
            "La curva necesita las formulas de ambos ejes (x e y).",
        ));
    }
    check_axes(def, &input.x_formula, &input.y_formula)?;
    uses_series(def, &input.x_formula, &input.y_formula)
}

fn cycle_problems(def: &practices::PracticeDefinition) -> Vec<ElementProblem> {
    let averaged = def.averaged_results();
    let uses: Vec<Vec<usize>> = def
        .results
        .iter()
        .map(|r| {
            symbols_with_averages(&averaged, &r.formula)
                .iter()
                .filter_map(|s| def.results.iter().position(|o| o.symbol == *s))
                .collect()
        })
        .collect();
    let (_, blocked) = computation::chain_order(&uses);
    blocked
        .into_iter()
        .map(|i| ElementProblem {
            check: "el ciclo de",
            element: format!("el mensurando {}", def.results[i].symbol),
            message: "se usa a sí mismo a través de otros mensurandos (forma un ciclo, o depende de uno que lo forma)"
                .to_string(),
            kind: "result",
            id: Some(def.results[i].id.clone()),
        })
        .collect()
}

fn quantity_problems(def: &practices::PracticeDefinition) -> Vec<ElementProblem> {
    def.quantities
        .iter()
        .filter_map(|q| {
            let input = QuantityInput {
                display_symbol: None,
                symbol: q.symbol.clone(),
                name: q.name.clone(),
                unit: q.unit.clone(),
                repeated: q.repeated,
                quantity: q.quantity.clone(),
                is_given: q.is_given,
                replicas_per_point: q.replicas_per_point,
                per_point: q.per_point,
                has_uncertainty: q.has_uncertainty,
                optional: q.optional,
                default_value: Some(q.default_value),
                slot_count: q.slot_count,
                label_mode: Some(q.label_mode.clone()),
                input_widget: Some(q.input_widget.clone()),
                per_determination: q.per_determination,
                fixed: q.fixed,
                default_u: Some(q.default_u),
                given_k: Some(q.given_k),
            };
            let error = validate_quantity(&input).err()?;
            Some(ElementProblem {
                check: "la magnitud",
                element: format!("la magnitud {}", q.symbol),
                message: error.message().to_string(),
                kind: "quantity",
                id: Some(q.id.clone()),
            })
        })
        .collect()
}

#[cfg(test)]
fn formula_problems(def: &practices::PracticeDefinition) -> Vec<(String, String)> {
    element_problems(def)
        .into_iter()
        .map(|p| (p.element, p.message))
        .collect()
}

fn determination_problems(def: &practices::PracticeDefinition) -> Vec<ElementProblem> {
    let mut problems = Vec::new();
    for q in def.quantities.iter().filter(|q| q.per_determination) {
        if def.quantity_determinations(&q.symbol).is_none() {
            let place = match def.part_of_quantity(&q.symbol) {
                Some(part) => format!("la parte \"{}\"", part.title),
                None if def.parts.is_empty() => "la práctica".to_string(),
                None => "los datos compartidos".to_string(),
            };
            problems.push(ElementProblem {
                check: "la determinación de",
                element: format!("la magnitud {}", q.symbol),
                message: format!(
                    "se repite por determinación, pero {place} no tiene determinaciones"
                ),
                kind: "quantity",
                id: Some(q.id.clone()),
            });
        }
    }
    let averaged = def.averaged_results();
    let symbols: Vec<&str> = practices::version_symbols(def).collect();
    for r in def.results.iter().filter(|r| averaged.contains(&r.symbol)) {
        let average = format!("{}_medio", r.symbol);
        if symbols.contains(&average.as_str()) {
            problems.push(ElementProblem {
                check: "el promedio de",
                element: format!("el mensurando {}", r.symbol),
                message: format!(
                    "su promedio se llamaría {average}, que ya es otro símbolo de la práctica"
                ),
                kind: "result",
                id: Some(r.id.clone()),
            });
        }
    }
    problems
}

fn element_problems(def: &practices::PracticeDefinition) -> Vec<ElementProblem> {
    let mut problems = cycle_problems(def);
    problems.extend(quantity_problems(def));
    problems.extend(determination_problems(def));
    if def.parts.is_empty() {
        problems.extend(formula_problems_in(def));
        return problems;
    }
    problems.extend(
        formula_problems_in(&def.shared_view())
            .into_iter()
            .map(|p| ElementProblem {
                message: format!(
                    "{} (está en los datos compartidos, que solo pueden usar datos \
                     compartidos: pasalo a una sección de la parte que corresponda)",
                    p.message
                ),
                ..p
            }),
    );
    for part in def.parts.iter().filter(|p| def.part_has_content(p)) {
        problems.extend(
            formula_problems_in(&def.part_view(part))
                .into_iter()
                .map(|p| ElementProblem {
                    message: format!(
                        "{} (está en la parte \"{}\", que solo ve lo compartido y lo suyo)",
                        p.message, part.title
                    ),
                    ..p
                }),
        );
    }
    problems
}

fn formula_problems_in(def: &practices::PracticeDefinition) -> Vec<ElementProblem> {
    let mut problems = Vec::new();
    let mut note = |what: &'static str,
                    symbol: &str,
                    kind: &'static str,
                    id: Option<&str>,
                    result: Result<(), AppError>| {
        if let Err(e) = result {
            problems.push(ElementProblem {
                check: what,
                element: format!("{what} {symbol}"),
                message: e.message().to_string(),
                kind,
                id: id.map(str::to_string),
            });
        }
    };
    for r in &def.results {
        let input = ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: r.symbol.clone(),
            name: r.name.clone(),
            unit: r.unit.clone(),
            formula: r.formula.clone(),
            tolerance: None,
            is_final: r.is_final,
            has_uncertainty: r.has_uncertainty,
        };
        let id = Some(r.id.as_str());
        note(
            "el mensurando",
            &r.symbol,
            "result",
            id,
            validate_result(def, &input),
        );
        note(
            "la comparación de",
            &r.symbol,
            "result",
            id,
            check_compare(def, r),
        );
    }
    let kind = def.analysis_kind.as_deref();
    if kind == Some("regresion_lineal") {
        if let (Some(x), Some(y)) = (&def.x_formula, &def.y_formula) {
            let axes = check_axes(def, x, y).and_then(|()| uses_series(def, x, y));
            note("el ajuste", "lineal", "axes", None, axes);
        }
    }
    if kind == Some("curva") {
        for c in &def.curves {
            let axes = check_axes(def, &c.x_formula, &c.y_formula)
                .and_then(|()| uses_series(def, &c.x_formula, &c.y_formula));
            note("la curva", &c.y_formula, "curve", Some(&c.id), axes);
        }
    }
    if matches!(kind, Some("regresion_lineal" | "curva")) {
        for it in &def.intermediates {
            let input = IntermediateInput {
                display_symbol: None,
                symbol: it.symbol.clone(),
                name: it.name.clone(),
                unit: it.unit.clone(),
                formula: it.formula.clone(),
                show_live: it.show_live,
                on_means: it.on_means,
            };
            note(
                "la intermedia",
                &it.symbol,
                "intermediate",
                Some(&it.id),
                validate_intermediate(def, &input, Some(&it.id)),
            );
        }
    }
    if kind == Some("regresion_lineal") {
        for pr in &def.point_results {
            let input = PointResultInput {
                display_symbol: None,
                symbol: pr.symbol.clone(),
                name: pr.name.clone(),
                unit: pr.unit.clone(),
                formula: pr.formula.clone(),
            };
            note(
                "la derivada por punto",
                &pr.symbol,
                "pointResult",
                Some(&pr.id),
                validate_point_result(def, &input),
            );
        }
        for a in &def.aggregates {
            let input = AggregateInput {
                display_symbol: None,
                symbol: a.symbol.clone(),
                name: a.name.clone(),
                unit: a.unit.clone(),
                formula: a.formula.clone(),
                is_final: a.is_final,
                has_uncertainty: a.has_uncertainty,
            };
            note(
                "el agregado",
                &a.symbol,
                "aggregate",
                Some(&a.id),
                validate_aggregate(def, &input, Some(&a.id)),
            );
        }
    }
    problems
}

fn guard_series_part(
    before: &practices::PracticeDefinition,
    after: &practices::PracticeDefinition,
    what: &str,
) -> Result<(), AppError> {
    let after_parts = after.series_parts();
    let before_parts = before.series_parts();
    if after_parts.len() > 1 && !after_parts.iter().all(|p| before_parts.contains(p)) {
        return Err(AppError::bad_request(format!(
            "No se puede {what}: las magnitudes por punto forman una sola serie y tienen que \
             estar en secciones de la misma parte. Para pasarlas a otra parte, dejá sus \
             secciones primero sin parte (compartidas) y después asignales la nueva."
        )));
    }
    if let Some(series) = after.stray_series() {
        if before.stray_series().is_none() {
            return Err(AppError::bad_request(format!(
                "No se puede {what}: las magnitudes por punto tienen que estar en la parte de la \
                 serie (\"{}\"). Para cambiar de parte la serie, dejá sus secciones sin parte, \
                 elegí la nueva parte de la serie y después asignáselas.",
                series.title
            )));
        }
    }
    Ok(())
}

fn guard_change(
    before: &practices::PracticeDefinition,
    after: &practices::PracticeDefinition,
    what: &str,
) -> Result<(), AppError> {
    guard_series_part(before, after, what)?;
    if after.status == "publicada" {
        let before_missing = structure_problems(before);
        if let Some(missing) = structure_problems(after)
            .into_iter()
            .find(|p| !before_missing.contains(p))
        {
            return Err(AppError::bad_request(format!(
                "No se puede {what}: la practica esta publicada y quedaria sin lo necesario ({missing}). \
                 Archivala si ya no se usa."
            )));
        }
    }
    let key = |p: &ElementProblem| match &p.id {
        Some(id) if p.kind == "quantity" => format!("{}#{id}#{}", p.check, p.message),
        Some(id) => format!("{}#{id}", p.check),
        None => p.element.clone(),
    };
    let already_broken: Vec<String> = element_problems(before).iter().map(key).collect();
    match element_problems(after)
        .into_iter()
        .find(|p| !already_broken.contains(&key(p)))
    {
        Some(p) => Err(AppError::bad_request(format!(
            "No se puede {what}: {}: {}",
            p.element, p.message
        ))),
        None => Ok(()),
    }
}

fn uses_series(def: &practices::PracticeDefinition, x: &str, y: &str) -> Result<(), AppError> {
    let view = def.point_view();
    let mut series: Vec<String> = view
        .quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .map(|q| q.symbol.clone())
        .collect();
    for it in &view.intermediates {
        if computation::formula_symbols(&it.formula)
            .iter()
            .any(|s| series.contains(s))
        {
            series.push(it.symbol.clone());
        }
    }
    let used = computation::formula_symbols(x)
        .into_iter()
        .chain(computation::formula_symbols(y))
        .any(|s| series.contains(&s));
    if used {
        Ok(())
    } else {
        Err(AppError::bad_request(
            "los ejes no usan ninguna magnitud por punto (ni una intermedia que dependa de una), \
             así que todos los puntos darían lo mismo",
        ))
    }
}

fn axis_scope(view: &practices::PracticeDefinition) -> Vec<String> {
    view.quantities
        .iter()
        .map(|q| q.symbol.clone())
        .chain(view.intermediates.iter().map(|it| it.symbol.clone()))
        .collect()
}

fn check_axes(def: &practices::PracticeDefinition, x: &str, y: &str) -> Result<(), AppError> {
    let allowed = axis_scope(&def.point_view());
    for (axis, formula) in [("x", x.trim()), ("y", y.trim())] {
        if formula.is_empty() {
            continue;
        }
        computation::check_formula(formula, &allowed)
            .map_err(|e| AppError::bad_request(format!("Eje {axis}: {e}")))?;
    }
    Ok(())
}

struct ViewScope {
    part_id: Option<String>,
    results: Vec<String>,
    scope: Vec<String>,
}

fn view_scopes(def: &practices::PracticeDefinition) -> Vec<ViewScope> {
    let of = |part_id: Option<String>, view: &practices::PracticeDefinition| ViewScope {
        part_id,
        results: view.results.iter().map(|r| r.symbol.clone()).collect(),
        scope: result_scope_in(view),
    };
    if def.parts.is_empty() {
        return vec![of(None, def)];
    }
    std::iter::once(of(None, &def.shared_view()))
        .chain(
            def.parts
                .iter()
                .map(|p| of(Some(p.id.clone()), &def.part_view(p))),
        )
        .collect()
}

fn union_scope(views: &[ViewScope]) -> Vec<String> {
    let mut allowed: Vec<String> = views.iter().flat_map(|v| v.scope.clone()).collect();
    allowed.sort();
    allowed.dedup();
    allowed
}

fn result_scope(def: &practices::PracticeDefinition) -> Vec<String> {
    union_scope(&view_scopes(def))
}

fn result_scope_in(def: &practices::PracticeDefinition) -> Vec<String> {
    let shared = def
        .quantities
        .iter()
        .filter(|q| !q.measured_per_point())
        .map(|q| q.symbol.clone())
        .chain(def.results.iter().map(|r| r.symbol.clone()));
    match def.analysis_kind.as_deref() {
        Some("regresion_lineal") => shared
            .chain(["slope".to_string(), "intercept".to_string()])
            .collect(),
        Some("curva") => {
            let per_point: Vec<&str> = def
                .quantities
                .iter()
                .filter(|q| q.measured_per_point())
                .map(|q| q.symbol.as_str())
                .chain(def.intermediates.iter().map(|it| it.symbol.as_str()))
                .collect();
            let mut allowed: Vec<String> = shared.collect();
            for s in &per_point {
                allowed.push(format!("{s}_max"));
                allowed.extend(
                    per_point
                        .iter()
                        .filter(|t| *t != s)
                        .map(|t| format!("{t}_at_{s}_max")),
                );
            }
            allowed
        }
        _ => def
            .quantities
            .iter()
            .map(|q| q.symbol.clone())
            .chain(def.results.iter().map(|r| r.symbol.clone()))
            .chain(
                def.averaged_results()
                    .into_iter()
                    .map(|s| format!("{s}_medio")),
            )
            .collect(),
    }
}

pub(super) async fn delete_curve(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, cid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.curves.retain(|c| c.id != cid);
    guard_change(&before, &after, "eliminar la curva")?;
    if !practices::delete_curve(&state.pool, &id, &cid).await? {
        return Err(AppError::not_found("curva no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(Debug, Deserialize)]
pub(super) struct NewResultBody {
    #[serde(flatten)]
    result: ResultInput,
    #[serde(default)]
    section_id: Option<String>,
}

fn with_new_result(
    def: &practices::PracticeDefinition,
    input: &ResultInput,
    section_id: Option<&str>,
) -> practices::PracticeDefinition {
    let mut after = def.clone();
    let symbol = input.symbol.trim().to_string();
    after.results.push(db::PracticeResult {
        id: String::new(),
        practice_id: def.practice_id.clone(),
        symbol: symbol.clone(),
        name: input.name.trim().to_string(),
        unit: input.unit.trim().to_string(),
        formula: input.formula.trim().to_string(),
        position: i64::MAX,
        tolerance: input.tolerance.flatten(),
        is_final: input.is_final,
        has_uncertainty: input.has_uncertainty,
        compare_with: input.compare_with().unwrap_or("").to_string(),
        tails: input.tails().unwrap_or("dos").to_string(),
        tolerance_u: input.tolerance_u.flatten(),
    });
    if let Some(section) = after
        .sections
        .iter_mut()
        .find(|s| Some(s.id.as_str()) == section_id)
    {
        section.results.push(symbol);
    }
    after
}

fn with_updated_result(
    def: &practices::PracticeDefinition,
    result_id: &str,
    input: &ResultInput,
) -> Option<practices::PracticeDefinition> {
    let mut after = def.clone();
    let item = after.results.iter_mut().find(|x| x.id == result_id)?;
    let old_symbol = std::mem::replace(&mut item.symbol, input.symbol.trim().to_string());
    item.formula = input.formula.trim().to_string();
    item.unit = input.unit.trim().to_string();
    if let Some(compare_with) = input.compare_with() {
        item.compare_with = compare_with.to_string();
    }
    if let Some(tails) = input.tails() {
        item.tails = tails.to_string();
    }
    if let Some(tolerance_u) = input.tolerance_u {
        item.tolerance_u = tolerance_u;
    }
    let new_symbol = item.symbol.clone();
    for symbol in after.sections.iter_mut().flat_map(|s| s.results.iter_mut()) {
        if *symbol == old_symbol {
            symbol.clone_from(&new_symbol);
        }
    }
    Some(after)
}

pub(super) async fn create_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<NewResultBody>,
) -> Result<Json<db::PracticeResult>, AppError> {
    require_manager(&state, &headers).await?;
    let NewResultBody {
        result: input,
        section_id,
    } = body;
    let section_id = section_id.filter(|s| !s.is_empty());
    let def = load_definition(&state, &id).await?;
    validate_result(&def, &input)?;
    if let Some(section) = &section_id {
        if !def.sections.iter().any(|s| &s.id == section) {
            return Err(AppError::bad_request("La seccion no es de esta practica."));
        }
    }
    guard_symbol(
        &state.pool,
        &id,
        &input.symbol,
        None,
        None,
        None,
        None,
        None,
    )
    .await?;
    let after = with_new_result(&def, &input, section_id.as_deref());
    guard_change(&def, &after, "guardar el mensurando")?;
    Ok(Json(
        practices::create_result(&state.pool, &id, input, section_id.as_deref()).await?,
    ))
}

pub(super) async fn update_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((practice_id, rid)): Path<(String, String)>,
    Json(input): Json<ResultInput>,
) -> Result<Json<db::PracticeResult>, AppError> {
    require_manager(&state, &headers).await?;
    let def = load_definition(&state, &practice_id).await?;
    let own = def
        .results
        .iter()
        .find(|r| r.id == rid)
        .map(|r| r.symbol.clone())
        .ok_or_else(|| AppError::not_found("mensurando no encontrado en la practica"))?;
    validate_result(&def, &input)?;
    check_no_cycle(&def, &own, &input)?;
    guard_symbol(
        &state.pool,
        &practice_id,
        &input.symbol,
        None,
        Some(&rid),
        None,
        None,
        None,
    )
    .await?;
    let after = with_updated_result(&def, &rid, &input)
        .ok_or_else(|| AppError::not_found("mensurando no encontrado en la practica"))?;
    guard_change(&def, &after, "guardar el mensurando")?;
    let updated = practices::update_result(&state.pool, &rid, input)
        .await?
        .ok_or_else(|| AppError::not_found("mensurando no encontrado"))?;
    Ok(Json(updated))
}

pub(super) async fn delete_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, rid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.results.retain(|x| x.id != rid);
    if after.results.len() == before.results.len() {
        return Err(AppError::not_found(
            "mensurando no encontrado en la practica",
        ));
    }
    guard_change(&before, &after, "eliminar el mensurando")?;
    if !practices::delete_result(&state.pool, &rid).await? {
        return Err(AppError::not_found("mensurando no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_result_tolerance(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((practice_id, rid)): Path<(String, String)>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let keys = [
        (
            "tolerance",
            "La tolerancia",
            "tolerancia no puede ser negativa",
        ),
        (
            "tolerance_u",
            "La tolerancia de U",
            practices::TOLERANCE_U_ERROR,
        ),
    ];
    let mut changes = [None, None];
    for ((key, what, negative), change) in keys.into_iter().zip(&mut changes) {
        let tolerance = match body.get(key) {
            None => continue,
            Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::Number(n)) => match n.as_f64() {
                Some(v) if v < 0.0 => return Err(AppError::bad_request(negative)),
                Some(v) => Some(v),
                None => return Err(AppError::bad_request(format!("{what} debe ser un numero"))),
            },
            _ => {
                return Err(AppError::bad_request(format!(
                    "{what} debe ser un numero o null"
                )))
            }
        };
        *change = Some(tolerance);
    }
    if changes == [None, None] {
        return Err(AppError::bad_request(
            "Falta la tolerancia (tolerance) o la tolerancia de U (tolerance_u).",
        ));
    }
    let [tolerance, tolerance_u] = changes;
    if !practices::set_result_tolerance(&state.pool, &rid, &practice_id, tolerance, tolerance_u)
        .await?
    {
        return Err(AppError::not_found("mensurando no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

fn validate_symbol_format(symbol: &str) -> Result<(), AppError> {
    let s = symbol.trim();
    let valid = !s.is_empty()
        && s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(AppError::bad_request(format!(
            "El simbolo \"{}\" no es valido. Usa solo letras, digitos y guion bajo, \
             comenzando con una letra o guion bajo.",
            s
        )));
    }
    if s.contains("__") {
        return Err(AppError::bad_request(format!(
            "El simbolo \"{s}\" no es valido: el doble guion bajo (__) está reservado."
        )));
    }
    Ok(())
}

use crate::computation::ENDPOINT_SUFFIXES;

fn validate_symbol_not_reserved(symbol: &str) -> Result<(), AppError> {
    let s = symbol.trim();
    if matches!(s, "pi" | "e" | "slope" | "intercept") {
        return Err(AppError::bad_request(format!(
            "El simbolo \"{}\" es una constante o variable reservada del motor. Elegi otro simbolo.",
            s
        )));
    }
    if let Some(suffix) = ENDPOINT_SUFFIXES.iter().find(|suf| s.ends_with(**suf)) {
        return Err(AppError::bad_request(format!(
            "El simbolo \"{s}\" termina en \"{suffix}\", un sufijo reservado para los valores de \
             extremo por punto (p. ej. \"h_first\"). Elegi otro simbolo.",
        )));
    }
    Ok(())
}

fn duplicate_symbol_error(symbol: &str) -> AppError {
    AppError::bad_request(format!(
        "Ya existe una magnitud o mensurando con el simbolo \"{}\" en esta practica. Elegi otro simbolo.",
        symbol.trim()
    ))
}

#[allow(clippy::too_many_arguments)]
async fn guard_symbol(
    pool: &sqlx::SqlitePool,
    practice_id: &str,
    symbol: &str,
    exclude_quantity_id: Option<&str>,
    exclude_result_id: Option<&str>,
    exclude_intermediate_id: Option<&str>,
    exclude_point_result_id: Option<&str>,
    exclude_aggregate_id: Option<&str>,
) -> Result<(), AppError> {
    validate_symbol_format(symbol)?;
    validate_symbol_not_reserved(symbol)?;
    if practices::symbol_taken_in_practice(
        pool,
        practice_id,
        symbol,
        exclude_quantity_id,
        exclude_result_id,
        exclude_intermediate_id,
        exclude_point_result_id,
        exclude_aggregate_id,
    )
    .await?
    {
        return Err(duplicate_symbol_error(symbol));
    }
    Ok(())
}

const MAX_DISPLAY_SYMBOL_CHARS: usize = 40;

fn validate_display_symbol(display: &Option<String>) -> Result<(), AppError> {
    if display
        .as_deref()
        .is_some_and(|d| d.trim().chars().count() > MAX_DISPLAY_SYMBOL_CHARS)
    {
        return Err(AppError::bad_request(format!(
            "El símbolo a mostrar puede tener hasta {MAX_DISPLAY_SYMBOL_CHARS} caracteres."
        )));
    }
    Ok(())
}

fn is_time_unit(unit: &str) -> bool {
    crate::units::parse(unit)
        .zip(crate::units::parse("s"))
        .is_some_and(|(unit, second)| unit.compatible(&second))
}

fn validate_quantity(input: &QuantityInput) -> Result<(), AppError> {
    validate_display_symbol(&input.display_symbol)?;
    if input.symbol.trim().is_empty() || input.name.trim().is_empty() {
        return Err(AppError::bad_request(
            "La magnitud necesita un simbolo y un nombre. La unidad puede quedar vacia (adimensional).",
        ));
    }
    if input.slot_count.is_some_and(|n| n < 1) {
        return Err(AppError::bad_request(
            "La cantidad de ranuras tiene que ser un entero de 1 en adelante (vacio = sin restriccion).",
        ));
    }
    if input.slot_count.is_some() && !input.is_given {
        return Err(AppError::bad_request(
            "Las ranuras solo aplican a un dato de cátedra (elegí ese rol o dejá las ranuras vacías).",
        ));
    }
    if input.replicas_per_point.is_some_and(|n| n < 1) {
        return Err(AppError::bad_request(
            "Las réplicas por punto tienen que ser un entero de 1 en adelante (vacío = sin réplicas).",
        ));
    }
    if input.replicas_per_point.is_some() && (!input.per_point || !input.repeated || input.is_given)
    {
        return Err(AppError::bad_request(
            "Las réplicas por punto solo aplican a una magnitud medida en serie y repetida, no a \
             un dato de cátedra (elegí \"Serie con réplicas por punto\" o dejá las réplicas vacías).",
        ));
    }
    if !input.has_uncertainty && !input.is_given {
        return Err(AppError::bad_request(
            "Solo una constante puede ir sin incertidumbre (elegí el rol \"Constante\" o \
             cualquier otro rol, que lleva incertidumbre).",
        ));
    }
    if input
        .label_mode
        .as_deref()
        .is_some_and(|mode| !practices::LABEL_MODES.contains(&mode))
    {
        return Err(AppError::bad_request(
            "El rótulo de la magnitud tiene que ser nombre, símbolo o nombre y símbolo.",
        ));
    }
    if input
        .input_widget
        .as_deref()
        .is_some_and(|widget| !practices::INPUT_WIDGETS.contains(&widget))
    {
        return Err(AppError::bad_request(
            "La entrada de la magnitud tiene que ser teclado o cronómetro.",
        ));
    }
    if input.input_widget.as_deref() == Some("cronometro")
        && (input.is_given || input.magnitude().as_deref() != Some("tiempo"))
    {
        return Err(AppError::bad_request(
            "El cronómetro solo aplica a una magnitud física \"tiempo\" que no sea un dato dado.",
        ));
    }
    if input.input_widget.as_deref() == Some("cronometro") && !is_time_unit(&input.unit) {
        return Err(AppError::bad_request(
            "El cronómetro necesita una unidad de tiempo, por ejemplo s, ms o min.",
        ));
    }
    if let Some(problem) = input.fixed_problem().or_else(|| input.given_k_problem()) {
        return Err(AppError::bad_request(problem));
    }
    Ok(())
}

fn validate_quantity_in(
    def: &practices::PracticeDefinition,
    input: &QuantityInput,
    quantity_id: Option<&str>,
) -> Result<(), AppError> {
    validate_quantity(input)?;
    let part = quantity_id
        .and_then(|id| def.quantities.iter().find(|q| q.id == id))
        .and_then(|q| def.part_of_quantity(&q.symbol));
    let point_based = match part {
        Some(part) => practices::is_point_based(Some(def.part_kind(part))),
        None if !def.parts.is_empty() => def.series_part().is_some(),
        None => practices::is_point_based(def.analysis_kind.as_deref()),
    };
    if input.replicas_per_point.is_some() && !point_based {
        return Err(AppError::bad_request(
            "Las réplicas por punto solo aplican en una práctica con serie de puntos \
             (regresión lineal o curva); dejá las réplicas vacías.",
        ));
    }
    if input.per_determination && def.determinations_in(part).is_none() {
        return Err(AppError::bad_request(
            if part.is_none() && !def.parts.is_empty() {
                "Para repetir una magnitud por determinación, ubicala primero en una parte \
             con determinaciones."
            } else {
                "Para repetir una magnitud por determinación, primero configurá las determinaciones \
             de la práctica o de su parte."
            },
        ));
    }
    Ok(())
}

fn check_compare(
    def: &practices::PracticeDefinition,
    result: &db::PracticeResult,
) -> Result<(), AppError> {
    let target = result.compare_with.as_str();
    if target.is_empty() {
        return Ok(());
    }
    let quantity = def
        .quantities
        .iter()
        .find(|q| q.symbol == target)
        .ok_or_else(|| {
            AppError::bad_request(
                "\"Comparar con\" tiene que ser el símbolo de una magnitud de la práctica, \
                 de la misma parte que el mensurando o de los datos compartidos.",
            )
        })?;
    if practices::comparison_conversion(&quantity.unit, &result.unit).is_none() {
        let (unit, target_unit) = (result.unit.trim(), quantity.unit.trim());
        return Err(AppError::bad_request(format!(
            "\"Comparar con\" necesita unidades compatibles: el mensurando está en \"{unit}\" \
             y {target} en \"{target_unit}\"."
        )));
    }
    Ok(())
}

fn validate_result(
    def: &practices::PracticeDefinition,
    input: &ResultInput,
) -> Result<(), AppError> {
    validate_display_symbol(&input.display_symbol)?;
    if input.symbol.trim().is_empty()
        || input.name.trim().is_empty()
        || input.formula.trim().is_empty()
    {
        return Err(AppError::bad_request(
            "El mensurando necesita un simbolo, un nombre y una formula. La unidad puede quedar vacia (adimensional).",
        ));
    }
    if let Some(Some(t)) = input.tolerance {
        if t < 0.0 {
            return Err(AppError::bad_request("tolerancia no puede ser negativa"));
        }
    }
    input.validate_comparison().map_err(AppError::bad_request)?;
    computation::check_formula(input.formula.trim(), &result_scope(def))
        .map_err(|e| AppError::bad_request(e.to_string()))
}

fn result_uses(
    def: &practices::PracticeDefinition,
    averaged: &[String],
) -> Vec<(String, Vec<String>)> {
    def.results
        .iter()
        .map(|r| {
            (
                r.symbol.clone(),
                symbols_with_averages(averaged, &r.formula),
            )
        })
        .collect()
}

fn symbols_with_averages(averaged: &[String], formula: &str) -> Vec<String> {
    let mut used = computation::formula_symbols(formula);
    let bases: Vec<String> = used
        .iter()
        .filter_map(|s| s.strip_suffix("_medio"))
        .filter(|b| averaged.iter().any(|a| a == b))
        .map(str::to_string)
        .collect();
    used.extend(bases);
    used
}

fn results_using(uses: &[(String, Vec<String>)], symbol: &str) -> Vec<String> {
    let mut found = vec![symbol.to_string()];
    loop {
        let before = found.len();
        for (result, used) in uses {
            if !found.contains(result) && used.iter().any(|s| found.contains(s)) {
                found.push(result.clone());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

fn check_no_cycle(
    def: &practices::PracticeDefinition,
    own: &str,
    input: &ResultInput,
) -> Result<(), AppError> {
    let symbol = input.symbol.trim();
    let mut edited = def.clone();
    if let Some(r) = edited.results.iter_mut().find(|r| r.symbol == own) {
        r.formula = input.formula.trim().to_string();
    }
    let averaged = edited.averaged_results();
    let mut excluded = results_using(&result_uses(&edited, &averaged), own);
    excluded.push(symbol.to_string());
    let Some(used) = symbols_with_averages(&averaged, input.formula.trim())
        .into_iter()
        .find(|s| excluded.contains(s))
    else {
        return Ok(());
    };
    Err(AppError::bad_request(if used == own || used == symbol {
        "Un mensurando no puede usarse a sí mismo en su fórmula.".to_string()
    } else {
        format!("La fórmula usa \"{used}\", que depende de este mensurando: se formaría un ciclo.")
    }))
}

fn existing_result_scope(
    views: &[ViewScope],
    uses: &[(String, Vec<String>)],
    averaged: &[String],
    symbol: &str,
) -> Vec<String> {
    let mut scope = views
        .iter()
        .filter(|v| v.results.iter().any(|r| r == symbol))
        .map(|v| v.scope.clone())
        .reduce(|mut all, here| {
            all.retain(|s| here.contains(s));
            all
        })
        .unwrap_or_else(|| union_scope(views));
    let excluded = results_using(uses, symbol);
    scope.retain(|s| {
        !excluded.contains(s)
            && !s.strip_suffix("_medio").is_some_and(|base| {
                excluded.iter().any(|e| e == base) && averaged.iter().any(|a| a == base)
            })
    });
    scope
}

fn require_title(title: &str) -> Result<(), AppError> {
    if title.trim().is_empty() {
        return Err(AppError::bad_request("Falta el titulo."));
    }
    Ok(())
}

pub(super) async fn create_part(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<practices::PartInput>,
) -> Result<Json<practices::PracticePart>, AppError> {
    require_manager(&state, &headers).await?;
    require_title(&input.title)?;
    let before = load_definition(&state, &id).await?;
    if before.determinations.is_some() {
        return Err(AppError::bad_request(
            "La práctica tiene determinaciones: quitalas antes de agregar partes.",
        ));
    }
    guard_change(&before, &with_new_part(&before), "agregar la parte")?;
    let mut created = practices::create_part(&state.pool, &id, &input).await?;
    let mut after = before;
    after.parts.push(created.clone());
    created.effective_kind = after.part_kind(&created).to_string();
    Ok(Json(created))
}

fn with_new_part(def: &practices::PracticeDefinition) -> practices::PracticeDefinition {
    let mut after = def.clone();
    after.parts.push(practices::PracticePart {
        practice_id: def.practice_id.clone(),
        position: i64::MAX,
        analysis_kind: def
            .parts
            .iter()
            .any(|p| p.analysis_kind.is_some())
            .then(|| "estadistico".into()),
        ..Default::default()
    });
    after
}

#[derive(Debug, Deserialize)]
pub(super) struct PartKindBody {
    analysis_kind: String,
}

fn with_part_kind(
    def: &practices::PracticeDefinition,
    part_id: &str,
    kind: &str,
) -> Option<practices::PracticeDefinition> {
    def.parts.iter().find(|p| p.id == part_id)?;
    let point_based = practices::is_point_based(Some(kind));
    let current = def.part_kinds();
    let mut after = def.clone();
    for (part, current) in after.parts.iter_mut().zip(current) {
        part.analysis_kind = Some(if part.id == part_id {
            kind.to_string()
        } else if point_based {
            "estadistico".into()
        } else {
            current
        });
    }
    Some(after.with_mirrored_kind())
}

fn parse_analysis_kind(raw: &str) -> Result<&str, AppError> {
    let kind = raw.trim();
    if ANALYSIS_KINDS.contains(&kind) {
        Ok(kind)
    } else {
        Err(AppError::bad_request(
            "analysis_kind debe ser estadistico, regresion_lineal o curva",
        ))
    }
}

pub(super) async fn set_part_kind(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<PartKindBody>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let kind = parse_analysis_kind(&body.analysis_kind)?;
    let before = load_definition(&state, &id).await?;
    if practices::is_point_based(Some(kind))
        && before
            .parts
            .iter()
            .any(|p| p.id == pid && p.determinations.is_some())
    {
        return Err(AppError::bad_request(DETERMINATIONS_ARE_STATISTICAL));
    }
    let after = with_part_kind(&before, &pid, kind)
        .ok_or_else(|| AppError::not_found("parte no encontrada"))?;
    guard_change(&before, &after, "cambiar el tipo de la parte")?;
    practices::save_part_kinds(&state.pool, &after, &pid).await?;
    Ok(Json(Health { status: "ok" }))
}

fn with_part_deleted(
    def: &practices::PracticeDefinition,
    part_id: &str,
) -> practices::PracticeDefinition {
    let mut after = def.clone();
    after.parts.retain(|p| p.id != part_id);
    for section in after
        .sections
        .iter_mut()
        .filter(|s| s.part_id.as_deref() == Some(part_id))
    {
        section.part_id = None;
    }
    after.with_mirrored_kind()
}

async fn move_guarded(
    pool: &sqlx::SqlitePool,
    list: practices::Orderable,
    practice_id: &str,
    item_id: &str,
    up: bool,
    action: &str,
) -> Result<(), AppError> {
    let mut tx = crate::db::begin_write(pool).await?;
    let not_found = || AppError::not_found("practica no encontrada");
    let before = practices::definition_in(&mut tx, practice_id)
        .await?
        .ok_or_else(not_found)?;
    match practices::move_item_in(&mut tx, list, practice_id, item_id, up).await? {
        None => return Err(AppError::not_found("elemento no encontrado en la practica")),
        Some(false) => return Ok(()),
        Some(true) => {}
    }
    let after = practices::definition_in(&mut tx, practice_id)
        .await?
        .ok_or_else(not_found)?;
    guard_change(&before, &after, action)?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn move_intermediate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, iid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    let list = practices::Orderable::Intermediates;
    move_in_list(&state, &headers, list, &id, &iid, body.up).await
}

pub(super) async fn move_point_result(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    let list = practices::Orderable::PointResults;
    move_in_list(&state, &headers, list, &id, &pid, body.up).await
}

pub(super) async fn move_aggregate(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, aid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    let list = practices::Orderable::Aggregates;
    move_in_list(&state, &headers, list, &id, &aid, body.up).await
}

pub(super) async fn update_part(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(input): Json<practices::PartInput>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    require_title(&input.title)?;
    if !practices::update_part(&state.pool, &id, &pid, &input).await? {
        return Err(AppError::not_found("parte no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn delete_part(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let after = with_part_deleted(&before, &pid);
    guard_change(&before, &after, "eliminar la parte")?;
    if !practices::delete_part_saving_kinds(&state.pool, &pid, &after).await? {
        return Err(AppError::not_found("parte no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn move_part(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, pid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let list = practices::Orderable::Parts;
    move_guarded(&state.pool, list, &id, &pid, body.up, "mover la parte").await?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn create_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<practices::SectionInput>,
) -> Result<Json<practices::PracticeSection>, AppError> {
    require_manager(&state, &headers).await?;
    require_title(&input.title)?;
    ensure_practice(&state, &id).await?;
    practices::create_section(&state.pool, &id, &input)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::bad_request("La parte no es de esta practica."))
}

pub(super) async fn update_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, sid)): Path<(String, String)>,
    Json(input): Json<practices::SectionInput>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    require_title(&input.title)?;
    let before = load_definition(&state, &id).await?;
    let part_id = input.part_id.clone().filter(|p| !p.is_empty());
    if let Some(part) = &part_id {
        if !before.parts.iter().any(|p| &p.id == part) {
            return Err(AppError::bad_request("La parte no es de esta practica."));
        }
    }
    let mut after = before.clone();
    if let Some(section) = after.sections.iter_mut().find(|s| s.id == sid) {
        section.part_id = part_id;
    }
    guard_change(&before, &after, "cambiar la parte de la sección")?;
    match practices::update_section(&state.pool, &id, &sid, &input).await? {
        None => Err(AppError::bad_request("La parte no es de esta practica.")),
        Some(false) => Err(AppError::not_found("seccion no encontrada")),
        Some(true) => Ok(Json(Health { status: "ok" })),
    }
}

pub(super) async fn delete_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, sid)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_manager(&state, &headers).await?;
    let before = load_definition(&state, &id).await?;
    let mut after = before.clone();
    after.sections.retain(|s| s.id != sid);
    guard_change(&before, &after, "eliminar la sección")?;
    if !practices::delete_section(&state.pool, &id, &sid).await? {
        return Err(AppError::not_found("seccion no encontrada"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn move_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, sid)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Health>, AppError> {
    move_in_list(
        &state,
        &headers,
        practices::Orderable::Sections,
        &id,
        &sid,
        body.up,
    )
    .await
}

#[derive(Debug, Deserialize)]
pub(super) struct SetSectionBody {
    #[serde(default)]
    section_id: Option<String>,
}

async fn set_section(
    state: &SharedState,
    headers: &HeaderMap,
    member: practices::SectionMember,
    practice_id: &str,
    member_id: &str,
    body: SetSectionBody,
) -> Result<Json<Health>, AppError> {
    require_manager(state, headers).await?;
    let section_id = body.section_id.as_deref().filter(|s| !s.is_empty());
    let before = load_definition(state, practice_id).await?;
    let exists = match member {
        practices::SectionMember::Quantity => before.quantities.iter().any(|q| q.id == member_id),
        practices::SectionMember::Result => before.results.iter().any(|r| r.id == member_id),
    };
    if !exists {
        return Err(AppError::not_found("elemento no encontrado en la practica"));
    }
    let mut after = before.clone();
    let symbol = match member {
        practices::SectionMember::Quantity => before
            .quantities
            .iter()
            .find(|q| q.id == member_id)
            .map(|q| &q.symbol),
        practices::SectionMember::Result => before
            .results
            .iter()
            .find(|r| r.id == member_id)
            .map(|r| &r.symbol),
    };
    if let Some(symbol) = symbol {
        for section in &mut after.sections {
            let members = match member {
                practices::SectionMember::Quantity => &mut section.quantities,
                practices::SectionMember::Result => &mut section.results,
            };
            members.retain(|m| m != symbol);
            if Some(section.id.as_str()) == section_id {
                members.push(symbol.clone());
            }
        }
    }
    guard_change(&before, &after, "asignar la sección")?;
    if !practices::set_member_section(&state.pool, practice_id, member, member_id, section_id)
        .await?
    {
        return Err(AppError::bad_request("La seccion no es de esta practica."));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_quantity_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, qid)): Path<(String, String)>,
    Json(body): Json<SetSectionBody>,
) -> Result<Json<Health>, AppError> {
    set_section(
        &state,
        &headers,
        practices::SectionMember::Quantity,
        &id,
        &qid,
        body,
    )
    .await
}

pub(super) async fn set_result_section(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, rid)): Path<(String, String)>,
    Json(body): Json<SetSectionBody>,
) -> Result<Json<Health>, AppError> {
    set_section(
        &state,
        &headers,
        practices::SectionMember::Result,
        &id,
        &rid,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn into_shared_section(def: &mut practices::PracticeDefinition, result: &str) {
        for section in &mut def.sections {
            section.results.retain(|r| r != result);
        }
        def.sections
            .iter_mut()
            .find(|s| s.part_id.is_none())
            .expect("la practica tiene una seccion compartida")
            .results
            .push(result.to_string());
    }

    #[test]
    fn validate_intermediate_checks_symbol_and_formula() {
        let qty = |symbol: &str| db::PracticeQuantity {
            id: format!("q-{symbol}"),
            practice_id: "p".into(),
            symbol: symbol.into(),
            name: symbol.into(),
            unit: "u".into(),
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
        };
        let def = practices::PracticeDefinition {
            description: String::new(),
            practice_id: "p".into(),
            status: "borrador".into(),
            analysis_kind: Some("regresion_lineal".into()),
            x_formula: None,
            y_formula: None,
            quantities: vec![qty("V"), qty("t")],
            results: vec![],
            curves: vec![],
            intermediates: vec![practices::PracticeIntermediate {
                id: "i1".into(),
                practice_id: "p".into(),
                position: 0,
                symbol: "Q".into(),
                name: "Q".into(),
                unit: "u".into(),
                formula: "V/t".into(),
                show_live: false,
                on_means: false,
            }],
            point_results: vec![],
            aggregates: vec![],
            parts: vec![],
            sections: vec![],
            display_symbols: Default::default(),
            current_version: None,
            determinations: None,
            expansion: None,
            compatibility: None,
            regression: None,
        };
        let input = |symbol: &str, formula: &str| IntermediateInput {
            display_symbol: None,
            symbol: symbol.into(),
            name: "x".into(),
            unit: "u".into(),
            formula: formula.into(),
            show_live: false,
            on_means: false,
        };

        assert!(validate_intermediate(&def, &input("pi", "V*2"), None).is_err());
        assert!(validate_intermediate(&def, &input("Re", "V*zzz"), None).is_err());
        assert!(validate_intermediate(&def, &input("Re", "Q*V"), None).is_ok());
        assert!(validate_intermediate(&def, &input("Q", "Q*2"), Some("i1")).is_err());
    }

    #[test]
    fn validate_aggregate_checks_symbols_endpoints_and_order() {
        let h = db::PracticeQuantity {
            id: "q-h".into(),
            practice_id: "p".into(),
            symbol: "h".into(),
            name: "h".into(),
            unit: "u".into(),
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
        };
        let mut c = h.clone();
        c.id = "q-c".into();
        c.symbol = "c".into();
        c.per_point = false;
        let agg = |id: &str, symbol: &str, position: i64| practices::PracticeAggregate {
            id: id.into(),
            practice_id: "p".into(),
            position,
            symbol: symbol.into(),
            name: symbol.into(),
            unit: "".into(),
            formula: "slope".into(),
            is_final: false,
            has_uncertainty: true,
        };
        let def = practices::PracticeDefinition {
            description: String::new(),
            practice_id: "p".into(),
            status: "borrador".into(),
            analysis_kind: Some("regresion_lineal".into()),
            x_formula: None,
            y_formula: None,
            quantities: vec![h.clone(), c],
            results: vec![db::PracticeResult {
                id: "r-m".into(),
                practice_id: "p".into(),
                position: 0,
                symbol: "m".into(),
                name: "m".into(),
                unit: "u".into(),
                formula: "slope".into(),
                tolerance: None,
                is_final: false,
                has_uncertainty: true,
                ..Default::default()
            }],
            curves: vec![],
            intermediates: vec![practices::PracticeIntermediate {
                id: "i1".into(),
                practice_id: "p".into(),
                position: 0,
                symbol: "Q".into(),
                name: "Q".into(),
                unit: "u".into(),
                formula: "h".into(),
                show_live: false,
                on_means: false,
            }],
            point_results: vec![],
            aggregates: vec![agg("a0", "Re_max", 0), agg("a1", "Re_min", 1)],
            parts: vec![],
            sections: vec![],
            display_symbols: Default::default(),
            current_version: None,
            determinations: None,
            expansion: None,
            compatibility: None,
            regression: None,
        };
        let input = |symbol: &str, formula: &str| AggregateInput {
            display_symbol: None,
            symbol: symbol.into(),
            name: "x".into(),
            unit: "".into(),
            formula: formula.into(),
            is_final: false,
            has_uncertainty: true,
        };

        assert!(validate_aggregate(
            &def,
            &input("Re_medio", "c + m + slope + h_first - h_last + Q_first2"),
            None
        )
        .is_ok());
        assert!(validate_aggregate(&def, &input("pi", "slope"), None).is_err());
        assert!(validate_aggregate(&def, &input("Re_medio", "zzz"), None).is_err());
        assert!(validate_aggregate(&def, &input("Re_medio", "h"), None).is_err());
        assert!(validate_aggregate(&def, &input("Re_medio", "(Re_max + Re_min)/2"), None).is_ok());
        assert!(validate_aggregate(&def, &input("Re_max", "Re_max + 1"), Some("a0")).is_err());
        assert!(validate_aggregate(&def, &input("Re_max", "Re_min + 1"), Some("a0")).is_err());
        assert!(validate_aggregate(&def, &input("Re_min", "Re_max + 1"), Some("a1")).is_ok());
    }

    #[test]
    fn validate_symbol_format_accepts_valid_and_rejects_invalid() {
        assert!(validate_symbol_format("T").is_ok());
        assert!(validate_symbol_format("tau").is_ok());
        assert!(validate_symbol_format("V_g").is_ok());
        assert!(validate_symbol_format("_priv").is_ok());
        assert!(validate_symbol_format("R1").is_ok());
        assert!(validate_symbol_format("").is_err());
        assert!(validate_symbol_format("  ").is_err());
        assert!(validate_symbol_format("2R").is_err());
        assert!(validate_symbol_format("a b").is_err());
        assert!(validate_symbol_format("a+b").is_err());
        assert!(validate_symbol_format("a.b").is_err());
        assert!(validate_symbol_format("T__1").is_err());
        assert!(validate_symbol_format("__x").is_err());
    }

    #[test]
    fn validate_display_symbol_limits_the_length_after_trimming() {
        assert!(validate_display_symbol(&None).is_ok());
        assert!(validate_display_symbol(&Some(format!(" {} ", "x".repeat(40)))).is_ok());
        assert!(validate_display_symbol(&Some("x".repeat(41))).is_err());
    }

    #[test]
    fn validate_quantity_checks_label_and_input() {
        let timed = |is_given: bool, quantity: &str, widget: &str| QuantityInput {
            symbol: "t".into(),
            name: "Tiempo".into(),
            unit: "s".into(),
            quantity: Some(quantity.into()),
            is_given,
            input_widget: Some(widget.into()),
            ..Default::default()
        };
        assert!(validate_quantity(&timed(false, "tiempo", "cronometro")).is_ok());
        assert!(validate_quantity(&timed(false, " Tiempo ", "cronometro")).is_ok());
        let in_unit = |unit: &str, widget: &str| {
            validate_quantity(&QuantityInput {
                unit: unit.into(),
                ..timed(false, "tiempo", widget)
            })
        };
        for unit in ["s", "ms", "min"] {
            assert!(in_unit(unit, "cronometro").is_ok(), "{unit}");
        }
        for unit in ["m", "kg", "", " ", "div"] {
            assert_eq!(
                in_unit(unit, "cronometro").unwrap_err().message(),
                "El cronómetro necesita una unidad de tiempo, por ejemplo s, ms o min.",
                "{unit:?}"
            );
            assert!(in_unit(unit, "teclado").is_ok(), "{unit:?}");
        }
        let fixed = |has_uncertainty: bool, default_u: Option<f64>| QuantityInput {
            symbol: "g".into(),
            name: "Gravedad".into(),
            is_given: true,
            has_uncertainty,
            fixed: true,
            default_value: Some(Some(9.8)),
            default_u: Some(default_u),
            ..Default::default()
        };
        assert!(validate_quantity(&fixed(true, Some(0.1))).is_ok());
        assert!(validate_quantity(&fixed(false, None)).is_ok());
        assert!(validate_quantity(&fixed(true, None)).is_err());
        assert!(validate_quantity(&fixed(true, Some(-0.1))).is_err());
        assert!(validate_quantity(&QuantityInput {
            fixed: false,
            ..fixed(true, Some(-0.1))
        })
        .is_err());
        assert!(validate_quantity(&QuantityInput {
            default_value: Some(None),
            ..fixed(true, Some(0.1))
        })
        .is_err());
        assert!(validate_quantity(&QuantityInput {
            is_given: false,
            ..fixed(true, Some(0.1))
        })
        .is_err());
        assert!(validate_quantity(&QuantityInput {
            slot_count: Some(3),
            ..fixed(true, Some(0.1))
        })
        .is_err());
        assert!(validate_quantity(&QuantityInput {
            per_determination: true,
            ..fixed(true, Some(0.1))
        })
        .is_err());
        assert!(validate_quantity(&timed(false, "longitud", "teclado")).is_ok());
        assert!(validate_quantity(&timed(false, "longitud", "cronometro")).is_err());
        assert!(validate_quantity(&timed(true, "tiempo", "cronometro")).is_err());
        assert!(validate_quantity(&timed(false, "tiempo", "ranura")).is_err());
        assert!(validate_quantity(&QuantityInput {
            input_widget: None,
            ..timed(false, "longitud", "teclado")
        })
        .is_ok());
        for mode in practices::LABEL_MODES {
            assert!(validate_quantity(&QuantityInput {
                label_mode: Some(mode.into()),
                ..timed(false, "tiempo", "teclado")
            })
            .is_ok());
        }
        assert!(validate_quantity(&QuantityInput {
            label_mode: Some("otro".into()),
            ..timed(false, "tiempo", "teclado")
        })
        .is_err());
        let replicas = |per_point, repeated, is_given| QuantityInput {
            replicas_per_point: Some(3),
            per_point,
            repeated,
            is_given,
            ..timed(false, "tiempo", "teclado")
        };
        assert!(validate_quantity(&replicas(true, true, false)).is_ok());
        assert!(validate_quantity(&replicas(false, true, false)).is_err());
        assert!(validate_quantity(&replicas(true, false, false)).is_err());
        assert!(validate_quantity(&replicas(true, true, true)).is_err());
        for n in [0, -3] {
            assert!(validate_quantity(&QuantityInput {
                replicas_per_point: Some(n),
                ..replicas(true, true, false)
            })
            .is_err());
        }
        let without_u = |is_given| QuantityInput {
            has_uncertainty: false,
            ..timed(is_given, "longitud", "teclado")
        };
        assert!(validate_quantity(&without_u(true)).is_ok());
        assert!(validate_quantity(&without_u(false)).is_err());
    }

    #[test]
    fn only_averaged_results_can_collide_with_medio() {
        let result = |symbol: &str, formula: &str| crate::db::PracticeResult {
            id: symbol.into(),
            symbol: symbol.into(),
            formula: formula.into(),
            ..Default::default()
        };
        let def = |extra: &str| practices::PracticeDefinition {
            determinations: Some(practices::Determinations {
                count: 2,
                label: "Medida".into(),
                average: true,
                display: Default::default(),
            }),
            quantities: vec![crate::db::PracticeQuantity {
                symbol: "T".into(),
                per_determination: true,
                ..Default::default()
            }],
            results: vec![result("g", "1/T"), result("doble", "2"), result(extra, "3")],
            ..Default::default()
        };
        let collisions = |d: &practices::PracticeDefinition| {
            determination_problems(d)
                .into_iter()
                .filter(|p| p.check == "el promedio de")
                .count()
        };
        assert_eq!(collisions(&def("doble_medio")), 0);
        assert_eq!(collisions(&def("g_medio")), 1);
    }

    #[test]
    fn averages_can_be_used_in_formulas_without_cycles() {
        let result = |symbol: &str, formula: &str| crate::db::PracticeResult {
            id: symbol.into(),
            symbol: symbol.into(),
            name: symbol.into(),
            formula: formula.into(),
            ..Default::default()
        };
        let def = |average: bool, g: &str| practices::PracticeDefinition {
            determinations: Some(practices::Determinations {
                count: 2,
                label: "Medida".into(),
                average,
                display: Default::default(),
            }),
            quantities: vec![crate::db::PracticeQuantity {
                symbol: "T".into(),
                per_determination: true,
                ..Default::default()
            }],
            results: vec![result("g", g), result("rel", "g_medio/2")],
            ..Default::default()
        };
        assert!(result_scope(&def(true, "1/T")).contains(&"g_medio".to_string()));
        let views = view_scopes(&def(true, "1/T"));
        let averaged_def = def(true, "1/T");
        let averaged = averaged_def.averaged_results();
        let uses = result_uses(&averaged_def, &averaged);
        assert!(
            !existing_result_scope(&views, &uses, &averaged, "g").contains(&"g_medio".to_string())
        );
        assert!(
            existing_result_scope(&views, &uses, &averaged, "rel").contains(&"g_medio".to_string())
        );
        assert!(!result_scope(&def(false, "1/T")).contains(&"g_medio".to_string()));
        let rel_problems = |d: &practices::PracticeDefinition| {
            formula_problems(d)
                .into_iter()
                .filter(|(element, _)| element == "el mensurando rel")
                .count()
        };
        assert_eq!(rel_problems(&def(true, "1/T")), 0);
        assert_eq!(rel_problems(&def(false, "1/T")), 1);
        let cyclic = def(true, "rel/T");
        assert_eq!(cycle_problems(&cyclic).len(), 2);
        let input = ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: "g".into(),
            name: "g".into(),
            unit: String::new(),
            formula: "rel/T".into(),
            tolerance: None,
            is_final: false,
            has_uncertainty: true,
        };
        assert!(check_no_cycle(&def(true, "1/T"), "g", &input).is_err());
        assert!(
            check_no_cycle(&def(true, "2"), "g", &input).is_err(),
            "g deja de ser constante con esta edición y rel*T forma un ciclo por g_medio"
        );

        let plain = practices::PracticeDefinition {
            quantities: vec![crate::db::PracticeQuantity {
                symbol: "x_medio".into(),
                ..Default::default()
            }],
            results: vec![result("x", "2*x_medio")],
            ..Default::default()
        };
        assert!(cycle_problems(&plain).is_empty());
        let plain_with_y = practices::PracticeDefinition {
            results: vec![result("y", "1"), result("x", "y + x_medio")],
            ..plain.clone()
        };
        let plain_averaged = plain_with_y.averaged_results();
        assert!(existing_result_scope(
            &view_scopes(&plain_with_y),
            &result_uses(&plain_with_y, &plain_averaged),
            &plain_averaged,
            "y"
        )
        .contains(&"x_medio".to_string()));
        let input = ResultInput {
            symbol: "x".into(),
            formula: "2*x_medio".into(),
            ..input
        };
        assert!(check_no_cycle(&plain, "x", &input).is_ok());
    }

    #[test]
    fn replicas_per_point_need_a_series_practice() {
        let input = QuantityInput {
            symbol: "x".into(),
            name: "x".into(),
            repeated: true,
            replicas_per_point: Some(3),
            ..Default::default()
        };
        let def = |kind: &str| practices::PracticeDefinition {
            analysis_kind: Some(kind.into()),
            ..Default::default()
        };
        assert!(validate_quantity_in(&def("regresion_lineal"), &input, None).is_ok());
        assert!(validate_quantity_in(&def("curva"), &input, None).is_ok());
        assert!(validate_quantity_in(&def("estadistico"), &input, None).is_err());
    }

    #[tokio::test]
    async fn replicas_per_point_follow_the_quantity_part() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let quantity_in = |part: &str| {
            let symbol = cc
                .quantities
                .iter()
                .find(|q| cc.quantity_part(&q.symbol) == Some(part) && !q.is_given)
                .unwrap();
            symbol.id.clone()
        };
        let input = QuantityInput {
            symbol: "x".into(),
            name: "x".into(),
            repeated: true,
            replicas_per_point: Some(3),
            ..Default::default()
        };
        let curve = quantity_in("p2-cc-potencia");
        let stat = quantity_in("p2-cc-serie");
        assert!(validate_quantity_in(&cc, &input, Some(&curve)).is_ok());
        assert!(validate_quantity_in(&cc, &input, Some(&stat)).is_err());
    }

    #[test]
    fn replicas_without_a_part_need_some_series_part() {
        let part = |id: &str, kind: Option<&str>| practices::PracticePart {
            id: id.into(),
            analysis_kind: kind.map(Into::into),
            ..Default::default()
        };
        let def = |kinds: [Option<&str>; 2]| practices::PracticeDefinition {
            analysis_kind: Some("regresion_lineal".into()),
            parts: vec![part("a", kinds[0]), part("b", kinds[1])],
            ..Default::default()
        };
        let input = QuantityInput {
            symbol: "x".into(),
            name: "x".into(),
            repeated: true,
            replicas_per_point: Some(3),
            ..Default::default()
        };
        let stat = Some("estadistico");
        assert!(validate_quantity_in(&def([stat, stat]), &input, None).is_err());
        assert!(validate_quantity_in(&def([stat, Some("regresion_lineal")]), &input, None).is_ok());
    }

    #[test]
    fn replicas_are_judged_on_the_practice_after_the_edit() {
        let quantity = |id: &str, per_point: bool| db::PracticeQuantity {
            id: id.into(),
            symbol: id.into(),
            name: id.into(),
            per_point,
            has_uncertainty: true,
            ..Default::default()
        };
        let before = practices::PracticeDefinition {
            analysis_kind: Some("curva".into()),
            parts: ["p1", "p2"]
                .map(|id| practices::PracticePart {
                    id: id.into(),
                    ..Default::default()
                })
                .to_vec(),
            sections: [("s1", "p1", "a"), ("s2", "p2", "b")]
                .map(|(id, part, symbol)| practices::PracticeSection {
                    id: id.into(),
                    part_id: Some(part.into()),
                    quantities: vec![symbol.into()],
                    ..Default::default()
                })
                .to_vec(),
            quantities: vec![quantity("a", false), quantity("b", false)],
            ..Default::default()
        };
        let input = QuantityInput {
            symbol: "b".into(),
            name: "b".into(),
            repeated: true,
            per_point: true,
            replicas_per_point: Some(3),
            ..Default::default()
        };
        let after = with_updated_quantity(&before, "b", &input).unwrap();
        assert!(validate_quantity_in(&before, &input, Some("b")).is_err());
        assert!(validate_quantity_in(&after, &input, Some("b")).is_ok());
    }

    #[test]
    fn a_new_problem_on_an_already_broken_quantity_is_still_caught() {
        let quantity = |slot_count: Option<i64>, has_uncertainty: bool| db::PracticeQuantity {
            id: "q".into(),
            symbol: "h".into(),
            name: "Altura".into(),
            is_given: false,
            has_uncertainty,
            slot_count,
            ..Default::default()
        };
        let def = |q| practices::PracticeDefinition {
            quantities: vec![q],
            ..Default::default()
        };
        let before = def(quantity(Some(3), true));
        let after = def(quantity(None, false));
        assert!(guard_change(&before, &after, "probar").is_err());
        assert!(guard_change(&before, &before, "probar").is_ok());
    }

    #[test]
    fn a_series_with_replicas_can_become_statistical() {
        let def = |kind: &str| practices::PracticeDefinition {
            analysis_kind: Some(kind.into()),
            quantities: vec![db::PracticeQuantity {
                id: "q".into(),
                symbol: "x".into(),
                name: "x".into(),
                repeated: true,
                per_point: true,
                has_uncertainty: true,
                replicas_per_point: Some(3),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(guard_change(&def("regresion_lineal"), &def("estadistico"), "probar").is_ok());
    }

    #[test]
    fn validate_quantity_allows_dimensionless_unit() {
        let q = |unit: &str| QuantityInput {
            display_symbol: None,
            symbol: "kp".into(),
            name: "Factor geometrico".into(),
            unit: unit.into(),
            repeated: false,
            quantity: Some("adimensional".into()),
            is_given: false,
            replicas_per_point: None,
            per_point: false,
            has_uncertainty: true,
            optional: false,
            default_value: None,
            slot_count: None,
            ..Default::default()
        };
        assert!(validate_quantity(&q("")).is_ok());
        assert!(validate_quantity(&q("   ")).is_ok());
        assert!(validate_quantity(&q("m")).is_ok());
        assert!(validate_quantity(&QuantityInput {
            symbol: "".into(),
            ..q("")
        })
        .is_err());
        assert!(validate_quantity(&QuantityInput {
            name: "  ".into(),
            ..q("")
        })
        .is_err());
        for (n, ok) in [(0, false), (-3, false), (1, true), (9, true)] {
            let input = QuantityInput {
                slot_count: Some(n),
                is_given: true,
                ..q("cm")
            };
            assert_eq!(validate_quantity(&input).is_ok(), ok, "slot_count = {n}");
        }
        assert!(validate_quantity(&QuantityInput {
            slot_count: Some(9),
            ..q("cm")
        })
        .is_err());
    }

    #[test]
    fn validate_result_allows_dimensionless_unit() {
        let def = practices::PracticeDefinition {
            description: String::new(),
            practice_id: "p".into(),
            status: "borrador".into(),
            analysis_kind: Some("regresion_lineal".into()),
            x_formula: None,
            y_formula: None,
            quantities: vec![],
            results: vec![],
            curves: vec![],
            intermediates: vec![],
            point_results: vec![],
            aggregates: vec![],
            parts: vec![],
            sections: vec![],
            display_symbols: Default::default(),
            current_version: None,
            determinations: None,
            expansion: None,
            compatibility: None,
            regression: None,
        };
        let r = |unit: &str| ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: "M_medio".into(),
            name: "Coeficiente medio".into(),
            unit: unit.into(),
            formula: "slope".into(),
            tolerance: None,
            is_final: false,
            has_uncertainty: true,
        };
        assert!(validate_result(&def, &r("")).is_ok());
        assert!(validate_result(&def, &r("   ")).is_ok());
        assert!(validate_result(&def, &r("Pa.s")).is_ok());
        assert!(validate_result(
            &def,
            &ResultInput {
                formula: "".into(),
                ..r("")
            }
        )
        .is_err());
    }

    #[test]
    fn unit_warnings_flag_only_unrecognized_units_and_do_not_block_publishing() {
        let quantity = |symbol: &str, unit: &str| db::PracticeQuantity {
            id: format!("id-{symbol}"),
            symbol: symbol.into(),
            unit: unit.into(),
            ..Default::default()
        };
        let def = practices::PracticeDefinition {
            quantities: vec![
                quantity("a", "div"),
                quantity("b", "cm"),
                quantity("c", ""),
                quantity("d", "pH"),
                quantity("e", "% m/m"),
            ],
            results: vec![
                db::PracticeResult {
                    id: "id-r".into(),
                    symbol: "r".into(),
                    unit: "cuentas/s".into(),
                    is_final: true,
                    ..Default::default()
                },
                db::PracticeResult {
                    id: "id-paso".into(),
                    symbol: "paso".into(),
                    unit: "cuentas/s".into(),
                    ..Default::default()
                },
            ],
            intermediates: vec![practices::PracticeIntermediate {
                id: "id-i".into(),
                symbol: "i".into(),
                unit: "div".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let warnings = unit_warnings(&def);
        let flagged: Vec<_> = warnings.iter().map(|w| w.id.as_deref()).collect();
        assert_eq!(flagged, [Some("id-a"), Some("id-r")]);
        assert!(warnings.iter().all(|w| w.warning));
        assert!(
            warnings[0].message.contains("\"div\""),
            "{}",
            warnings[0].message
        );
        assert!(!publish_problems(&def)
            .iter()
            .any(|p| p.contains("no se reconoce")));
    }

    #[test]
    fn dimension_warnings_compare_with_the_declared_unit_and_do_not_block_publishing() {
        let quantity = |symbol: &str, unit: &str| db::PracticeQuantity {
            id: format!("id-{symbol}"),
            symbol: symbol.into(),
            unit: unit.into(),
            ..Default::default()
        };
        let result = |symbol: &str, unit: &str, formula: &str| db::PracticeResult {
            id: format!("id-{symbol}"),
            symbol: symbol.into(),
            unit: unit.into(),
            formula: formula.into(),
            ..Default::default()
        };
        let def = practices::PracticeDefinition {
            analysis_kind: Some("estadistico".into()),
            quantities: vec![
                quantity("L", "cm"),
                quantity("T", "s"),
                quantity("c", "div"),
                quantity("v_at_0", "m"),
            ],
            results: vec![
                result("g", "m/s2", "4*pi^2*L/T^2"),
                result("Lm", "s", "L_at_T_max + L_first"),
                result("v", "m/s2", "L/T"),
                result("s", "m", "L + T"),
                result("k", "", "math::ln(T)"),
                result("n", "", "c/L"),
                result("g0", "m/s2", "9.81"),
                result("p", "", "2^L"),
                result("Vm", "s", "v_at_0_at_T_max"),
                result("Vf", "m", "v_at_0_first"),
            ],
            y_formula: Some("math::ln(T)".into()),
            ..Default::default()
        };
        assert!(dimension_warnings(&def).iter().all(|w| w.kind != "axes"));
        let def = practices::PracticeDefinition {
            analysis_kind: Some("regresion_lineal".into()),
            ..def
        };
        let warnings = dimension_warnings(&def);
        assert_eq!(
            (
                warnings[0].kind,
                warnings[0].id.as_deref(),
                warnings[0].message.as_str()
            ),
            (
                "axes",
                None,
                "el ajuste lineal (eje y): el argumento de ln no es adimensional (s)."
            )
        );
        let warnings = &warnings[1..];
        let by: Vec<_> = warnings
            .iter()
            .map(|w| (w.id.as_deref().unwrap(), w.message.as_str()))
            .collect();
        assert_eq!(
            by,
            [
                (
                    "id-Lm",
                    "el mensurando Lm: la fórmula da m y la unidad declarada (s) es s."
                ),
                (
                    "id-v",
                    "el mensurando v: la fórmula da m·s⁻¹ y la unidad declarada (m/s2) es m·s⁻²."
                ),
                (
                    "id-s",
                    "el mensurando s: la fórmula suma o resta términos con dimensiones distintas (m y s)."
                ),
                (
                    "id-k",
                    "el mensurando k: el argumento de ln no es adimensional (s)."
                ),
                ("id-p", "el mensurando p: el exponente no es adimensional (m)."),
                (
                    "id-Vm",
                    "el mensurando Vm: la fórmula da m y la unidad declarada (s) es s."
                ),
            ]
        );
        assert!(warnings.iter().all(|w| w.warning && w.kind == "result"));
        let curve = practices::PracticeDefinition {
            analysis_kind: Some("curva".into()),
            curves: vec![practices::PracticeCurve {
                id: "id-c".into(),
                x_formula: "L".into(),
                y_formula: "L + T".into(),
                ..Default::default()
            }],
            ..def.clone()
        };
        let on_curve: Vec<_> = dimension_warnings(&curve)
            .into_iter()
            .filter(|w| w.kind == "curve")
            .map(|w| (w.id, w.message))
            .collect();
        assert_eq!(
            on_curve,
            [(
                Some("id-c".to_string()),
                "la curva L + T vs L (eje y): la fórmula suma o resta términos con dimensiones distintas (m y s)."
                    .to_string()
            )]
        );
        assert!(!publish_problems(&def)
            .iter()
            .any(|p| p.contains("la fórmula da")
                || p.contains("suma o resta")
                || p.contains("argumento de")));
    }

    #[tokio::test]
    async fn a_point_result_that_mixes_the_line_and_the_axes_warns_in_the_editor() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let warned = |id: &'static str| {
            let pool = pool.clone();
            async move {
                let def = practices::definition(&pool, id).await.unwrap().unwrap();
                line_correlation_warnings(&def)
            }
        };
        let fluidos = warned("fluidos-1").await;
        assert_eq!(fluidos.len(), 1);
        assert!(fluidos[0].warning && fluidos[0].kind == "pointResult");
        assert!(
            fluidos[0].message.contains("(V, t)"),
            "{}",
            fluidos[0].message
        );
        assert!(warned("viscosidad").await[0].message.contains("(R, t)"));
        assert!(warned("p1-estadistica").await.is_empty());
        let mut def = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        assert!(warned("fluidos-2").await.is_empty());
        let aggregate = |symbol: &str, formula: &str| practices::PracticeAggregate {
            id: format!("ag-{symbol}"),
            symbol: symbol.into(),
            formula: formula.into(),
            ..Default::default()
        };
        def.aggregates = vec![
            aggregate("a1", "slope*V_first"),
            aggregate("a2", "2*a1"),
            aggregate("a3", "rho*2"),
        ];
        let on_aggregates: Vec<_> = line_correlation_warnings(&def)
            .into_iter()
            .filter(|w| w.kind == "aggregate")
            .map(|w| w.id.unwrap())
            .collect();
        assert_eq!(on_aggregates, ["ag-a1", "ag-a2"]);
        assert!(!publish_problems(&def)
            .iter()
            .any(|p| p.contains("ejes que también usa")));
    }

    #[tokio::test]
    async fn seeded_practices_only_warn_about_div() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        for practice in db::practices(&pool).await.unwrap() {
            let def = practices::definition(&pool, &practice.id)
                .await
                .unwrap()
                .unwrap();
            for w in unit_warnings(&def) {
                assert!(
                    w.message.contains("\"div\""),
                    "{}: {}",
                    practice.id,
                    w.message
                );
            }
            let dimensional: Vec<_> = dimension_warnings(&def)
                .into_iter()
                .map(|w| w.message)
                .collect();
            assert!(dimensional.is_empty(), "{}: {dimensional:?}", practice.id);
        }
        for (practice, symbol) in [("p1-estadistica", "g"), ("fluidos-1", "mu")] {
            let mut def = practices::definition(&pool, practice)
                .await
                .unwrap()
                .unwrap();
            let r = def.results.iter_mut().find(|r| r.symbol == symbol).unwrap();
            r.unit = "s".into();
            let warnings = dimension_warnings(&def);
            assert!(
                warnings.iter().any(|w| w.message.contains("la fórmula da")),
                "{practice}: {:?}",
                warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn check_compare_needs_a_quantity_of_the_view_with_the_same_unit() {
        let def = practices::PracticeDefinition {
            quantities: vec![db::PracticeQuantity {
                symbol: "V".into(),
                unit: "V".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let r = |compare_with: &str, unit: &str| db::PracticeResult {
            symbol: "V_t".into(),
            unit: unit.into(),
            compare_with: compare_with.into(),
            ..Default::default()
        };
        assert!(check_compare(&def, &r("", "V")).is_ok());
        assert!(check_compare(&def, &r("V", " V ")).is_ok());
        assert!(check_compare(&def, &r("W", "V")).is_err());
        assert!(check_compare(&def, &r("V", "mV")).is_ok());
        let celsius = practices::PracticeDefinition {
            quantities: vec![db::PracticeQuantity {
                symbol: "T".into(),
                unit: "°C".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(check_compare(&celsius, &r("T", "K")).is_err());
        assert!(check_compare(&def, &r("V", "")).is_err());
        let error = check_compare(&def, &r("V", "g")).unwrap_err();
        assert!(
            error.message().contains("unidades compatibles"),
            "{}",
            error.message()
        );
    }

    #[tokio::test]
    async fn seeded_formulas_pass_validation() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        for practice in db::practices(&pool).await.unwrap() {
            let def = practices::definition(&pool, &practice.id)
                .await
                .unwrap()
                .unwrap();
            let problems = formula_problems(&def);
            assert!(problems.is_empty(), "{}: {problems:?}", def.practice_id);
        }
    }

    #[tokio::test]
    async fn edits_wait_only_for_the_same_practice() {
        let present = |id: &str| practice_locks().contains_key(id);
        let held = PracticeLock::new("lock-a");
        let guard = held.mutex().lock().await;
        let same = PracticeLock::new("lock-a");
        assert!(same.mutex().try_lock().is_err());
        let other = PracticeLock::new("lock-b");
        assert!(other.mutex().try_lock().is_ok());
        drop(other);
        assert!(!present("lock-b"));
        drop(guard);
        drop(same);
        assert!(present("lock-a"));
        drop(held);
        assert!(!present("lock-a"));
    }

    #[tokio::test]
    async fn a_cancelled_edit_frees_its_lock_entry() {
        let held = PracticeLock::new("lock-cancel");
        let guard = held.mutex().lock().await;
        let (waiting, waiter_ready) = tokio::sync::oneshot::channel::<()>();
        let waiter = tokio::spawn(async {
            let lock = PracticeLock::new("lock-cancel");
            let _ = waiting.send(());
            let _guard = lock.mutex().lock().await;
        });
        waiter_ready.await.unwrap();
        assert_eq!(
            practice_locks()
                .get("lock-cancel")
                .map(std::sync::Arc::strong_count),
            Some(3)
        );
        waiter.abort();
        assert!(waiter.await.unwrap_err().is_cancelled());
        drop(guard);
        drop(held);
        assert!(!practice_locks().contains_key("lock-cancel"));
    }

    #[tokio::test]
    async fn an_edit_route_without_an_id_fails_instead_of_skipping_the_lock() {
        use tower::ServiceExt;
        let (pool, dir) = crate::computation::tests::setup().await;
        let state = crate::routes::tests::test_state(pool, &dir);
        let app = axum::Router::new()
            .route(
                "/practices/{practice_id}/x",
                axum::routing::post(|| async { "sin lock" }),
            )
            .route_layer(axum::middleware::from_fn_with_state(
                state.clone(),
                serialize_practice_edits,
            ))
            .with_state(state);
        let request = axum::http::Request::post("/practices/p1/x")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    async fn session_token(pool: &sqlx::SqlitePool, role: &str) -> String {
        crate::db::seed_academic(pool).await.unwrap();
        let (user_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE role = ?1 LIMIT 1")
            .bind(role)
            .fetch_one(pool)
            .await
            .unwrap();
        let token = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now();
        sqlx::query(
            "INSERT INTO sessions (token, user_id, created_at, expires_at) \
             VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(&token)
        .bind(user_id)
        .bind(now)
        .bind(now + chrono::Duration::hours(1))
        .execute(pool)
        .await
        .unwrap();
        token
    }

    #[tokio::test]
    async fn the_edit_lock_waits_for_a_teacher_and_a_complete_body() {
        use tower::ServiceExt;
        let (pool, dir) = crate::computation::tests::setup().await;
        let state = crate::routes::tests::test_state(pool.clone(), &dir);
        let student = session_token(&pool, "estudiante").await;
        let teacher = session_token(&pool, "docente").await;
        let request = |token: Option<&str>, body: axum::body::Body| {
            let mut builder = axum::http::Request::post("/practices/p3-relajacion/quantities")
                .header("content-type", "application/json");
            if let Some(token) = token {
                builder = builder.header("cookie", format!("quantify_session={token}"));
            }
            builder.body(body).unwrap()
        };
        let endless = || {
            axum::body::Body::from_stream(futures_util::stream::pending::<
                Result<Vec<u8>, std::io::Error>,
            >())
        };
        let app = super::super::practice_edit_routes(state.clone()).with_state(state);
        let wait = std::time::Duration::from_secs(5);
        for (token, status) in [
            (None, axum::http::StatusCode::UNAUTHORIZED),
            (Some(student.as_str()), axum::http::StatusCode::FORBIDDEN),
        ] {
            let response =
                tokio::time::timeout(wait, app.clone().oneshot(request(token, endless())))
                    .await
                    .expect("no debía esperar el cuerpo")
                    .unwrap();
            assert_eq!(response.status(), status);
        }
        let too_big = axum::body::Body::from(vec![b' '; 3 * 1024 * 1024]);
        let response = app
            .clone()
            .oneshot(request(Some(&teacher), too_big))
            .await
            .unwrap();
        assert_eq!(response.status(), axum::http::StatusCode::PAYLOAD_TOO_LARGE);
        let (polled, body_polled) = tokio::sync::oneshot::channel::<()>();
        let body = futures_util::stream::once(async move {
            let _ = polled.send(());
            std::future::pending::<Result<Vec<u8>, std::io::Error>>().await
        });
        let pending =
            tokio::spawn(app.oneshot(request(Some(&teacher), axum::body::Body::from_stream(body))));
        tokio::time::timeout(wait, body_polled)
            .await
            .expect("el middleware debía empezar a leer el cuerpo")
            .unwrap();
        let lock = PracticeLock::new("p3-relajacion");
        assert!(lock.mutex().try_lock().is_ok());
        pending.abort();
    }

    #[tokio::test]
    async fn every_list_moves_through_the_guard() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let practice = "p3-relajacion";
        let def = practices::definition(&pool, practice)
            .await
            .unwrap()
            .unwrap();
        let quantity = def.quantities[1].id.clone();
        let section = def.sections[1].id.clone();
        for (list, id) in [
            (practices::Orderable::Quantities, &quantity),
            (practices::Orderable::Sections, &section),
        ] {
            move_guarded(&pool, list, practice, id, true, "cambiar el orden")
                .await
                .unwrap();
        }
        let after = practices::definition(&pool, practice)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(after.quantities[0].id, quantity);
        assert_eq!(after.sections[0].id, section);
    }

    #[tokio::test]
    async fn moving_an_aggregate_above_what_it_uses_is_rejected() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let def = practices::definition(&pool, "fluidos-2")
            .await
            .unwrap()
            .unwrap();
        let id_of = |symbol: &str| {
            def.aggregates
                .iter()
                .find(|a| a.symbol == symbol)
                .unwrap()
                .id
                .clone()
        };
        let list = practices::Orderable::Aggregates;
        let order = || async {
            let def = practices::definition(&pool, "fluidos-2")
                .await
                .unwrap()
                .unwrap();
            def.aggregates
                .iter()
                .map(|a| a.symbol.clone())
                .collect::<Vec<_>>()
        };
        let moving = |symbol: &str, up: bool| {
            let id = id_of(symbol);
            let pool = pool.clone();
            async move { move_guarded(&pool, list, "fluidos-2", &id, up, "cambiar el orden").await }
        };
        assert!(moving("Re_max", false).await.is_ok());
        let swapped = order().await;
        assert!(moving("Re_medio", true).await.is_err());
        assert_eq!(order().await, swapped);
        let missing = move_guarded(&pool, list, "fluidos-2", "no-existe", true, "x").await;
        let status = axum::response::IntoResponse::into_response(missing.unwrap_err()).status();
        assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn formula_scopes_offer_exactly_what_the_validators_accept() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        for practice in db::practices(&pool).await.unwrap() {
            let def = practices::definition(&pool, &practice.id)
                .await
                .unwrap()
                .unwrap();
            let scopes = formula_scopes(&def);
            let id = &def.practice_id;
            let mut candidates: Vec<String> = def
                .quantities
                .iter()
                .map(|q| q.symbol.clone())
                .chain(def.intermediates.iter().map(|it| it.symbol.clone()))
                .chain(def.results.iter().map(|r| r.symbol.clone()))
                .chain(def.aggregates.iter().map(|a| a.symbol.clone()))
                .chain(["slope".into(), "intercept".into()])
                .chain(scopes.intermediates.values().flatten().cloned())
                .chain(scopes.aggregates.values().flatten().cloned())
                .chain(scopes.point_results.iter().cloned())
                .chain(scopes.axes.iter().cloned())
                .chain(scopes.results.iter().cloned())
                .chain(scopes.part_results.values().flatten().cloned())
                .collect();
            candidates.sort();
            candidates.dedup();
            let exact = |what: &str, offered: &[String], accepts: &dyn Fn(&str) -> bool| {
                for c in &candidates {
                    assert_eq!(
                        accepts(c),
                        offered.contains(c),
                        "{id}: {what} con {c} (ofrecido: {})",
                        offered.contains(c)
                    );
                }
            };
            let input = |formula: &str| practices::IntermediateInput {
                display_symbol: None,
                symbol: "Zprueba".into(),
                name: "prueba".into(),
                unit: String::new(),
                formula: formula.into(),
                show_live: false,
                on_means: false,
            };
            for (key, offered) in &scopes.intermediates {
                let exclude = Some(key.as_str()).filter(|k| !k.is_empty());
                exact(&format!("intermedia {key:?}"), offered, &|c| {
                    validate_intermediate(&def, &input(c), exclude).is_ok()
                });
            }
            for (key, offered) in &scopes.aggregates {
                let exclude = Some(key.as_str()).filter(|k| !k.is_empty());
                exact(&format!("agregado {key:?}"), offered, &|c| {
                    let input = practices::AggregateInput {
                        display_symbol: None,
                        symbol: "Zprueba".into(),
                        name: "prueba".into(),
                        unit: String::new(),
                        formula: c.into(),
                        is_final: false,
                        has_uncertainty: true,
                    };
                    validate_aggregate(&def, &input, exclude).is_ok()
                });
            }
            exact("derivada por punto", &scopes.point_results, &|c| {
                let input = practices::PointResultInput {
                    display_symbol: None,
                    symbol: "Zprueba".into(),
                    name: "prueba".into(),
                    unit: String::new(),
                    formula: c.into(),
                };
                validate_point_result(&def, &input).is_ok()
            });
            exact("eje", &scopes.axes, &|c| check_axes(&def, c, c).is_ok());
            let mut offered: Vec<String> = scopes
                .results
                .iter()
                .chain(scopes.part_results.values().flatten())
                .cloned()
                .collect();
            offered.sort();
            offered.dedup();
            let mut accepted = result_scope(&def);
            accepted.sort();
            accepted.dedup();
            assert_eq!(offered, accepted, "{id}: mensurandos");
            for r in &def.results {
                let input = |formula: &str| ResultInput {
                    display_symbol: None,
                    compare_with: None,
                    tails: None,
                    tolerance_u: None,
                    symbol: r.symbol.clone(),
                    name: r.name.clone(),
                    unit: r.unit.clone(),
                    formula: formula.into(),
                    tolerance: None,
                    is_final: r.is_final,
                    has_uncertainty: r.has_uncertainty,
                };
                let offered = &scopes.existing_results[&r.symbol];
                for c in &candidates {
                    let ok = validate_result(&def, &input(c)).is_ok()
                        && check_no_cycle(&def, &r.symbol, &input(c)).is_ok();
                    if offered.contains(c) {
                        assert!(ok, "{id}: mensurando {} ofrece {c}", r.symbol);
                    }
                }
                assert!(
                    !offered.contains(&r.symbol),
                    "{id}: {} se ofrece a sí mismo",
                    r.symbol
                );
            }
        }
    }

    #[test]
    fn a_result_cannot_use_itself_or_what_depends_on_it() {
        let def = practices::PracticeDefinition {
            quantities: vec![db::PracticeQuantity {
                symbol: "L".into(),
                ..Default::default()
            }],
            results: ["R:L", "S:R*2", "T:L+1"]
                .into_iter()
                .map(|spec| {
                    let (symbol, formula) = spec.split_once(':').unwrap();
                    db::PracticeResult {
                        id: symbol.into(),
                        symbol: symbol.into(),
                        formula: formula.into(),
                        ..Default::default()
                    }
                })
                .collect(),
            ..Default::default()
        };
        let input = |formula: &str| ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: "R".into(),
            name: "R".into(),
            unit: String::new(),
            formula: formula.into(),
            tolerance: None,
            is_final: false,
            has_uncertainty: true,
        };
        let own = check_no_cycle(&def, "R", &input("R+1")).unwrap_err();
        assert!(own.message().contains("a sí mismo"), "{}", own.message());
        let cycle = check_no_cycle(&def, "R", &input("S/2")).unwrap_err();
        assert!(cycle.message().contains("\"S\""), "{}", cycle.message());
        assert!(check_no_cycle(&def, "R", &input("T*L")).is_ok());
        let scopes = formula_scopes(&def);
        assert_eq!(
            scopes.existing_results["R"],
            vec!["L".to_string(), "T".to_string()]
        );
    }

    #[test]
    fn an_intermediate_only_sees_the_earlier_ones() {
        let mut def = practices::PracticeDefinition {
            analysis_kind: Some("regresion_lineal".into()),
            ..Default::default()
        };
        for (i, symbol) in ["A", "B"].into_iter().enumerate() {
            def.intermediates.push(practices::PracticeIntermediate {
                id: symbol.into(),
                symbol: symbol.into(),
                formula: "1".into(),
                position: i as i64,
                ..Default::default()
            });
        }
        let scopes = formula_scopes(&def);
        assert!(!scopes.intermediates["A"].contains(&"B".to_string()));
        assert!(scopes.intermediates["B"].contains(&"A".to_string()));
        assert!(!scopes.intermediates["B"].contains(&"B".to_string()));
        assert!(scopes.intermediates[""].contains(&"B".to_string()));
    }

    #[tokio::test]
    async fn the_series_stays_in_a_single_part() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cc.series_parts(), vec!["p2-cc-potencia".to_string()]);
        let mut split = cc.clone();
        for section in &mut split.sections {
            section.quantities.retain(|q| q != "R");
            if section.part_id.as_deref() == Some("p2-cc-serie") {
                section.quantities.push("R".into());
            }
        }
        let err = guard_series_part(&cc, &split, "x").unwrap_err();
        assert!(err.message().contains("misma parte"), "{}", err.message());
        let mut shared = cc.clone();
        for section in &mut shared.sections {
            section.part_id = None;
        }
        assert!(guard_series_part(&cc, &shared, "x").is_ok());
        assert!(guard_series_part(&split, &split, "x").is_ok());
        let mut elsewhere = cc.clone();
        for section in &mut elsewhere.sections {
            section.quantities.retain(|q| q != "R");
            if section.part_id.as_deref() == Some("p2-cc-paralelo") {
                section.quantities.push("R".into());
            }
        }
        assert!(guard_series_part(&split, &elsewhere, "x").is_err());
    }

    #[tokio::test]
    async fn a_published_practice_cannot_be_left_incomplete() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let published = practices::definition(&pool, "p1-estadistica")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(published.status, "publicada");
        let mut emptied = published.clone();
        emptied.results.clear();
        let err = guard_change(&published, &emptied, "x").unwrap_err();
        assert!(
            err.message().contains("no tiene mensurandos"),
            "{}",
            err.message()
        );
        let mut draft = published.clone();
        draft.status = "borrador".into();
        let mut draft_emptied = draft.clone();
        draft_emptied.results.clear();
        assert!(guard_change(&draft, &draft_emptied, "x").is_ok());
        let reg = practices::definition(&pool, "fluidos-2")
            .await
            .unwrap()
            .unwrap();
        let mut no_axes = reg.clone();
        no_axes.y_formula = None;
        assert!(guard_change(&reg, &no_axes, "x").is_err());
    }

    #[tokio::test]
    async fn changes_that_break_saved_formulas_are_detected() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let def = practices::definition(&pool, "fluidos-2")
            .await
            .unwrap()
            .unwrap();
        let rejected = |after: &practices::PracticeDefinition| {
            guard_change(&def, after, "x")
                .map(|_| String::new())
                .unwrap_or_else(|e| e.message().to_string())
        };
        let mut kind = def.clone();
        kind.analysis_kind = Some("estadistico".into());
        assert!(rejected(&kind).contains("slope"));
        let mut renamed = def.clone();
        renamed
            .quantities
            .iter_mut()
            .find(|q| q.symbol == "R_cap")
            .unwrap()
            .symbol = "Rc".into();
        assert!(rejected(&renamed).contains("R_cap"));
        let mut per_point = def.clone();
        per_point
            .quantities
            .iter_mut()
            .find(|q| q.symbol == "R_cap")
            .unwrap()
            .per_point = true;
        assert!(!rejected(&per_point).is_empty());
        let mut agg = def.clone();
        agg.aggregates
            .iter_mut()
            .find(|a| a.symbol == "Re_max")
            .unwrap()
            .symbol = "Remax".into();
        assert!(rejected(&agg).contains("Re_max"));
        let mut unit = def.clone();
        unit.quantities[0].unit = "cm".into();
        assert!(rejected(&unit).is_empty());

        let mut broken = def.clone();
        broken.results[0].formula = "slope * no_existe".into();
        let mut also_unit = broken.clone();
        also_unit.quantities[0].unit = "cm".into();
        assert!(guard_change(&broken, &also_unit, "x").is_ok());
        broken.results[0].formula = "slope * no_existe * Rc".into();
        let mut half_fixed = broken.clone();
        half_fixed.results[0].formula = "slope * no_existe * R_cap".into();
        assert!(guard_change(&broken, &half_fixed, "x").is_ok());
    }

    #[tokio::test]
    async fn publish_requires_a_complete_definition() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let draft = practices::create_practice(
            &pool,
            &practices::NewPracticeInput {
                name: "Vacia".into(),
                description: String::new(),
                analysis_kind: "regresion_lineal".into(),
            },
            "u1",
            "instituto",
        )
        .await
        .unwrap();
        let def = practices::definition(&pool, &draft.id)
            .await
            .unwrap()
            .unwrap();
        let problems = publish_problems(&def).join(" | ");
        assert!(problems.contains("magnitudes"), "{problems}");
        assert!(problems.contains("ejes"), "{problems}");
        let kinds: Vec<&str> = draft_problems(&def).iter().map(|p| p.kind).collect();
        assert_eq!(kinds, ["quantity", "axes"]);
        for practice in db::practices(&pool).await.unwrap() {
            if practice.id == draft.id {
                continue;
            }
            let def = practices::definition(&pool, &practice.id)
                .await
                .unwrap()
                .unwrap();
            assert!(publish_problems(&def).is_empty(), "{}", practice.id);
        }
    }

    #[tokio::test]
    async fn draft_problems_point_to_the_element_that_has_them() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let mut def = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        assert!(draft_problems(&def).is_empty());

        def.y_formula = Some("rho".into());
        def.x_formula = Some("g".into());
        let mu = def.results.iter_mut().find(|r| r.symbol == "mu").unwrap();
        mu.formula = "nada * 2".into();
        let mu_id = mu.id.clone();
        let rho = def
            .quantities
            .iter_mut()
            .find(|q| q.symbol == "rho")
            .unwrap();
        rho.slot_count = Some(3);
        let rho_id = rho.id.clone();
        let h = def.quantities.iter_mut().find(|q| q.symbol == "h").unwrap();
        h.per_point = false;
        h.replicas_per_point = Some(2);
        let h_id = h.id.clone();

        let problems = draft_problems(&def);
        let located = |kind: &str| {
            problems
                .iter()
                .filter(|p| p.kind == kind)
                .map(|p| (p.id.clone(), p.message.clone()))
                .collect::<Vec<_>>()
        };
        let results = located("result");
        assert_eq!(results.len(), 1, "{problems:?}");
        assert_eq!(results[0].0.as_deref(), Some(mu_id.as_str()));
        assert!(results[0].1.starts_with("el mensurando mu: "));
        let quantities = located("quantity");
        assert!(quantities
            .iter()
            .any(|(id, m)| id.as_deref() == Some(rho_id.as_str()) && m.contains("ranuras")));
        assert!(quantities.iter().any(
            |(id, m)| id.as_deref() == Some(h_id.as_str()) && m.contains("réplicas por punto")
        ));
        let axes = located("axes");
        assert_eq!(axes.len(), 1, "{problems:?}");
        assert!(axes[0].1.contains("no usan ninguna magnitud por punto"));

        let mut scalar = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let q = scalar
            .intermediates
            .iter_mut()
            .find(|i| i.symbol == "Q")
            .unwrap();
        q.formula = "rho*g".into();
        scalar.y_formula = Some("2/Q".into());
        let axes: Vec<String> = draft_problems(&scalar)
            .into_iter()
            .filter(|p| p.kind == "axes")
            .map(|p| p.message)
            .collect();
        assert_eq!(axes.len(), 1, "Q solo usa escalares: {axes:?}");

        let mut cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let mut shared = cc.results[0].clone();
        shared.id = "compartido-roto".into();
        shared.symbol = "roto".into();
        shared.formula = "nada * 2".into();
        cc.results.push(shared);
        let listed = draft_problems(&cc)
            .into_iter()
            .filter(|p| p.id.as_deref() == Some("compartido-roto"))
            .count();
        assert_eq!(
            listed, 1,
            "un compartido roto se lista una vez, no una por parte"
        );
        assert!(
            element_problems(&cc)
                .iter()
                .filter(|p| p.id.as_deref() == Some("compartido-roto"))
                .count()
                > 1
        );

        let mut renamed = def.clone();
        let h = renamed
            .quantities
            .iter_mut()
            .find(|q| q.id == h_id)
            .unwrap();
        h.symbol = "h2".into();
        assert!(
            guard_change(&def, &renamed, "renombrar").is_ok(),
            "renombrar una magnitud que ya tenía un problema no lo empeora"
        );

        let clean = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let v = clean.quantities.iter().find(|q| q.symbol == "V").unwrap();
        assert_eq!(v.replicas_per_point, Some(2));
        let not_per_point = QuantityInput {
            symbol: "V".into(),
            name: v.name.clone(),
            unit: v.unit.clone(),
            per_point: false,
            replicas_per_point: None,
            ..Default::default()
        };
        let after = with_updated_quantity(&clean, &v.id, &not_per_point).unwrap();
        assert!(after
            .quantities
            .iter()
            .all(|q| q.symbol != "V" || q.replicas_per_point.is_none()));
        assert!(
            quantity_problems(&after).is_empty(),
            "quitar las réplicas junto con la serie no deja problemas en la magnitud"
        );

        let t = clean.quantities.iter().find(|q| q.symbol == "t").unwrap();
        assert_eq!(t.input_widget, "cronometro");
        let given = |input_widget: Option<&str>| QuantityInput {
            symbol: "t".into(),
            name: t.name.clone(),
            unit: t.unit.clone(),
            quantity: Some("tiempo".into()),
            is_given: true,
            per_point: false,
            input_widget: input_widget.map(str::to_string),
            ..Default::default()
        };
        for widget in [Some("teclado"), None] {
            let after = with_updated_quantity(&clean, &t.id, &given(widget)).unwrap();
            assert!(
                guard_change(&clean, &after, "guardar la magnitud").is_ok(),
                "pasar a dato dado deja el cronómetro en teclado ({widget:?})"
            );
        }
        assert_eq!(
            publish_problems(&def),
            problems
                .iter()
                .map(|p| p.message.clone())
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn shared_results_only_see_shared_data_and_one_part_has_the_series() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        assert!(formula_problems(&cc).is_empty());
        assert!(structure_problems(&cc).is_empty());

        let mut inferred = cc.clone();
        for section in &mut inferred.sections {
            section.results.retain(|r| r != "Req");
        }
        assert_eq!(inferred.result_part("Req"), Some("p2-cc-paralelo"));
        assert!(formula_problems(&inferred).is_empty());

        let mut shared_req = cc.clone();
        into_shared_section(&mut shared_req, "Req");
        let problems = formula_problems(&shared_req);
        assert!(
            problems
                .iter()
                .any(|(element, message)| message.contains("compartidos")
                    && element.contains("Req")
                    && message.contains("RA_p")),
            "{problems:?}"
        );
    }

    #[tokio::test]
    async fn a_saved_comparison_must_point_to_a_quantity_of_its_part_or_shared() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let with = |compare_with: &str, unit: &str| {
            let mut def = cc.clone();
            let r = def.results.iter_mut().find(|r| r.symbol == "VR1_s_t");
            let r = r.unwrap();
            r.compare_with = compare_with.into();
            r.unit = unit.into();
            formula_problems(&def)
        };
        assert!(with("VR1_s", "V").is_empty());
        assert!(with("R1", "ohm").is_empty(), "una magnitud compartida vale");
        assert!(!with("R1", "V").is_empty(), "con otra unidad no");
        assert!(
            !with("VR1_p", "V").is_empty(),
            "una magnitud de otra parte no"
        );
        assert!(!with("nada", "V").is_empty());

        let options = cc.compare_options();
        let vr1_s_t = &options.results["VR1_s_t"];
        assert!(vr1_s_t.contains(&"VR1_s".into()) && vr1_s_t.contains(&"R1".into()));
        assert!(!vr1_s_t.contains(&"VR1_p".into()));
        assert!(
            options.results["Req"].contains(&"VR1_p".into()),
            "parte inferida"
        );
        assert!(options.parts["p2-cc-paralelo"].contains(&"VR1_p".into()));
        assert!(options.shared.contains(&"R1".into()));
        assert!(!options.shared.contains(&"VR1_s".into()));

        let input = |symbol: &str, formula: &str, compare_with: &str| ResultInput {
            display_symbol: None,
            compare_with: Some(compare_with.into()),
            tails: None,
            tolerance_u: None,
            symbol: symbol.into(),
            name: symbol.into(),
            unit: "V".into(),
            formula: formula.into(),
            tolerance: None,
            is_final: false,
            has_uncertainty: true,
        };
        let new = input("VR1_s_t2", "Vg_s * R1 / (R1 + R2 + R3 + RA_s)", "VR1_s");
        let save = |input: &ResultInput| {
            guard_change(
                &cc,
                &with_new_result(&cc, input, None),
                "guardar el mensurando",
            )
        };
        assert!(save(&new).is_ok());
        let crossed = input("VR1_s_t2", "Vg_s * R1 / (R1 + R2 + R3 + RA_s)", "VR1_p");
        let error = save(&crossed).unwrap_err();
        assert!(
            error.message().contains("la comparación de VR1_s_t2"),
            "{}",
            error.message()
        );

        let mut stale = cc.clone();
        let stale_r = stale.results.iter_mut().find(|r| r.symbol == "VR1_s_t");
        stale_r.unwrap().compare_with = "VR1_p".into();
        let vr1_s_t = cc.results.iter().find(|r| r.symbol == "VR1_s_t").unwrap();
        let renamed = ResultInput {
            name: "Otro nombre".into(),
            ..input("VR1_s_t", &vr1_s_t.formula, "VR1_p")
        };
        let after = with_updated_result(&stale, &vr1_s_t.id, &renamed).unwrap();
        assert!(
            guard_change(&stale, &after, "guardar el mensurando").is_ok(),
            "una comparación ya rota no bloquea editar otro campo"
        );

        let mut broken = cc.clone();
        let broken_r = broken.results.iter_mut().find(|r| r.symbol == "VR1_s_t");
        broken_r.unwrap().formula = "no_existe * 2".into();
        let vr1_s = cc.quantities.iter().find(|q| q.symbol == "VR1_s").unwrap();
        let in_amperes = QuantityInput {
            symbol: "VR1_s".into(),
            name: vr1_s.name.clone(),
            unit: "A".into(),
            per_point: vr1_s.per_point,
            is_given: vr1_s.is_given,
            ..Default::default()
        };
        let after = with_updated_quantity(&broken, &vr1_s.id, &in_amperes).unwrap();
        let error = guard_change(&broken, &after, "guardar la magnitud").unwrap_err();
        assert!(
            error.message().contains("la comparación de VR1_s_t"),
            "una fórmula rota no esconde la comparación nueva: {}",
            error.message()
        );

        let vr1_s = cc.quantities.iter().find(|q| q.symbol == "VR1_s").unwrap();
        let edit = |unit: &str| {
            let input = QuantityInput {
                symbol: "VR1_s".into(),
                name: vr1_s.name.clone(),
                unit: unit.into(),
                per_point: vr1_s.per_point,
                is_given: vr1_s.is_given,
                ..Default::default()
            };
            let after = with_updated_quantity(&cc, &vr1_s.id, &input).unwrap();
            guard_change(&cc, &after, "guardar la magnitud")
        };
        assert!(edit(" V ").is_ok());
        assert!(edit("mV").is_ok(), "mV es compatible con V");
        let error = edit("A").unwrap_err();
        assert!(
            error.message().contains("unidades compatibles"),
            "{}",
            error.message()
        );

        let vr1_s_t = cc.results.iter().find(|r| r.symbol == "VR1_s_t").unwrap();
        let only_unit = ResultInput {
            compare_with: None,
            unit: "A".into(),
            ..input("VR1_s_t", &vr1_s_t.formula, "")
        };
        let after = with_updated_result(&cc, &vr1_s_t.id, &only_unit).unwrap();
        let error = guard_change(&cc, &after, "guardar el mensurando").unwrap_err();
        assert!(
            error.message().contains("unidades compatibles"),
            "{}",
            error.message()
        );
    }

    #[tokio::test]
    async fn changing_the_practice_kind_revalidates_the_parts_that_inherit_it() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let hidro = practices::definition(&pool, "hidrostatica")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(hidro.status, "publicada");
        let mut after = hidro.clone();
        after.analysis_kind = Some("regresion_lineal".into());
        let err = format!("{:?}", guard_change(&hidro, &after, "x").unwrap_err());
        assert!(
            err.contains("Arquimedes") && err.contains("ya no es estadística"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn section_moves_cannot_take_a_quantity_out_of_reach_of_its_results() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let mut before = cc.clone();
        let mut shared_result = cc.results[0].clone();
        shared_result.id = "rsh".into();
        shared_result.symbol = "Rsh".into();
        shared_result.formula = "R1 * 2".into();
        before.results.push(shared_result);
        into_shared_section(&mut before, "Rsh");
        assert!(formula_problems(&before).is_empty());

        let mut after = before.clone();
        for section in &mut after.sections {
            section.quantities.retain(|q| q != "R1");
            if section.part_id.as_deref() == Some("p2-cc-serie")
                && section.quantities.contains(&"Vg_s".to_string())
            {
                section.quantities.push("R1".into());
            }
        }
        assert!(guard_change(&before, &after, "asignar la sección").is_err());
        assert!(formula_problems(&after)
            .iter()
            .any(|(element, _)| element.contains("Rsh")));

        let mut broken = cc.clone();
        into_shared_section(&mut broken, "Req");
        assert!(!formula_problems(&broken).is_empty());
        assert!(guard_change(&broken, &cc, "asignar la sección").is_ok());
        assert!(guard_change(&cc, &broken, "eliminar la sección").is_err());
    }

    #[tokio::test]
    async fn a_new_result_is_validated_where_it_will_live() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let body: NewResultBody = serde_json::from_str(
            r#"{"symbol":"X","name":"X","unit":"","formula":"Vg_s * 2","tolerance":null}"#,
        )
        .unwrap();
        assert_eq!(body.result.tolerance, Some(None));
        assert_eq!(body.section_id, None);
        assert!(validate_result(&cc, &body.result).is_ok());
        let inferred = with_new_result(&cc, &body.result, None);
        assert_eq!(inferred.result_part("X"), Some("p2-cc-serie"));
        assert!(guard_change(&cc, &inferred, "guardar el mensurando").is_ok());

        let crossing: ResultInput =
            serde_json::from_str(r#"{"symbol":"X","name":"X","unit":"","formula":"Vg_s * Vg_p"}"#)
                .unwrap();
        let unsectioned = with_new_result(&cc, &crossing, None);
        assert_eq!(unsectioned.result_part("X"), None);
        assert!(guard_change(&cc, &unsectioned, "guardar el mensurando").is_err());
        let shared_section = cc.sections.iter().find(|s| s.part_id.is_none()).unwrap();
        let in_shared = with_new_result(&cc, &body.result, Some(&shared_section.id));
        assert!(guard_change(&cc, &in_shared, "guardar el mensurando").is_err());

        let serie = cc
            .sections
            .iter()
            .find(|s| s.quantities.contains(&"Vg_s".to_string()))
            .unwrap();
        let placed = with_new_result(&cc, &body.result, Some(&serie.id));
        assert_eq!(placed.result_part("X"), Some("p2-cc-serie"));
        assert!(guard_change(&cc, &placed, "guardar el mensurando").is_ok());
    }

    #[tokio::test]
    async fn renaming_a_result_keeps_it_in_its_part() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let i_s = cc.results.iter().find(|r| r.symbol == "I_s").unwrap();
        let input = ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: "I_serie".into(),
            name: i_s.name.clone(),
            unit: i_s.unit.clone(),
            formula: i_s.formula.clone(),
            tolerance: None,
            is_final: i_s.is_final,
            has_uncertainty: i_s.has_uncertainty,
        };
        let after = with_updated_result(&cc, &i_s.id, &input).unwrap();
        assert_eq!(after.result_part("I_serie"), Some("p2-cc-serie"));
        assert!(guard_change(&cc, &after, "guardar el mensurando").is_ok());
        assert!(with_updated_result(&cc, "no-existe", &input).is_none());
    }

    #[tokio::test]
    async fn a_practice_with_parts_still_needs_some_result_to_publish() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let hidro = practices::definition(&pool, "hidrostatica")
            .await
            .unwrap()
            .unwrap();
        let mut only_shared = hidro.clone();
        only_shared.results.clear();
        for section in &mut only_shared.sections {
            section.part_id = None;
            section.results.clear();
        }
        assert!(only_shared
            .parts
            .iter()
            .all(|p| !only_shared.part_has_content(p)));
        assert!(structure_problems(&only_shared)
            .iter()
            .any(|p| p == "no tiene mensurandos"));
        assert!(publish_problems(&only_shared)
            .iter()
            .any(|p| p.contains("no tiene mensurandos")));
    }

    #[tokio::test]
    async fn series_artifacts_only_see_the_series_part() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let curve = |x: &str, y: &str| CurveInput {
            x_formula: x.into(),
            y_formula: y.into(),
            x_log: false,
        };
        assert!(validate_curve(&cc, &curve("R", "I*R1")).is_ok());
        assert!(validate_curve(&cc, &curve("R", "Vg_s")).is_err());
        let intermediate = |formula: &str| IntermediateInput {
            display_symbol: None,
            symbol: "Pn".into(),
            name: "Pn".into(),
            unit: "".into(),
            formula: formula.into(),
            show_live: false,
            on_means: false,
        };
        assert!(validate_intermediate(&cc, &intermediate("I*I*R"), None).is_ok());
        assert!(validate_intermediate(&cc, &intermediate("I*Vg_p"), None).is_err());
    }

    #[tokio::test]
    async fn a_regression_with_a_layout_part_keeps_its_series() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        practices::create_part(
            &pool,
            "fluidos-1",
            &practices::PartInput {
                help_text: None,
                title: "Unica".into(),
            },
        )
        .await
        .unwrap();
        let def = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let part = &def.parts[0];
        assert_eq!(def.part_kind(part), "regresion_lineal");
        assert!(def.part_has_content(part));
        assert!(
            structure_problems(&def).is_empty(),
            "{:?}",
            structure_problems(&def)
        );

        let mut no_axes = def.clone();
        no_axes.x_formula = None;
        assert!(structure_problems(&no_axes)
            .iter()
            .any(|p| p.contains("ejes")));

        let mut only_point_results = def.clone();
        only_point_results.results.clear();
        assert!(!only_point_results.point_results.is_empty());
        assert!(!structure_problems(&only_point_results)
            .iter()
            .any(|p| p == "no tiene mensurandos"));
    }

    #[tokio::test]
    async fn the_series_part_is_chosen_by_position() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let mut cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let serie = cc
            .sections
            .iter()
            .position(|s| s.part_id.as_deref() == Some("p2-cc-serie"))
            .unwrap();
        cc.sections[serie].quantities.push("I".into());
        for section in cc
            .sections
            .iter_mut()
            .filter(|s| s.part_id.as_deref() != Some("p2-cc-serie"))
        {
            section.quantities.retain(|q| q != "I");
        }
        assert_eq!(cc.series_parts(), ["p2-cc-serie", "p2-cc-potencia"]);
    }

    #[tokio::test]
    async fn adding_or_moving_parts_cannot_strand_a_result() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let fluidos = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        assert!(guard_change(&fluidos, &with_new_part(&fluidos), "agregar la parte").is_ok());

        let mut shared_section = fluidos.clone();
        shared_section.sections.push(practices::PracticeSection {
            help_text: String::new(),
            id: "s".into(),
            practice_id: fluidos.practice_id.clone(),
            part_id: None,
            title: "Resultados".into(),
            position: 0,
            quantities: vec![],
            results: vec!["mu".into()],
        });
        assert!(formula_problems(&shared_section).is_empty());
        assert!(guard_change(
            &shared_section,
            &with_new_part(&shared_section),
            "agregar la parte"
        )
        .is_err());

        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let mut unsectioned_series = cc.clone();
        for section in &mut unsectioned_series.sections {
            section.quantities.retain(|q| q != "R" && q != "I");
            section
                .results
                .retain(|r| r != "P_max_e" && r != "RP_max_e");
            if section.part_id.as_deref() == Some("p2-cc-serie")
                && section.quantities.contains(&"Vg_s".to_string())
            {
                section.results.push("P_max_e".into());
                section.results.push("RP_max_e".into());
            }
        }
        assert_eq!(
            unsectioned_series.series_part().map(|p| p.id.as_str()),
            Some("p2-cc-serie")
        );
        assert!(
            formula_problems(&unsectioned_series).is_empty(),
            "{:?}",
            formula_problems(&unsectioned_series)
        );
        let mut to_front = unsectioned_series.clone();
        to_front.parts.swap(0, 1);
        assert!(guard_change(&unsectioned_series, &to_front, "mover la parte").is_err());
    }

    #[tokio::test]
    async fn a_statistical_part_can_only_record_data() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let hidro = practices::definition(&pool, "hidrostatica")
            .await
            .unwrap()
            .unwrap();
        let mut data_only = hidro.clone();
        let ts = data_only
            .parts
            .iter()
            .find(|p| p.title.contains("Tension") || p.id.ends_with("-ts"))
            .unwrap()
            .id
            .clone();
        let ts_results: Vec<String> = data_only
            .results
            .iter()
            .filter(|r| data_only.result_part(&r.symbol) == Some(ts.as_str()))
            .map(|r| r.symbol.clone())
            .collect();
        data_only
            .results
            .retain(|r| !ts_results.contains(&r.symbol));
        for section in &mut data_only.sections {
            section.results.retain(|r| !ts_results.contains(r));
        }
        assert!(
            structure_problems(&data_only).is_empty(),
            "{:?}",
            structure_problems(&data_only)
        );
    }

    #[tokio::test]
    async fn each_part_chooses_its_kind() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        for title in ["Datos", "Barrido"] {
            practices::create_part(
                &pool,
                "fluidos-1",
                &practices::PartInput {
                    help_text: None,
                    title: title.into(),
                },
            )
            .await
            .unwrap();
        }
        let fluidos = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let (datos, barrido) = (fluidos.parts[0].id.clone(), fluidos.parts[1].id.clone());
        assert_eq!(fluidos.series_part().unwrap().id, datos);
        assert_eq!(fluidos.parts[0].effective_kind, "regresion_lineal");

        let after = with_part_kind(&fluidos, &barrido, "regresion_lineal").unwrap();
        assert_eq!(after.series_part().unwrap().id, barrido);
        assert!(guard_change(&fluidos, &after, "x").is_ok());
        practices::save_part_kinds(&pool, &after, &barrido)
            .await
            .unwrap();
        let saved = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let kinds: Vec<&str> = saved
            .parts
            .iter()
            .map(|p| p.effective_kind.as_str())
            .collect();
        assert_eq!(kinds, ["estadistico", "regresion_lineal"]);
        assert!(with_part_kind(&saved, "no-existe", "curva").is_none());

        let hidro = practices::definition(&pool, "hidrostatica")
            .await
            .unwrap()
            .unwrap();
        let to_regression = with_part_kind(&hidro, &hidro.parts[0].id, "regresion_lineal").unwrap();
        assert_eq!(
            to_regression.analysis_kind.as_deref(),
            Some("regresion_lineal")
        );
        assert!(guard_change(&hidro, &to_regression, "x").is_err());

        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let serie_as_curve = with_part_kind(&cc, "p2-cc-serie", "curva").unwrap();
        assert!(structure_problems(&serie_as_curve)
            .iter()
            .any(|p| p.contains("fuera de la parte")));
        let potencia_as_stat = with_part_kind(&cc, "p2-cc-potencia", "estadistico").unwrap();
        assert_eq!(
            potencia_as_stat.analysis_kind.as_deref(),
            Some("estadistico")
        );
        assert!(guard_change(&cc, &potencia_as_stat, "x").is_err());
    }

    #[tokio::test]
    async fn the_chosen_series_part_and_the_series_stay_together() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        for title in ["A", "B"] {
            practices::create_part(
                &pool,
                "fluidos-1",
                &practices::PartInput {
                    help_text: None,
                    title: title.into(),
                },
            )
            .await
            .unwrap();
        }
        let mut def = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let (a, b) = (def.parts[0].id.clone(), def.parts[1].id.clone());
        let series: Vec<String> = def
            .quantities
            .iter()
            .filter(|q| q.measured_per_point())
            .map(|q| q.symbol.clone())
            .collect();
        def.sections.push(practices::PracticeSection {
            help_text: String::new(),
            id: "sa".into(),
            practice_id: def.practice_id.clone(),
            part_id: Some(a.clone()),
            title: "Serie".into(),
            position: 0,
            quantities: series.clone(),
            results: vec![],
        });
        assert_eq!(def.series_part().unwrap().id, a);

        let b_series = with_part_kind(&def, &b, "regresion_lineal").unwrap();
        let err = guard_change(&def, &b_series, "cambiar el tipo de la parte").unwrap_err();
        assert!(format!("{err:?}").contains("parte de la"), "{err:?}");

        let a_series = with_part_kind(&def, &a, "regresion_lineal").unwrap();
        assert_eq!(
            a_series.parts[1].analysis_kind.as_deref(),
            Some("estadistico")
        );
        let mut moved = a_series.clone();
        moved.sections[0].part_id = Some(b.clone());
        assert!(guard_change(&a_series, &moved, "cambiar la parte de la sección").is_err());

        let mut without_a = a_series.clone();
        without_a.parts.retain(|p| p.id != a);
        without_a.sections[0].part_id = None;
        assert!(without_a.series_part().is_none());
    }

    #[tokio::test]
    async fn explicit_kinds_do_not_move_the_series_by_accident() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let serie_stat = with_part_kind(&cc, "p2-cc-serie", "estadistico").unwrap();
        assert_eq!(serie_stat.series_part().unwrap().id, "p2-cc-potencia");
        assert!(guard_change(&cc, &serie_stat, "x").is_ok());

        let with_new = with_new_part(&serie_stat);
        let new_part = with_new.parts.last().unwrap();
        assert_eq!(with_new.part_kind(new_part), "estadistico");
        assert_eq!(with_new.series_part().unwrap().id, "p2-cc-potencia");

        let without_series = with_part_deleted(&serie_stat, "p2-cc-potencia");
        assert_eq!(without_series.analysis_kind.as_deref(), Some("estadistico"));
        assert!(without_series.series_part().is_none());
        let without_other = with_part_deleted(&serie_stat, "p2-cc-serie");
        assert_eq!(without_other.analysis_kind.as_deref(), Some("curva"));
    }

    #[tokio::test]
    async fn deleting_an_inferred_series_part_moves_the_series() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        practices::create_part(
            &pool,
            "fluidos-1",
            &practices::PartInput {
                help_text: None,
                title: "A".into(),
            },
        )
        .await
        .unwrap();
        let one = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let only = with_part_deleted(&one, &one.parts[0].id);
        assert_eq!(only.analysis_kind.as_deref(), Some("regresion_lineal"));
        assert!(guard_change(&one, &only, "eliminar la parte").is_ok());

        practices::create_part(
            &pool,
            "fluidos-1",
            &practices::PartInput {
                help_text: None,
                title: "B".into(),
            },
        )
        .await
        .unwrap();
        let two = practices::definition(&pool, "fluidos-1")
            .await
            .unwrap()
            .unwrap();
        let (a, b) = (two.parts[0].id.clone(), two.parts[1].id.clone());
        assert_eq!(two.series_part().unwrap().id, a);
        let without_a = with_part_deleted(&two, &a);
        assert_eq!(without_a.analysis_kind.as_deref(), Some("regresion_lineal"));
        assert_eq!(without_a.series_part().unwrap().id, b);
        assert!(guard_change(&two, &without_a, "eliminar la parte").is_ok());
    }

    #[tokio::test]
    async fn once_kinds_are_chosen_new_parts_are_statistical() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        let cc = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        let chosen = with_part_kind(&cc, "p2-cc-serie", "estadistico").unwrap();
        practices::save_part_kinds(&pool, &chosen, "p2-cc-serie")
            .await
            .unwrap();
        let draft = with_new_part(&chosen);
        let part = practices::create_part(
            &pool,
            "p2-cc",
            &practices::PartInput {
                help_text: None,
                title: "C".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(part.analysis_kind.as_deref(), Some("estadistico"));
        assert_eq!(
            draft.parts.last().unwrap().analysis_kind,
            part.analysis_kind
        );
        let reloaded = practices::definition(&pool, "p2-cc")
            .await
            .unwrap()
            .unwrap();
        assert!(reloaded.parts.iter().all(|p| p.analysis_kind.is_some()));
        let without_potencia = with_part_deleted(&reloaded, "p2-cc-potencia");
        let without_serie = with_part_deleted(&without_potencia, "p2-cc-serie");
        assert_eq!(without_serie.analysis_kind.as_deref(), Some("estadistico"));
        assert!(without_serie.series_part().is_none());
    }

    #[tokio::test]
    async fn result_formulas_respect_the_engine_scope() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        crate::computation::tests::p1_partes(&pool).await;
        let def = |id: &'static str| {
            let pool = pool.clone();
            async move { practices::definition(&pool, id).await.unwrap().unwrap() }
        };
        let check = |def: &practices::PracticeDefinition, formula: &str| {
            computation::check_formula(formula, &result_scope(def)).is_ok()
        };
        let p1 = def("p1-partes").await;
        assert!(check(&p1, "4*pi^2*L/T1^2"));
        assert!(!check(&p1, "slope"));
        assert!(!check(&p1, "L*zzz"));
        let f2 = def("fluidos-2").await;
        assert!(check(&f2, "slope*R_cap"));
        assert!(!check(&f2, "h*2"));
        let cc = def("p2-cc").await;
        assert!(check(&cc, "P_max + R_at_P_max + I_at_P_max"));
        assert!(!check(&cc, "P*2"));
        let err = check_axes(&f2, "h", "t*zzz").unwrap_err();
        assert!(format!("{err:?}").contains("Eje y"), "{err:?}");
    }

    #[tokio::test]
    async fn results_can_use_other_results() {
        let (pool, _dir) = crate::computation::tests::setup().await;
        crate::computation::tests::p1_partes(&pool).await;
        let input = |symbol: &str, formula: &str| ResultInput {
            display_symbol: None,
            compare_with: None,
            tails: None,
            tolerance_u: None,
            symbol: symbol.into(),
            name: symbol.into(),
            unit: "m".into(),
            formula: formula.into(),
            tolerance: None,
            is_final: false,
            has_uncertainty: true,
        };
        let p1 = practices::definition(&pool, "p1-partes")
            .await
            .unwrap()
            .unwrap();
        let with_l2 = with_new_result(&p1, &input("L2", "L*2"), None);
        assert!(guard_change(&p1, &with_l2, "x").is_ok());
        assert_eq!(with_l2.result_part("L2"), None);
        assert!(validate_result(&with_l2, &input("G1", "L2 + T1")).is_ok());
        let with_g1 = with_new_result(&with_l2, &input("G1", "L2 + T1"), None);
        assert!(guard_change(&with_l2, &with_g1, "x").is_ok());
        let op1 = with_g1.quantity_part("T1").unwrap();
        assert_eq!(with_g1.result_part("G1"), Some(op1));
        let with_h = with_new_result(&with_g1, &input("H", "G1*3"), None);
        assert_eq!(with_h.result_part("H"), Some(op1));
        let crossing = with_new_result(&with_g1, &input("K", "G1 + T2"), None);
        assert!(guard_change(&with_g1, &crossing, "x").is_err());

        let l2 = practices::create_result(&pool, "p1-partes", input("L2", "L*2"), None)
            .await
            .unwrap();
        practices::create_result(&pool, "p1-partes", input("G1", "L2 + T1"), None)
            .await
            .unwrap();
        let def = practices::definition(&pool, "p1-partes")
            .await
            .unwrap()
            .unwrap();
        let cyclic = with_updated_result(&def, &l2.id, &input("L2", "G1*2")).unwrap();
        let err = guard_change(&def, &cyclic, "x").unwrap_err();
        assert!(format!("{err:?}").contains("ciclo"), "{err:?}");
        let crossing = with_new_result(&def, &input("K", "L2 + T1 + T2"), None);
        let crossing = with_new_result(&crossing, &input("S", "K*2"), None);
        assert!(crossing.parts.iter().all(|p| crossing
            .part_view(p)
            .results
            .iter()
            .all(|r| r.symbol != "K" && r.symbol != "S")));
        assert!(crossing.parts.iter().all(|p| crossing
            .part_view(p)
            .results
            .iter()
            .any(|r| r.symbol == "L2")));
        let problems: Vec<String> = formula_problems(&crossing)
            .into_iter()
            .map(|(element, _)| element)
            .filter(|element| element.ends_with(" K") || element.ends_with(" S"))
            .collect();
        assert_eq!(problems, ["el mensurando K"]);
        let mut without_l2 = def.clone();
        without_l2.results.retain(|r| r.symbol != "L2");
        assert!(guard_change(&def, &without_l2, "x").is_err());

        let id = |symbol: &str| {
            def.quantities
                .iter()
                .find(|q| q.symbol == symbol)
                .unwrap()
                .id
                .clone()
        };
        let measurement =
            |symbol: &str, values: Vec<f64>, given_u: Option<f64>| computation::MeasurementInput {
                quantity_id: id(symbol),
                instrument_id: None,
                scale_id: None,
                values,
                given_u,
                point_replicas: None,
                operator_replicas: None,
                operator_instruments: None,
                ..Default::default()
            };
        let analysis = computation::analyze(
            &pool,
            "p1-partes",
            &[
                measurement("L", vec![1.0], Some(0.002)),
                measurement("t_med", vec![95.3], None),
                measurement("T1", vec![2.0, 2.0, 2.0], None),
            ],
        )
        .await
        .unwrap();
        let mut all: Vec<&computation::DerivedComputation> = analysis.derived.iter().collect();
        for part in &analysis.parts {
            all.extend(&part.analysis.derived);
        }
        assert_eq!(all.iter().filter(|d| d.symbol == "L2").count(), 1);
        assert!(analysis.derived.iter().any(|d| d.symbol == "L2"));
        let g1 = all.iter().find(|d| d.symbol == "G1").unwrap();
        assert!((g1.value - 4.0).abs() < 1e-9, "{}", g1.value);
        let l2 = all.iter().find(|d| d.symbol == "L2").unwrap();
        assert!(l2.u > 0.0);
        assert!((g1.u - l2.u).abs() < 1e-12, "{} {}", g1.u, l2.u);
    }

    #[test]
    fn every_constant_of_the_catalog_can_be_saved() {
        let catalog: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../static/constants.json")).unwrap();
        for c in &catalog {
            let symbol = c["symbol"].as_str().unwrap();
            assert!(validate_symbol_format(symbol).is_ok(), "{symbol}");
            assert!(validate_symbol_not_reserved(symbol).is_ok(), "{symbol}");
            let unit = c["unit"].as_str().unwrap();
            assert!(crate::units::parse(unit).is_some(), "no reconoce {unit:?}");
            if let Some(q) = c["quantity"].as_str() {
                assert!(
                    crate::magnitudes::MAGNITUDES
                        .iter()
                        .any(|(name, _)| *name == q),
                    "{q:?} no está en el catálogo de magnitudes"
                );
            }
            assert!(c["value"].as_f64().is_some_and(f64::is_finite), "{c}");
            assert!(
                c["u"].is_null() || c["u"].as_f64().is_some_and(|u| u >= 0.0),
                "{c}"
            );
            assert!(!c["source"].as_str().unwrap().trim().is_empty(), "{c}");
        }
        let value = |symbol: &str| {
            catalog
                .iter()
                .find(|c| c["symbol"] == symbol)
                .and_then(|c| c["value"].as_f64())
                .unwrap()
        };
        let exact = |derived: f64, product: f64| ((derived - product) / product).abs() < 1e-15;
        assert!(exact(value("R"), value("N_A") * value("k_B")));
        assert!(exact(value("F"), value("N_A") * value("q_e")));
    }

    #[test]
    fn validate_symbol_not_reserved_rejects_reserved_symbols() {
        assert!(validate_symbol_not_reserved("pi").is_err());
        assert!(validate_symbol_not_reserved("e").is_err());
        assert!(validate_symbol_not_reserved("slope").is_err());
        assert!(validate_symbol_not_reserved("intercept").is_err());
        assert!(validate_symbol_not_reserved("h_first").is_err());
        assert!(validate_symbol_not_reserved("v_first2").is_err());
        assert!(validate_symbol_not_reserved("Q_last").is_err());
        assert!(validate_symbol_not_reserved("x_last2").is_err());
        assert!(validate_symbol_not_reserved("T").is_ok());
        assert!(validate_symbol_not_reserved("tau").is_ok());
        assert!(validate_symbol_not_reserved("V_g").is_ok());
        assert!(validate_symbol_not_reserved("first_h").is_ok());
        assert!(validate_symbol_not_reserved("h_max").is_ok());
    }

    #[tokio::test]
    async fn import_needs_a_teacher_and_valid_symbols() {
        let (pool, dir) = crate::computation::tests::setup().await;
        let state = crate::routes::tests::test_state(pool.clone(), &dir);
        let session = |role: &'static str| {
            let pool = pool.clone();
            async move {
                let token = session_token(&pool, role).await;
                let mut headers = HeaderMap::new();
                headers.insert(
                    axum::http::header::COOKIE,
                    format!("quantify_session={token}").parse().unwrap(),
                );
                headers
            }
        };
        let template = |symbol: &str| -> serde_json::Value {
            serde_json::json!({
                "schema_version": 1, "name": "Importada", "analysis_kind": "estadistico",
                "quantities": [{"symbol": symbol, "name": "x", "unit": "", "repeated": false}]
            })
        };
        let import = |headers: HeaderMap, symbol: &str| {
            import_practice(
                State(state.clone()),
                headers,
                Query(InstituteTarget::default()),
                Json(template(symbol)),
            )
        };
        let status = |r: Result<Json<db::Practice>, AppError>| {
            r.err()
                .map(|e| axum::response::IntoResponse::into_response(e).status())
        };
        assert_eq!(
            status(import(session("estudiante").await, "x").await),
            Some(axum::http::StatusCode::FORBIDDEN)
        );
        let teacher = session("docente").await;
        assert_eq!(
            status(import(teacher.clone(), "slope").await),
            Some(axum::http::StatusCode::BAD_REQUEST)
        );
        let problems_after_import = |extra: serde_json::Value| {
            let mut body = serde_json::json!({
                "schema_version": 1, "name": "Importada", "analysis_kind": "regresion_lineal",
                "parts": [
                    {"title": "Estática", "analysis_kind": "estadistico"},
                    {"title": "Serie", "analysis_kind": "regresion_lineal"}
                ],
                "sections": [
                    {"title": "A", "part": 0, "quantities": ["m"], "results": ["y"]},
                    {"title": "B", "part": 1, "quantities": ["h", "t"]}
                ],
                "quantities": [
                    {"symbol": "m", "name": "m", "unit": "g", "repeated": true, "per_point": false},
                    {"symbol": "h", "name": "h", "unit": "cm", "repeated": false},
                    {"symbol": "t", "name": "t", "unit": "s", "repeated": false}
                ],
                "results": [{"symbol": "y", "name": "y", "unit": "g", "formula": "2*m"}]
            });
            for (key, value) in extra.as_object().unwrap() {
                body[key] = value.clone();
            }
            let state = state.clone();
            let headers = teacher.clone();
            async move {
                let practice = import_practice(
                    State(state.clone()),
                    headers,
                    Query(InstituteTarget::default()),
                    Json(body),
                )
                .await
                .unwrap_or_else(|e| panic!("{}", e.message()))
                .0;
                let def = practices::definition(&state.pool, &practice.id)
                    .await
                    .unwrap()
                    .unwrap();
                let problems: Vec<String> = draft_problems(&def)
                    .into_iter()
                    .map(|p| p.message)
                    .collect();
                problems.join(" | ")
            }
        };
        let cases = [
            (
                serde_json::json!({"results": [{"symbol": "y", "name": "  ", "unit": "g", "formula": "2*m"}]}),
                "nombre",
            ),
            (
                serde_json::json!({"results": [{"symbol": "y", "name": "y", "unit": "g", "formula": "2*zzz"}]}),
                "zzz",
            ),
            (
                serde_json::json!({"results": [
                    {"symbol": "y", "name": "y", "unit": "g", "formula": "z"},
                    {"symbol": "z", "name": "z", "unit": "g", "formula": "y"}
                ]}),
                "ciclo",
            ),
            (
                serde_json::json!({"quantities": [
                    {"symbol": "m", "name": "m", "unit": "g", "repeated": true, "per_point": false,
                     "replicas_per_point": 2},
                    {"symbol": "h", "name": "h", "unit": "cm", "repeated": false},
                    {"symbol": "t", "name": "t", "unit": "s", "repeated": false}
                ]}),
                "réplicas",
            ),
            (
                serde_json::json!({"quantities": [
                    {"symbol": "m", "name": "m", "unit": "g", "repeated": true, "per_point": false},
                    {"symbol": "h", "name": "h", "unit": "cm", "repeated": false},
                    {"symbol": "t", "name": "t", "unit": "kg", "repeated": false,
                     "quantity": "tiempo", "input_widget": "cronometro"}
                ]}),
                "unidad de tiempo",
            ),
            (
                serde_json::json!({"results": [
                    {"symbol": "y", "name": "y", "unit": "cm", "formula": "2*m", "compare_with": "h"}
                ]}),
                "Comparar con",
            ),
            (
                serde_json::json!({"sections": [
                    {"title": "A", "part": 0, "quantities": ["m", "h"], "results": ["y"]},
                    {"title": "B", "part": 1, "quantities": ["t"]}
                ]}),
                "fuera de la parte",
            ),
            (
                serde_json::json!({"analysis_kind": "estadistico", "parts": [], "sections": [],
                    "intermediates": [{"symbol": "k", "name": "k", "unit": "", "formula": "zzz+1"}]}),
                "",
            ),
        ];
        for (extra, expected) in cases {
            let problems = problems_after_import(extra.clone()).await;
            assert!(problems.contains(expected), "{extra}: {problems}");
        }
        let not_a_template = import_practice(
            State(state.clone()),
            teacher.clone(),
            Query(InstituteTarget::default()),
            Json(serde_json::json!({"instruments": []})),
        )
        .await
        .unwrap_err();
        assert!(not_a_template
            .message()
            .contains("no es una práctica exportada"));
        let future = import_practice(
            State(state.clone()),
            teacher.clone(),
            Query(InstituteTarget::default()),
            Json(serde_json::json!({"schema_version": 2, "quantities": {"otra": "forma"}})),
        )
        .await
        .unwrap_err();
        assert!(future.message().contains("versión 2"));
        let typo = import_practice(
            State(state.clone()),
            teacher.clone(),
            Query(InstituteTarget::default()),
            Json(serde_json::json!({"schema_version": 1, "name": "X", "quantities": {"otra": "forma"}})),
        )
        .await
        .unwrap_err();
        assert!(typo.message().contains("formato inválido"));
        let library = list_library(State(state.clone()), teacher.clone())
            .await
            .unwrap()
            .0;
        assert_eq!(library.len(), practices::LIBRARY.len());
        for (key, _) in practices::LIBRARY {
            let created = create_from_library(
                State(state.clone()),
                teacher.clone(),
                Path(key.to_string()),
                Query(InstituteTarget::default()),
            )
            .await
            .unwrap_or_else(|e| panic!("{key}: {}", e.message()));
            assert!(created.name.ends_with("(desde plantilla)"), "{key}");
        }
        let from_library = create_from_library(
            State(state.clone()),
            teacher.clone(),
            Path("fluidos-1".into()),
            Query(InstituteTarget::default()),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(from_library.status, "borrador");
        assert_eq!(from_library.name, "Fluidos I (desde plantilla)");
        assert!(create_from_library(
            State(state.clone()),
            teacher.clone(),
            Path("no-existe".into()),
            Query(InstituteTarget::default())
        )
        .await
        .is_err());
        let created = import(teacher.clone(), "x").await.unwrap().0;
        assert_eq!(created.status, "borrador");
        let exported = export_practice(
            State(state.clone()),
            teacher.clone(),
            Path(created.id.clone()),
            Query(Default::default()),
        )
        .await
        .unwrap()
        .0;
        assert_eq!(exported.quantities[0].symbol, "x");
        let unpublished = export_practice(
            State(state.clone()),
            teacher.clone(),
            Path(created.id.clone()),
            Query(ExportQuery {
                version: practices::ExportSource::Publicada,
            }),
        )
        .await
        .unwrap_err();
        assert!(unpublished.message().contains("versión publicada"));
        for practice in db::practices(&pool).await.unwrap() {
            let exported = export_practice(
                State(state.clone()),
                teacher.clone(),
                Path(practice.id.clone()),
                Query(Default::default()),
            )
            .await
            .unwrap()
            .0;
            let imported = import_practice(
                State(state.clone()),
                teacher.clone(),
                Query(InstituteTarget::default()),
                Json(serde_json::to_value(exported).unwrap()),
            )
            .await
            .unwrap_or_else(|e| {
                let response = axum::response::IntoResponse::into_response(e);
                panic!("{}: {}", practice.id, response.status())
            });
            assert_eq!(imported.0.status, "borrador");
        }
    }

    #[tokio::test]
    async fn determinations_are_validated_and_guard_their_quantities() {
        let (pool, dir) = crate::computation::tests::setup().await;
        let state = crate::routes::tests::test_state(pool.clone(), &dir);
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("quantify_session={}", session_token(&pool, "docente").await)
                .parse()
                .unwrap(),
        );
        let template: practices::PracticeTemplate = serde_json::from_value(serde_json::json!({
            "schema_version": 1, "name": "Sin partes", "analysis_kind": "estadistico"
        }))
        .unwrap();
        let id = practices::import_template(&pool, &template, "u1")
            .await
            .unwrap()
            .id;
        let save = |body: serde_json::Value| {
            let state = state.clone();
            let headers = headers.clone();
            let id = id.clone();
            async move {
                set_practice_determinations(
                    State(state),
                    headers,
                    Path(id),
                    Json(serde_json::from_value(body).unwrap()),
                )
                .await
                .err()
                .map(|e| e.message().to_string())
            }
        };
        let quantity = |per_determination: bool| QuantityInput {
            symbol: "T".into(),
            name: "T".into(),
            unit: "s".into(),
            repeated: true,
            per_determination,
            ..Default::default()
        };

        let early = create_quantity(
            State(state.clone()),
            headers.clone(),
            Path(id.clone()),
            Json(quantity(true)),
        )
        .await
        .unwrap_err();
        assert!(
            early.message().contains("primero configurá"),
            "{}",
            early.message()
        );

        let bad =
            save(serde_json::json!({"determinations": {"count": 1, "label": "Medida"}})).await;
        assert!(bad.unwrap_or_default().contains("de 2 a"));
        let unnamed = save(serde_json::json!({"determinations": {"count": 3, "label": " "}})).await;
        assert!(unnamed.unwrap_or_default().contains("nombre"));
        assert_eq!(
            save(serde_json::json!({"determinations": {"count": 3, "label": "Medida", "average": true}})).await,
            None
        );
        let def = load_definition(&state, &id).await.unwrap();
        assert_eq!(def.determinations.as_ref().unwrap().count, 3);

        let _ = create_quantity(
            State(state.clone()),
            headers.clone(),
            Path(id.clone()),
            Json(quantity(true)),
        )
        .await
        .unwrap();
        let removal = save(serde_json::json!({"determinations": null})).await;
        assert!(
            removal
                .unwrap_or_default()
                .contains("no tiene determinaciones"),
            "quitar las determinaciones no debía dejar magnitudes repetidas sueltas"
        );

        let with_parts = set_practice_determinations(
            State(state.clone()),
            headers.clone(),
            Path("p2-cc".into()),
            Json(
                serde_json::from_value(
                    serde_json::json!({"determinations": {"count": 2, "label": "Medida"}}),
                )
                .unwrap(),
            ),
        )
        .await
        .err()
        .unwrap();
        assert!(with_parts.message().contains("tiene partes"));

        let def = load_definition(&state, "p2-cc").await.unwrap();
        let part = def
            .parts
            .iter()
            .find(|p| def.part_kind(p) == "estadistico")
            .unwrap()
            .id
            .clone();
        let part_determinations = || {
            set_part_determinations(
                State(state.clone()),
                headers.clone(),
                Path(("p2-cc".to_string(), part.clone())),
                Json(
                    serde_json::from_value(
                        serde_json::json!({"determinations": {"count": 2, "label": "Medida"}}),
                    )
                    .unwrap(),
                ),
            )
        };
        let _ = part_determinations().await.unwrap();

        let to_curve = set_part_kind(
            State(state.clone()),
            headers.clone(),
            Path(("p2-cc".to_string(), part.clone())),
            Json(PartKindBody {
                analysis_kind: "curva".into(),
            }),
        )
        .await
        .err()
        .unwrap();
        assert!(to_curve
            .message()
            .contains("solo para análisis estadístico"));
        let copy = practices::duplicate_practice(&pool, "p2-cc", "Copia", "u1")
            .await
            .unwrap()
            .unwrap();
        let copied = load_definition(&state, &copy.id).await.unwrap();
        assert_eq!(
            copied
                .parts
                .iter()
                .filter_map(|p| p.determinations.as_ref())
                .count(),
            1,
            "la copia conserva las determinaciones de la parte"
        );

        let practice_to_curve = set_practice_analysis_kind(
            State(state.clone()),
            headers.clone(),
            Path(id.clone()),
            Json(SetAnalysisKindBody {
                analysis_kind: "curva".into(),
            }),
        )
        .await
        .err()
        .unwrap();
        assert!(practice_to_curve
            .message()
            .contains("solo para análisis estadístico"));
        let new_part = create_part(
            State(state.clone()),
            headers.clone(),
            Path(id.clone()),
            Json(practices::PartInput {
                title: "Otra".into(),
                help_text: None,
            }),
        )
        .await
        .err()
        .unwrap();
        assert!(new_part.message().contains("antes de agregar partes"));

        let unplaced = create_quantity(
            State(state.clone()),
            headers.clone(),
            Path("p2-cc".into()),
            Json(quantity(true)),
        )
        .await
        .err()
        .unwrap();
        assert!(unplaced.message().contains("ubicala primero"));
    }

    #[test]
    fn a_part_that_stops_being_statistical_keeps_no_silent_determinations() {
        let def = practices::PracticeDefinition {
            analysis_kind: Some("curva".into()),
            parts: vec![
                practices::PracticePart {
                    id: "a".into(),
                    title: "A".into(),
                    determinations: Some(practices::Determinations {
                        count: 2,
                        label: "Medida".into(),
                        average: false,
                        display: Default::default(),
                    }),
                    ..Default::default()
                },
                practices::PracticePart {
                    id: "b".into(),
                    title: "B".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(located_structure_problems(&def)
            .iter()
            .any(|(m, _)| m.contains("\"A\" tiene determinaciones pero ya no es estadística")));
    }
}
