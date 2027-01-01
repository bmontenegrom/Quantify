use super::engines::analyze_with_scales;
use super::MeasurementInput;
use crate::db::{self, AuthUser};
use chrono::Utc;
use serde::Deserialize;
use std::collections::HashMap;
use std::num::NonZeroU64;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct FormSubmissionInput {
    pub course_id: String,
    pub group_id: String,
    pub practice_id: String,
    pub measurements: Vec<MeasurementInput>,
    #[serde(default)]
    pub meta: Option<serde_json::Value>,
    #[serde(default)]
    pub subgroup_number: Option<i64>,
    #[serde(default)]
    pub student_results: Vec<crate::db::StudentResultInput>,
    #[serde(default)]
    pub student_comment: Option<String>,
    #[serde(default)]
    pub practice_version: Option<i64>,
}

fn series_quantity_ids(
    definition: &crate::practices::PracticeDefinition,
) -> std::collections::HashSet<String> {
    if !crate::practices::is_point_based(definition.analysis_kind.as_deref()) {
        return Default::default();
    }
    definition
        .quantities
        .iter()
        .filter(|q| q.measured_per_point())
        .map(|q| q.id.clone())
        .collect()
}

pub(super) async fn insert_measurements(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    measurements: &[MeasurementInput],
    series: &std::collections::HashSet<String>,
) -> anyhow::Result<()> {
    for measurement in measurements {
        let rows: Vec<(i64, i64, i64, f64, Option<f64>)> =
            if let Some(operators) = &measurement.operator_replicas {
                let u = measurement.given_u;
                operators
                    .iter()
                    .enumerate()
                    .flat_map(|(o, reps)| {
                        reps.iter()
                            .enumerate()
                            .map(move |(r, &v)| (o as i64, 0i64, r as i64, v, u))
                    })
                    .collect()
            } else if let Some(groups) = &measurement.point_replicas {
                groups
                    .iter()
                    .enumerate()
                    .flat_map(|(p, reps)| {
                        reps.iter()
                            .enumerate()
                            .map(move |(r, &v)| (0i64, p as i64, r as i64, v, None))
                    })
                    .collect()
            } else if measurement.given_u.is_some() {
                measurement
                    .values
                    .first()
                    .map(|&v| vec![(0i64, 0i64, 0i64, v, measurement.given_u)])
                    .unwrap_or_default()
            } else if series.contains(&measurement.quantity_id) {
                measurement
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| (0i64, i as i64, 0i64, v, None))
                    .collect()
            } else {
                measurement
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| (0i64, 0i64, i as i64, v, None))
                    .collect()
            };
        for (operator_index, point_index, replicate_index, value, value_u) in rows {
            let operator = measurement
                .operator_replicas
                .as_ref()
                .map(|_| operator_index as usize);
            let (instrument_id, scale_id) = measurement.instrument_for(operator);
            let (appreciation, appreciation_unit) =
                measurement.entered_appreciation(operator).unzip();
            sqlx::query(
                "INSERT INTO submission_measurements \
                 (id, submission_id, quantity_id, instrument_id, scale_id, \
                  operator_index, point_index, replicate_index, value, value_u, appreciation, \
                  appreciation_unit) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(submission_id)
            .bind(&measurement.quantity_id)
            .bind(instrument_id)
            .bind(scale_id)
            .bind(operator_index)
            .bind(point_index)
            .bind(replicate_index)
            .bind(value)
            .bind(value_u)
            .bind(appreciation)
            .bind(appreciation_unit.flatten())
            .execute(&mut *conn)
            .await?;
        }
    }
    Ok(())
}

pub async fn create_form_submission(
    pool: &sqlx::SqlitePool,
    user: &AuthUser,
    input: FormSubmissionInput,
) -> anyhow::Result<db::SubmissionDetail> {
    let subgroup_number = resolve_subgroup(pool, user, &input).await?;
    let crate::practices::PracticeVersion {
        id: version_id,
        definition,
        ..
    } = crate::practices::version_for_form(pool, &input.practice_id, input.practice_version)
        .await?;
    validate_student_results(&definition, &input.student_results)?;
    let prepared = prepare(
        pool,
        Some(&input.course_id),
        &definition,
        &input.measurements,
        input.meta.as_ref(),
        false,
    )
    .await?;
    let student_comment = input
        .student_comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let row = NewSubmission {
        id: &id,
        course_id: &input.course_id,
        group_id: &input.group_id,
        practice_id: &input.practice_id,
        student_results: &input.student_results,
        user_id: &user.id,
        version_id: &version_id,
        subgroup_number,
        student_comment,
        now,
    };
    write_submission(pool, &row, &prepared).await?;

    db::submission_detail(pool, &id).await?.ok_or_else(|| {
        anyhow::Error::from(sqlx::Error::RowNotFound)
            .context("no se pudo leer la entrega recien creada")
    })
}

