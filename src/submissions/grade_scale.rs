use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use std::collections::HashSet;
use uuid::Uuid;

use crate::db::clean_zero;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct ScaleStep {
    pub label: String,
    pub min_pct: f64,
    #[serde(default)]
    pub passing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct CourseOutcome {
    pub label: String,
    pub min_pct: f64,
}

/// Escala UdelaR que usa un curso sin escala guardada.
///
/// ```
/// use quantify::db::default_scale;
/// let scale = default_scale();
/// assert_eq!(scale.len(), 6);
/// assert_eq!((scale[0].label.as_str(), scale[0].min_pct), ("Excelente", 90.0));
/// assert!(scale[3].passing && !scale[4].passing);
/// assert_eq!(scale[5].min_pct, 0.0);
/// ```
pub fn default_scale() -> Vec<ScaleStep> {
    [
        ("Excelente", 90.0, true),
        ("Muy bueno", 75.0, true),
        ("Bueno", 60.0, true),
        ("Aceptable", 50.0, true),
        ("Insuficiente", 30.0, false),
        ("Muy insuficiente", 0.0, false),
    ]
    .into_iter()
    .map(|(label, min_pct, passing)| ScaleStep {
        label: label.into(),
        min_pct,
        passing,
    })
    .collect()
}

pub(crate) fn round_pct(min_pct: f64) -> f64 {
    clean_zero((min_pct * 100.0).round() / 100.0)
}

/// Limpia una escala antes de validarla: etiquetas sin espacios de borde, % con dos
/// decimales y cortes de mayor a menor.
///
/// ```
/// use quantify::db::{normalize_scale, ScaleStep};
/// let step = |label: &str, min_pct| ScaleStep { label: label.into(), min_pct, passing: false };
/// let scale = normalize_scale(vec![step(" B ", -0.0), step("A", 33.3333)]);
/// assert_eq!(scale, vec![step("A", 33.33), step("B", 0.0)]);
/// assert!(scale[1].min_pct.is_sign_positive());
/// ```
pub fn normalize_scale(steps: Vec<ScaleStep>) -> Vec<ScaleStep> {
    let mut steps: Vec<ScaleStep> = steps
        .into_iter()
        .map(|step| ScaleStep {
            label: step.label.trim().to_string(),
            min_pct: round_pct(step.min_pct),
            passing: step.passing,
        })
        .collect();
    steps.sort_by(|a, b| b.min_pct.total_cmp(&a.min_pct));
    steps
}

/// Limpia los estados antes de validarlos, sin cambiar su orden.
///
/// ```
/// use quantify::db::{normalize_outcomes, CourseOutcome};
/// let outcome = |label: &str, min_pct| CourseOutcome { label: label.into(), min_pct };
/// let outcomes = normalize_outcomes(vec![outcome(" A ", 5e-10), outcome("B", 50.004)]);
/// assert_eq!(outcomes, vec![outcome("A", 0.0), outcome("B", 50.0)]);
/// ```
pub fn normalize_outcomes(outcomes: Vec<CourseOutcome>) -> Vec<CourseOutcome> {
    outcomes
        .into_iter()
        .map(|outcome| CourseOutcome {
            label: outcome.label.trim().to_string(),
            min_pct: round_pct(outcome.min_pct),
        })
        .collect()
}

fn pct_text(min_pct: f64) -> String {
    round_pct(min_pct).to_string().replace('.', ",")
}

const MAX_LABEL_CHARS: usize = 60;
const MAX_ITEMS: usize = 30;

fn check_labels<'a>(
    labels: impl ExactSizeIterator<Item = &'a str>,
    what: &str,
) -> Result<(), String> {
    if labels.len() > MAX_ITEMS {
        return Err(format!("La lista admite hasta {MAX_ITEMS} filas."));
    }
    let mut seen = HashSet::new();
    for label in labels {
        let label = label.trim();
        if label.is_empty() {
            return Err(format!("Cada {what} necesita una etiqueta."));
        }
        if label.chars().count() > MAX_LABEL_CHARS {
            return Err(format!(
                "Cada etiqueta admite hasta {MAX_LABEL_CHARS} caracteres."
            ));
        }
        if !seen.insert(label.to_lowercase()) {
            return Err(format!("La etiqueta «{label}» está repetida."));
        }
    }
    Ok(())
}