async fn resolve_subgroup(
    pool: &sqlx::SqlitePool,
    user: &AuthUser,
    input: &FormSubmissionInput,
) -> anyhow::Result<Option<i64>> {
    if db::is_course_staff(pool, user, &input.course_id).await?
        || !db::is_course_member(pool, &input.course_id, &user.id).await?
    {
        return Ok(input.subgroup_number);
    }
    let assigned = db::resolve_user_subgroup(pool, &user.id, &input.group_id, &input.practice_id)
        .await?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "No tenés un subgrupo asignado para esta práctica. \
                 Pedile al docente que te asigne un subgrupo."
            )
        })?;
    match input.subgroup_number {
        Some(t) if t != assigned => anyhow::bail!(
            "Tu subgrupo asignado para esta práctica es el {assigned}, no el {t}. \
             Revisá el subgrupo del formulario y volvé a entregar: lo que cargaste queda \
             guardado como borrador."
        ),
        _ => Ok(Some(assigned)),
    }
}

async fn check_subgroup(
    conn: &mut sqlx::SqliteConnection,
    row: &NewSubmission<'_>,
) -> anyhow::Result<()> {
    let Some(t) = row.subgroup_number else {
        return Ok(());
    };
    let subgroup_count: Option<(i64,)> =
        sqlx::query_as("SELECT subgroup_count FROM lab_groups WHERE id = ?1")
            .bind(row.group_id)
            .fetch_optional(&mut *conn)
            .await?;
    if let Some((count,)) = subgroup_count {
        if t < 1 || t > count {
            anyhow::bail!("El número de subgrupo {t} no es válido para este grupo (1..={count})");
        }
    }
    if db::find_existing_report(&mut *conn, row.practice_id, row.group_id, t)
        .await?
        .is_some()
    {
        anyhow::bail!(
            "Ya existe un informe para el subgrupo {t} en esta práctica. \
             Si sos parte de ese subgrupo, aceptá la invitación desde tus notificaciones."
        );
    }
    Ok(())
}

struct Prepared {
    measurements: Vec<MeasurementInput>,
    analysis_json: String,
    meta_json: Option<String>,
    series: std::collections::HashSet<String>,
}

fn common_used(m: &MeasurementInput) -> bool {
    let operators = m.operator_instruments.as_deref().unwrap_or_default();
    match &m.operator_replicas {
        Some(groups) => groups
            .iter()
            .enumerate()
            .any(|(k, reps)| !reps.is_empty() && k >= operators.len()),
        None => match &m.point_replicas {
            Some(groups) => groups.iter().any(|reps| !reps.is_empty()),
            None => !m.values.is_empty(),
        },
    }
}

fn place(
    definition: &crate::practices::PracticeDefinition,
    q: &db::PracticeQuantity,
    determination: usize,
) -> String {
    let quantity = format!("\"{}\" ({})", q.name, q.symbol);
    if determination == 0 {
        return quantity;
    }
    let label = definition
        .quantity_determinations(&q.symbol)
        .map(|d| d.label.trim())
        .filter(|l| !l.is_empty())
        .unwrap_or("determinación");
    format!("{quantity}, {label} {determination}")
}

pub(super) async fn check_instruments(
    pool: &sqlx::SqlitePool,
    course_id: Option<&str>,
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> anyhow::Result<()> {
    let mut instruments: std::collections::HashMap<&str, Option<(String, String)>> =
        Default::default();
    for m in measurements {
        let Some(q) = definition.quantities.iter().find(|q| q.id == m.quantity_id) else {
            continue;
        };
        let operators = m.operator_instruments.as_deref().unwrap_or_default();
        let filled = m.operator_replicas.as_ref().map(|groups| {
            groups
                .iter()
                .enumerate()
                .filter(|(_, reps)| !reps.is_empty())
                .map(|(k, _)| k)
                .collect::<Vec<_>>()
        });
        let pairs = std::iter::once((0, m.instrument_id.as_deref(), m.scale_id.as_deref()))
            .filter(|_| common_used(m))
            .chain(filled.iter().flatten().filter_map(|&k| {
                operators
                    .get(k)
                    .map(|c| (k + 1, c.instrument_id.as_deref(), c.scale_id.as_deref()))
            }));
        for (k, instrument_id, scale_id) in pairs {
            let problem = match (instrument_id, scale_id) {
                (None, None) => continue,
                (None, Some(_)) => "elegiste una escala sin instrumento",
                (Some(id), _) => {
                    if !instruments.contains_key(id) {
                        let row = sqlx::query_as(
                            "SELECT course_id, quantity FROM instruments WHERE id = ?1",
                        )
                        .bind(id)
                        .fetch_optional(pool)
                        .await?;
                        instruments.insert(id, row);
                    }
                    match &instruments[id] {
                        None => "el instrumento elegido no existe",
                        Some((c, _)) if course_id.is_some_and(|course| course != c) => {
                            "el instrumento elegido no es de este curso"
                        }
                        Some((_, quantity))
                            if q.quantity
                                .as_deref()
                                .map(crate::magnitudes::canonical)
                                .filter(|s| !s.is_empty())
                                .is_some_and(|q| q != crate::magnitudes::canonical(quantity)) =>
                        {
                            "el instrumento elegido no mide esa magnitud"
                        }
                        Some(_) => continue,
                    }
                }
            };
            anyhow::bail!("{}: {problem}.", place(definition, q, k));
        }
    }
    Ok(())
}

pub(super) async fn check_appreciations(
    pool: &sqlx::SqlitePool,
    course_id: Option<&str>,
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> anyhow::Result<()> {
    let mut scales: std::collections::HashMap<&str, Option<(String, String)>> = Default::default();
    for m in measurements {
        let Some(q) = definition.quantities.iter().find(|q| q.id == m.quantity_id) else {
            continue;
        };
        let readings: Vec<Option<usize>> = match &m.operator_replicas {
            Some(groups) => groups
                .iter()
                .enumerate()
                .filter(|(_, reps)| !reps.is_empty())
                .map(|(k, _)| Some(k))
                .collect(),
            None => match &m.point_replicas {
                Some(groups) => groups.iter().any(|reps| !reps.is_empty()),
                None => !m.values.is_empty(),
            }
            .then_some(None)
            .into_iter()
            .collect(),
        };
        let operators = m.operator_instruments.as_deref().unwrap_or_default();
        let common = m
            .appreciation
            .filter(|_| !readings.is_empty())
            .map(|a| (0, a, m.scale_id.as_deref()));
        let own = readings.iter().flatten().filter_map(|&k| {
            let c = operators.get(k)?;
            Some((k + 1, c.appreciation?, c.scale_id.as_deref()))
        });
        let on_common: Vec<Option<usize>> = readings
            .iter()
            .copied()
            .filter(|&op| m.on_common_scale(op))
            .collect();
        let all_bring_their_own = on_common.iter().all(|op| {
            op.and_then(|k| operators.get(k))
                .is_some_and(|c| c.appreciation.is_some())
        });
        for (k, a, scale_id) in common.into_iter().chain(own) {
            let problem = if q.is_given {
                "una magnitud dato no usa apreciación"
            } else if !a.is_finite() || a <= 0.0 {
                "la apreciación tiene que ser un número mayor que 0"
            } else if k == 0 && on_common.is_empty() {
                "la apreciación solo se aplica a la escala común de la magnitud"
            } else if k == 0 && all_bring_their_own {
                "la apreciación de la magnitud no se usa: cada determinación en la escala común trae la suya"
            } else if let Some(id) = scale_id {
                if !scales.contains_key(id) {
                    let scale = sqlx::query_as(
                        "SELECT s.b_model, i.course_id FROM instrument_scales s \
                         JOIN instruments i ON i.id = s.instrument_id WHERE s.id = ?1",
                    )
                    .bind(id)
                    .fetch_optional(pool)
                    .await?;
                    scales.insert(id, scale);
                }
                match &scales[id] {
                    None => "la escala elegida no existe",
                    Some((_, c)) if course_id.is_some_and(|course| course != c) => {
                        "la escala elegida no es de este curso"
                    }
                    Some((b_model, _)) if b_model == "apreciacion" => continue,
                    Some(_) => "la escala elegida no usa apreciación",
                }
            } else {
                "elegiste una apreciación sin escala"
            };
            anyhow::bail!("{}: {problem}.", place(definition, q, k));
        }
    }
    Ok(())
}

pub(super) fn settle_appreciation_units(
    definition: &crate::practices::PracticeDefinition,
    measurements: &mut [MeasurementInput],
    scales: &std::collections::HashMap<String, db::InstrumentScale>,
    editing: bool,
) -> anyhow::Result<()> {
    for m in measurements {
        let Some(q) = definition.quantities.iter().find(|q| q.id == m.quantity_id) else {
            continue;
        };
        let has_readings =
            |groups: &Option<Vec<Vec<f64>>>| groups.iter().flatten().any(|reps| !reps.is_empty());
        let any_readings = !m.values.is_empty()
            || has_readings(&m.point_replicas)
            || has_readings(&m.operator_replicas);
        let common = (
            any_readings,
            m.appreciation,
            &m.scale_id,
            &mut m.appreciation_unit,
        );
        let replicas = m.operator_replicas.as_deref().unwrap_or_default();
        let choices = m.operator_instruments.iter_mut().flatten().enumerate();
        let own = choices.map(|(k, c)| {
            (
                replicas.get(k).is_some_and(|reps| !reps.is_empty()),
                c.appreciation,
                &c.scale_id,
                &mut c.appreciation_unit,
            )
        });
        for (k, (read, appreciation, scale_id, entered_unit)) in
            std::iter::once(common).chain(own).enumerate()
        {
            if appreciation.is_none() {
                continue;
            }
            let unit = scale_id.as_ref().and_then(|id| scales.get(id));
            let unit = unit.map(|s| s.unit.clone());
            if read && entered_unit.is_some() && *entered_unit != unit {
                let warning = if editing {
                    "; al recargar se pierden los cambios sin guardar: copialos antes"
                } else {
                    ""
                };
                anyhow::bail!(
                    "{}: la unidad de la escala cambió desde que abriste el \
                     formulario; recargá la página y revisá la apreciación{warning}.",
                    place(definition, q, k)
                );
            }
            *entered_unit = unit;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct SeriesRecord {
    #[serde(default)]
    bins: Option<NonZeroU64>,
    #[serde(default)]
    discarded: Vec<f64>,
}

fn check_meta(meta: &serde_json::Value) -> anyhow::Result<()> {
    let objects = meta
        .as_object()
        .is_some_and(|records| records.values().all(|record| record.is_object()));
    if !objects || HashMap::<String, SeriesRecord>::deserialize(meta).is_err() {
        anyhow::bail!(
            "El registro de lecturas descartadas no tiene el formato esperado. \
             Recargá la página y volvé a entregar."
        );
    }
    Ok(())
}

async fn prepare(
    pool: &sqlx::SqlitePool,
    course_id: Option<&str>,
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
    meta: Option<&serde_json::Value>,
    editing: bool,
) -> anyhow::Result<Prepared> {
    if let Some(meta) = meta {
        check_meta(meta)?;
    }
    let mut measurements = super::with_fixed_values(&definition.quantities, measurements);
    check_appreciations(pool, course_id, definition, &measurements).await?;
    let (analysis, scales) = analyze_with_scales(pool, definition, &measurements).await?;
    settle_appreciation_units(definition, &mut measurements, &scales, editing)?;
    check_instruments(pool, course_id, definition, &measurements).await?;
    check_determination_groups(definition, &measurements)?;
    Ok(Prepared {
        analysis_json: serde_json::to_string(&analysis)?,
        meta_json: meta.map(serde_json::to_string).transpose()?,
        series: series_quantity_ids(definition),
        measurements,
    })
}

async fn write_submission(
    pool: &sqlx::SqlitePool,
    row: &NewSubmission<'_>,
    prepared: &Prepared,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    if db::course_archived(&mut tx, row.course_id).await? {
        anyhow::bail!(
            "El curso está archivado: ya no se aceptan entregas. \
             Lo que cargaste queda guardado como borrador."
        );
    }
    if db::is_unenrolled_student(&mut tx, row.course_id, row.user_id).await? {
        anyhow::bail!(
            "No estás inscripto en el curso: no podés entregar. \
             Lo que cargaste queda guardado como borrador."
        );
    }
    if db::has_report_for_practice(&mut tx, row.user_id, row.practice_id, row.course_id).await? {
        anyhow::bail!(
            "Ya estás en otro informe de esta práctica en el curso: no podés entregarla de nuevo. \
             Lo que cargaste queda guardado como borrador."
        );
    }
    if let Some(due) = db::late_in(
        &mut tx,
        Some(row.user_id),
        row.group_id,
        row.practice_id,
        Utc::now(),
    )
    .await?
    {
        anyhow::bail!(
            "{} Lo que cargaste queda guardado como borrador.",
            db::late_submission_message(due)
        );
    }
    check_subgroup(&mut tx, row).await?;
    insert_submission(&mut tx, row, prepared).await?;
    insert_owner(&mut tx, row.id, row.user_id, row.now).await?;
    db::drop_other_invitations(&mut tx, row.id, row.user_id).await?;
    invite_subgroup(&mut tx, row).await?;
    insert_measurements(&mut tx, row.id, &prepared.measurements, &prepared.series).await?;
    if !row.student_results.is_empty() {
        db::save_student_results_in(&mut tx, row.id, row.student_results).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn invite_subgroup(
    conn: &mut sqlx::SqliteConnection,
    row: &NewSubmission<'_>,
) -> anyhow::Result<()> {
    let Some(t) = row.subgroup_number else {
        return Ok(());
    };
    db::invite_subgroup_members(
        conn,
        row.id,
        row.group_id,
        row.practice_id,
        t,
        row.user_id,
        row.now,
    )
    .await
    .map_err(|e| {
        tracing::error!(
            error = ?e,
            submission_id = row.id,
            group_id = row.group_id,
            practice_id = row.practice_id,
            subgroup_number = t,
            "no se pudo invitar al subgrupo"
        );
        anyhow::anyhow!(
            "No se pudo invitar a los integrantes de tu subgrupo, así que la entrega no se guardó. \
             Lo que cargaste queda guardado como borrador: volvé a entregar en un momento."
        )
    })
}

struct NewSubmission<'a> {
    id: &'a str,
    course_id: &'a str,
    group_id: &'a str,
    practice_id: &'a str,
    student_results: &'a [db::StudentResultInput],
    user_id: &'a str,
    version_id: &'a str,
    subgroup_number: Option<i64>,
    student_comment: Option<&'a str>,
    now: chrono::DateTime<Utc>,
}

async fn insert_submission(
    conn: &mut sqlx::SqliteConnection,
    row: &NewSubmission<'_>,
    prepared: &Prepared,
) -> anyhow::Result<()> {
    let inserted = sqlx::query(
        r#"
        INSERT INTO submissions (
            id, student_name, group_name, course, practice_id, file_name, csv_path,
            analysis_json, status, submitted_at, submitted_by_user_id, course_id, group_id,
            entry_mode, measurement_meta_json, subgroup_number, student_comment,
            practice_version_id
        )
        SELECT
            ?1,
            u.display_name,
            g.name,
            c.name,
            ?5,
            '(formulario)',
            '',
            ?6,
            'pendiente',
            ?7,
            u.id,
            c.id,
            g.id,
            'form',
            ?8,
            ?9,
            ?10,
            ?11
        FROM users u, lab_groups g, courses c, practices p
        WHERE u.id = ?2 AND g.id = ?3 AND c.id = ?4
            AND p.id = ?5 AND p.current_version_id = ?11
        "#,
    )
    .bind(row.id)
    .bind(row.user_id)
    .bind(row.group_id)
    .bind(row.course_id)
    .bind(row.practice_id)
    .bind(&prepared.analysis_json)
    .bind(row.now)
    .bind(&prepared.meta_json)
    .bind(row.subgroup_number)
    .bind(row.student_comment)
    .bind(row.version_id)
    .execute(&mut *conn)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE constraint failed") {
            anyhow::anyhow!(
                "Otro integrante ya creó el informe de este subgrupo. \
                 Aceptá la invitación desde tus notificaciones."
            )
        } else {
            anyhow::Error::from(e)
        }
    })?;

    if inserted.rows_affected() == 0 {
        let current: Option<String> =
            sqlx::query_scalar("SELECT current_version_id FROM practices WHERE id = ?1")
                .bind(row.practice_id)
                .fetch_one(&mut *conn)
                .await?;
        if current.as_deref() != Some(row.version_id) {
            anyhow::bail!(
                "La práctica se actualizó mientras entregabas: recargá la página (lo que \
                 cargaste queda guardado como borrador)."
            );
        }
        anyhow::bail!("el curso o el grupo indicados no existen");
    }

    Ok(())
}

async fn insert_owner(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
    user_id: &str,
    now: chrono::DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at)
        VALUES (?1, ?2, 'owner', 'accepted', ?3, ?3)
        "#,
    )
    .bind(id)
    .bind(user_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Rechaza los resultados del estudiante con símbolos que la práctica no pide.
///
/// ```
/// use quantify::computation::validate_student_results;
/// use quantify::db::{PracticeResult, StudentResultInput};
/// use quantify::practices::PracticeDefinition;
/// let g = PracticeResult {
///     id: "r".into(), practice_id: "p".into(), symbol: "g".into(), name: "g".into(),
///     unit: "m/s2".into(), formula: "L".into(), position: 0, tolerance: None,
///     is_final: true, has_uncertainty: true,
///     ..Default::default()
/// };
/// let def = PracticeDefinition { results: vec![g], ..Default::default() };
/// let result = |symbol: &str| StudentResultInput { symbol: symbol.into(), value: 9.8, u_expanded: None };
/// assert!(validate_student_results(&def, &[result("g")]).is_ok());
/// assert!(validate_student_results(&def, &[result("h")]).is_err());
/// ```
pub fn validate_student_results(
    definition: &crate::practices::PracticeDefinition,
    results: &[db::StudentResultInput],
) -> anyhow::Result<()> {
    check_student_result_symbols(definition, results).map_err(|e| anyhow::anyhow!(e))
}

/// Acepta mensurandos y agregados finales, `Re#k` por punto, y `g#k` o `g_medio` de un final que se repite.
///
/// ```
/// use quantify::computation::check_student_result_symbols;
/// use quantify::db::{PracticeResult, StudentResultInput};
/// use quantify::practices::PracticeDefinition;
/// let g = PracticeResult {
///     id: "r".into(), practice_id: "p".into(), symbol: "g".into(), name: "g".into(),
///     unit: "m/s2".into(), formula: "L".into(), position: 0, tolerance: None,
///     is_final: true, has_uncertainty: true,
///     ..Default::default()
/// };
/// let def = PracticeDefinition { results: vec![g], ..Default::default() };
/// let result = |symbol: &str| StudentResultInput { symbol: symbol.into(), value: 9.8, u_expanded: None };
/// assert!(check_student_result_symbols(&def, &[result("g")]).is_ok());
/// assert!(check_student_result_symbols(&def, &[result("h")]).is_err());
/// ```
pub fn check_student_result_symbols(
    definition: &crate::practices::PracticeDefinition,
    results: &[db::StudentResultInput],
) -> Result<(), String> {
    if results.is_empty() {
        return Ok(());
    }
    let symbols = ResultSymbols::new(definition);
    match results
        .iter()
        .map(|r| r.symbol.trim())
        .find(|s| !symbols.accepts(s))
    {
        Some(symbol) => Err(format!(
            "el simbolo \"{symbol}\" no es un mensurando de esta practica"
        )),
        None => Ok(()),
    }
}

struct ResultSymbols<'a> {
    finals: std::collections::HashSet<&'a str>,
    aggregates: std::collections::HashSet<&'a str>,
    point_symbols: std::collections::HashSet<&'a str>,
    repeated: Vec<(String, crate::practices::Determinations)>,
    averaged: Vec<String>,
}

impl<'a> ResultSymbols<'a> {
    fn new(definition: &'a crate::practices::PracticeDefinition) -> Self {
        ResultSymbols {
            finals: definition
                .results
                .iter()
                .filter(|r| r.is_final)
                .map(|r| r.symbol.as_str())
                .collect(),
            aggregates: definition
                .aggregates
                .iter()
                .filter(|a| a.is_final)
                .map(|a| a.symbol.as_str())
                .collect(),
            point_symbols: definition
                .point_results
                .iter()
                .map(|p| p.symbol.as_str())
                .collect(),
            repeated: definition.determination_results(),
            averaged: definition.averaged_results(),
        }
    }

    fn accepts(&self, symbol: &str) -> bool {
        match symbol.split_once('#') {
            Some((base, idx)) => self.accepts_indexed(base, idx),
            None => {
                (self.finals.contains(symbol) || self.aggregates.contains(symbol))
                    && !self.repeated.iter().any(|(s, _)| s == symbol)
                    || symbol.strip_suffix("_medio").is_some_and(|b| {
                        self.finals.contains(b) && self.averaged.iter().any(|a| a == b)
                    })
            }
        }
    }

    fn accepts_indexed(&self, base: &str, idx: &str) -> bool {
        let Ok(k) = idx.parse::<i64>() else {
            return false;
        };
        k.to_string() == idx
            && (self.point_symbols.contains(base) && k >= 0
                || self.finals.contains(base)
                    && self
                        .repeated
                        .iter()
                        .any(|(s, d)| s == base && (1..=d.count).contains(&k)))
    }
}

pub(crate) fn check_determination_groups(
    definition: &crate::practices::PracticeDefinition,
    measurements: &[MeasurementInput],
) -> anyhow::Result<()> {
    for q in definition
        .quantities
        .iter()
        .filter(|q| q.per_determination && !q.optional)
    {
        let Some(d) = definition.quantity_determinations(&q.symbol) else {
            continue;
        };
        let groups = measurements
            .iter()
            .find(|m| m.quantity_id == q.id)
            .and_then(|m| m.operator_replicas.as_deref())
            .unwrap_or_default();
        if let Some(k) = (0..d.count as usize).find(|&k| groups.get(k).is_none_or(Vec::is_empty)) {
            anyhow::bail!("\"{}\": falta cargar {} {}.", q.name, d.label.trim(), k + 1);
        }
    }
    Ok(())
}

pub async fn update_form_submission(
    pool: &sqlx::SqlitePool,
    submission_id: &str,
    measurements: &[MeasurementInput],
    student_results: Option<&[db::StudentResultInput]>,
    student_comment: Option<&str>,
    by_student: bool,
) -> anyhow::Result<db::SubmissionDetail> {
    let definition = crate::practices::submission_definition(pool, submission_id)
        .await?
        .ok_or(db::SubmissionConflict::Gone)?;
    if let Some(results) = student_results {
        validate_student_results(&definition, results)?;
    }

    let course_id = crate::courses::submission_course_row(pool, submission_id)
        .await?
        .flatten();
    let prepared = prepare(
        pool,
        course_id.as_deref(),
        &definition,
        measurements,
        None,
        true,
    )
    .await?;

    rewrite_submission(
        pool,
        submission_id,
        &prepared,
        student_results,
        student_comment,
        by_student,
    )
    .await?;

    db::submission_detail(pool, submission_id)
        .await?
        .ok_or_else(|| {
            anyhow::Error::from(sqlx::Error::RowNotFound)
                .context("no se pudo leer la entrega editada")
        })
}

async fn rewrite_submission(
    pool: &sqlx::SqlitePool,
    submission_id: &str,
    prepared: &Prepared,
    student_results: Option<&[db::StudentResultInput]>,
    student_comment: Option<&str>,
    by_student: bool,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    db::ensure_editable(&mut tx, submission_id, "modificar").await?;
    if by_student {
        db::ensure_submission_on_time_in(&mut tx, None, submission_id, Utc::now()).await?;
    }
    sqlx::query("UPDATE submissions SET analysis_json = ?2, student_comment = ?3 WHERE id = ?1")
        .bind(submission_id)
        .bind(&prepared.analysis_json)
        .bind(student_comment)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM submission_measurements WHERE submission_id = ?1")
        .bind(submission_id)
        .execute(&mut *tx)
        .await?;

    insert_measurements(
        &mut tx,
        submission_id,
        &prepared.measurements,
        &prepared.series,
    )
    .await?;
    if let Some(results) = student_results {
        db::save_student_results_in(&mut tx, submission_id, results).await?;
    }
    tx.commit().await?;
    Ok(())
}