fn check_pct(min_pct: f64) -> Result<(), String> {
    if min_pct.is_finite() && (0.0..=100.0).contains(&min_pct) {
        Ok(())
    } else {
        Err("El % mínimo tiene que estar entre 0 y 100.".into())
    }
}

/// Valida una escala completa antes de guardarla.
///
/// ```
/// use quantify::db::{default_scale, validate_scale};
/// assert!(validate_scale(&default_scale()).is_ok());
/// assert!(validate_scale(&[]).is_err());
/// ```
pub fn validate_scale(steps: &[ScaleStep]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("La escala necesita al menos un corte.".into());
    }
    check_labels(steps.iter().map(|s| s.label.as_str()), "corte")?;
    let mut cuts = Vec::with_capacity(steps.len());
    for step in steps {
        check_pct(step.min_pct)?;
        if cuts.contains(&step.min_pct) {
            return Err(format!(
                "Hay dos cortes que empiezan en {} %.",
                pct_text(step.min_pct)
            ));
        }
        cuts.push(step.min_pct);
    }
    if !cuts.contains(&0.0) {
        return Err("La escala necesita un corte en 0 %.".into());
    }
    let mut sorted: Vec<&ScaleStep> = steps.iter().collect();
    sorted.sort_by(|a, b| b.min_pct.total_cmp(&a.min_pct));
    if sorted.windows(2).any(|w| w[1].passing && !w[0].passing) {
        return Err("Un corte que aprueba no puede estar por debajo de uno que no aprueba.".into());
    }
    Ok(())
}

/// Valida la lista de estados del curso, en el orden dado.
///
/// ```
/// use quantify::db::{validate_outcomes, CourseOutcome};
/// let outcome = |label: &str, min_pct| CourseOutcome { label: label.into(), min_pct };
/// assert!(validate_outcomes(&[]).is_ok());
/// assert!(validate_outcomes(&[outcome("Exonera", 85.0), outcome("Reprueba", 0.0)]).is_ok());
/// assert!(validate_outcomes(&[outcome("Reprueba", 0.0), outcome("Exonera", 85.0)]).is_err());
/// ```
pub fn validate_outcomes(outcomes: &[CourseOutcome]) -> Result<(), String> {
    check_labels(outcomes.iter().map(|o| o.label.as_str()), "estado")?;
    for outcome in outcomes {
        check_pct(outcome.min_pct)?;
    }
    if outcomes.windows(2).any(|w| w[1].min_pct >= w[0].min_pct) {
        return Err("Cada estado tiene que empezar en un % menor que el anterior.".into());
    }
    if outcomes.last().is_some_and(|o| o.min_pct != 0.0) {
        return Err("El último estado tiene que empezar en 0 %.".into());
    }
    Ok(())
}

pub async fn course_scale(pool: &SqlitePool, course_id: &str) -> anyhow::Result<Vec<ScaleStep>> {
    let steps: Vec<ScaleStep> = sqlx::query_as(
        "SELECT label, min_pct, passing FROM grade_scale WHERE course_id = ?1 \
         ORDER BY min_pct DESC",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    Ok(if steps.is_empty() {
        default_scale()
    } else {
        steps
    })
}

pub async fn course_outcomes(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<CourseOutcome>> {
    Ok(sqlx::query_as(
        "SELECT label, min_pct FROM course_outcomes WHERE course_id = ?1 ORDER BY position",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

pub async fn replace_scale(
    pool: &SqlitePool,
    course_id: &str,
    steps: &[ScaleStep],
) -> anyhow::Result<Vec<ScaleStep>> {
    let mut tx = crate::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM grade_scale WHERE course_id = ?1")
        .bind(course_id)
        .execute(&mut *tx)
        .await?;
    for (position, step) in steps.iter().enumerate() {
        sqlx::query(
            "INSERT INTO grade_scale (id, course_id, label, min_pct, passing, position) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(course_id)
        .bind(&step.label)
        .bind(step.min_pct)
        .bind(step.passing)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(steps.to_vec())
}

pub async fn replace_outcomes(
    pool: &SqlitePool,
    course_id: &str,
    outcomes: &[CourseOutcome],
) -> anyhow::Result<Vec<CourseOutcome>> {
    let mut tx = crate::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM course_outcomes WHERE course_id = ?1")
        .bind(course_id)
        .execute(&mut *tx)
        .await?;
    for (position, outcome) in outcomes.iter().enumerate() {
        sqlx::query(
            "INSERT INTO course_outcomes (id, course_id, label, min_pct, position) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(course_id)
        .bind(&outcome.label)
        .bind(outcome.min_pct)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(outcomes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(label: &str, min_pct: f64) -> ScaleStep {
        ScaleStep {
            label: label.into(),
            min_pct,
            passing: min_pct >= 50.0,
        }
    }

    fn outcome(label: &str, min_pct: f64) -> CourseOutcome {
        CourseOutcome {
            label: label.into(),
            min_pct,
        }
    }

    #[test]
    fn the_default_scale_is_the_udelar_one() {
        let scale = default_scale();
        let rows: Vec<(&str, f64, bool)> = scale
            .iter()
            .map(|s| (s.label.as_str(), s.min_pct, s.passing))
            .collect();
        assert_eq!(
            rows,
            [
                ("Excelente", 90.0, true),
                ("Muy bueno", 75.0, true),
                ("Bueno", 60.0, true),
                ("Aceptable", 50.0, true),
                ("Insuficiente", 30.0, false),
                ("Muy insuficiente", 0.0, false),
            ]
        );
        assert!(validate_scale(&scale).is_ok());
    }

    #[test]
    fn a_valid_scale_may_come_in_any_order() {
        assert!(validate_scale(&[step("Mal", 0.0), step("Bien", 50.0)]).is_ok());
        assert!(validate_scale(&[step("Única", 0.0)]).is_ok());
    }

    #[test]
    fn an_invalid_scale_says_why() {
        let err = |steps: &[ScaleStep]| validate_scale(steps).unwrap_err();
        assert_eq!(err(&[]), "La escala necesita al menos un corte.");
        assert_eq!(
            err(&[step("Bien", 50.0), step("Mal", 10.0)]),
            "La escala necesita un corte en 0 %."
        );
        assert!(err(&[step("A", 50.0), step("B", 50.0), step("C", 0.0)]).contains("50 %"));
        assert_eq!(
            err(&[
                step("A", 100.0 / 3.0),
                step("B", 100.0 / 3.0),
                step("C", 0.0)
            ]),
            "Hay dos cortes que empiezan en 33,33 %."
        );
        assert_eq!(
            err(&normalize_scale(vec![step("A", 5e-10), step("B", 0.0)])),
            "Hay dos cortes que empiezan en 0 %."
        );
        assert_eq!(
            err(&normalize_scale(vec![
                step("A", 12.341),
                step("B", 12.339),
                step("C", 0.0)
            ])),
            "Hay dos cortes que empiezan en 12,34 %."
        );
        for bad in [-1.0, 100.5, f64::NAN, f64::INFINITY] {
            assert_eq!(
                err(&[step("A", bad), step("B", 0.0)]),
                "El % mínimo tiene que estar entre 0 y 100."
            );
        }
        assert_eq!(
            err(&[step("  ", 50.0), step("B", 0.0)]),
            "Cada corte necesita una etiqueta."
        );
        assert_eq!(
            err(&[step("Bien", 50.0), step("bien ", 0.0)]),
            "La etiqueta «bien» está repetida."
        );
        let failing_above_passing = [
            ScaleStep {
                label: "A".into(),
                min_pct: 90.0,
                passing: false,
            },
            step("B", 50.0),
            step("C", 0.0),
        ];
        assert_eq!(
            err(&failing_above_passing),
            "Un corte que aprueba no puede estar por debajo de uno que no aprueba."
        );
        assert_eq!(
            err(&[step("x".repeat(61).as_str(), 50.0), step("B", 0.0)]),
            "Cada etiqueta admite hasta 60 caracteres."
        );
        assert!(validate_scale(&[step("á".repeat(60).as_str(), 50.0), step("B", 0.0)]).is_ok());
        let many: Vec<ScaleStep> = (0..31).map(|i| step(&format!("N{i}"), i as f64)).collect();
        assert_eq!(err(&many), "La lista admite hasta 30 filas.");
        assert!(validate_scale(&many[..30]).is_ok());
    }

    #[test]
    fn the_twelve_point_template_is_valid() {
        let cuts = [
            95.0, 90.0, 85.0, 80.0, 75.0, 70.0, 65.0, 60.0, 55.0, 50.0, 35.0, 20.0, 0.0,
        ];
        let scale: Vec<ScaleStep> = cuts
            .iter()
            .enumerate()
            .map(|(i, &min_pct)| step(&(12 - i).to_string(), min_pct))
            .collect();
        assert!(validate_scale(&scale).is_ok());
    }

    #[test]
    fn outcomes_may_be_empty_or_strictly_decreasing_down_to_zero() {
        assert!(validate_outcomes(&[]).is_ok());
        assert!(validate_outcomes(&[outcome("Reprueba", 0.0)]).is_ok());
        assert!(validate_outcomes(&[
            outcome("Exonera", 85.0),
            outcome("Gana", 50.0),
            outcome("Reprueba", 0.0)
        ])
        .is_ok());
    }

    #[test]
    fn invalid_outcomes_say_why() {
        let err = |outcomes: &[CourseOutcome]| validate_outcomes(outcomes).unwrap_err();
        assert_eq!(
            err(&[outcome("Exonera", 85.0), outcome("Gana", 50.0)]),
            "El último estado tiene que empezar en 0 %."
        );
        let not_decreasing = "Cada estado tiene que empezar en un % menor que el anterior.";
        assert_eq!(
            err(&[outcome("A", 50.0), outcome("B", 50.0), outcome("C", 0.0)]),
            not_decreasing
        );
        assert_eq!(
            err(&[outcome("A", 0.0), outcome("B", 50.0)]),
            not_decreasing
        );
        assert_eq!(
            err(&[outcome("A", 101.0), outcome("B", 0.0)]),
            "El % mínimo tiene que estar entre 0 y 100."
        );
        assert_eq!(
            err(&[outcome("", 50.0), outcome("B", 0.0)]),
            "Cada estado necesita una etiqueta."
        );
        assert_eq!(
            err(&[outcome("Gana", 50.0), outcome("GANA", 0.0)]),
            "La etiqueta «GANA» está repetida."
        );
        assert_eq!(
            err(&[outcome(&"x".repeat(61), 50.0), outcome("B", 0.0)]),
            "Cada etiqueta admite hasta 60 caracteres."
        );
        let many: Vec<CourseOutcome> = (0..31)
            .map(|i| outcome(&format!("E{i}"), (30 - i) as f64))
            .collect();
        assert_eq!(err(&many), "La lista admite hasta 30 filas.");
        assert!(validate_outcomes(&many[1..]).is_ok());
        assert_eq!(
            err(&normalize_outcomes(vec![
                outcome("A", 5e-10),
                outcome("B", 0.0)
            ])),
            "Cada estado tiene que empezar en un % menor que el anterior."
        );
    }
}
