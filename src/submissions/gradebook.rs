use crate::courses::Course;
use crate::db::{clean_zero, next_position};
use crate::users::AuthUser;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

#[derive(Debug, Serialize, FromRow)]
pub struct GradeCategory {
    pub id: String,
    pub course_id: String,
    pub kind: String,
    pub name: String,
    pub equal_items: bool,
    pub total_points: Option<f64>,
    pub position: i64,
    #[sqlx(skip)]
    pub items: Vec<GradeComponent>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct GradeComponent {
    pub id: String,
    pub category_id: String,
    pub name: String,
    pub max_points: f64,
    pub weight_points: Option<f64>,
    pub position: i64,
    pub practice_id: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct GradeScore {
    pub component_id: String,
    pub student_id: String,
    pub raw_points: f64,
    pub comment: Option<String>,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct GradeScoreDetail {
    pub component_id: String,
    pub category_id: String,
    pub name: String,
    pub max_points: f64,
    pub weight_points: f64,
    pub raw_points: Option<f64>,
    pub normalized_points: f64,
    pub comment: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StudentGradeSummary {
    pub student: AuthUser,
    pub scores: Vec<GradeScoreDetail>,
    pub totals_by_category: Vec<GradeCategoryTotal>,
    pub total_points: f64,
    pub total_possible: f64,
    pub total_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct GradeCategoryTotal {
    pub category_id: String,
    pub name: String,
    pub kind: String,
    pub points: f64,
    pub possible: f64,
    pub pct: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct CourseGradebook {
    pub course: Course,
    pub categories: Vec<GradeCategory>,
    pub students: Vec<StudentGradeSummary>,
    pub scale: Vec<super::ScaleStep>,
    pub outcomes: Vec<super::CourseOutcome>,
}

#[derive(Debug, Deserialize)]
pub struct CreateGradeCategory {
    pub course_id: String,
    #[serde(flatten)]
    pub fields: GradeCategoryFields,
}

#[derive(Debug, Deserialize)]
pub struct GradeCategoryFields {
    pub kind: String,
    pub name: String,
    pub equal_items: bool,
    pub total_points: Option<f64>,
    #[serde(default)]
    pub expected_scores: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateGradeComponent {
    pub category_id: String,
    #[serde(flatten)]
    pub fields: GradeComponentFields,
}

#[derive(Debug, Deserialize)]
pub struct GradeComponentFields {
    pub name: String,
    pub max_points: f64,
    pub weight_points: Option<f64>,
    #[serde(default, deserialize_with = "nullable")]
    pub practice_id: Option<Option<String>>,
    #[serde(default)]
    pub expected_scores: i64,
}

fn chosen_practice(requested: Option<Option<String>>, current: Option<String>) -> Option<String> {
    match requested {
        None => current,
        Some(practice) => practice
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty()),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpsertGradeScore {
    pub component_id: String,
    pub student_id: String,
    #[serde(deserialize_with = "present")]
    pub raw_points: Option<f64>,
    #[serde(default, deserialize_with = "nullable")]
    pub comment: Option<Option<String>>,
}

fn nullable<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    Option::deserialize(deserializer)
}

pub const MIN_GRADE_POINTS: f64 = 0.01;

/// Indica si unos puntos llegan al mínimo de 0,01, tolerando el error de redondeo.
///
/// ```
/// use quantify::db::reaches_min_points;
/// assert!(reaches_min_points(0.29 / 29.0) && !reaches_min_points(0.009));
/// ```
pub fn reaches_min_points(points: f64) -> bool {
    points + 1e-9 >= MIN_GRADE_POINTS
}

const SHARE_TOO_SMALL: &str = "con items iguales cada item aportaria menos de 0,01";

pub const GRADE_KINDS: [&str; 6] = [
    "pregunta", "informe", "parcial", "examen", "concepto", "otro",
];

/// Aporte efectivo de cada ítem y total de la categoría.
///
/// ```
/// use quantify::db::category_weights;
/// assert_eq!(category_weights(true, Some(30.0), &[None; 4]), (vec![7.5; 4], 30.0));
/// ```
pub fn category_weights(
    equal_items: bool,
    total_points: Option<f64>,
    weights: &[Option<f64>],
) -> (Vec<f64>, f64) {
    if equal_items {
        let total = total_points.unwrap_or(0.0);
        (vec![total / weights.len() as f64; weights.len()], total)
    } else {
        let effective: Vec<f64> = weights.iter().map(|w| w.unwrap_or(0.0)).collect();
        let total = tidy(effective.iter().sum());
        (effective, total)
    }
}

fn tidy(value: f64) -> f64 {
    clean_zero((value * 1e9).round() / 1e9)
}

fn pct(points: f64, possible: f64) -> Option<f64> {
    (possible > 0.0).then(|| clean_zero(points / possible * 100.0))
}

const CATEGORY_COLUMNS: &str =
    "SELECT id, course_id, kind, name, equal_items, total_points, position FROM grade_categories";
const COMPONENT_COLUMNS: &str =
    "SELECT id, category_id, name, max_points, weight_points, position, practice_id FROM grade_components";

fn apply_weights(category: &mut GradeCategory) {
    let weights: Vec<Option<f64>> = category.items.iter().map(|i| i.weight_points).collect();
    let (effective, total) =
        category_weights(category.equal_items, category.total_points, &weights);
    for (item, weight) in category.items.iter_mut().zip(effective) {
        item.weight_points = Some(weight);
    }
    category.total_points = Some(total);
}

async fn category_by_id(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
) -> anyhow::Result<Option<GradeCategory>> {
    let category: Option<GradeCategory> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CATEGORY_COLUMNS} WHERE id = ?1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(mut category) = category else {
        return Ok(None);
    };
    category.items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COMPONENT_COLUMNS} WHERE category_id = ?1 ORDER BY position, name"
    )))
    .bind(id)
    .fetch_all(conn)
    .await?;
    apply_weights(&mut category);
    Ok(Some(category))
}

async fn effective_component(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
) -> anyhow::Result<Option<GradeComponent>> {
    let Some(component) = component_by_id(conn, id).await? else {
        return Ok(None);
    };
    let category = category_by_id(conn, &component.category_id).await?;
    Ok(category.and_then(|category| category.items.into_iter().find(|item| item.id == id)))
}

async fn component_by_id(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
) -> anyhow::Result<Option<GradeComponent>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COMPONENT_COLUMNS} WHERE id = ?1"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await?)
}

pub async fn create_grade_category(
    pool: &SqlitePool,
    input: CreateGradeCategory,
) -> anyhow::Result<GradeCategory> {
    let id = Uuid::new_v4().to_string();
    let mut tx = crate::db::begin_write(pool).await?;
    let position =
        next_position(&mut tx, "grade_categories", "course_id", &input.course_id).await?;
    let fields = input.fields;
    sqlx::query(
        "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, position, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&id)
    .bind(&input.course_id)
    .bind(fields.kind)
    .bind(fields.name.trim())
    .bind(fields.equal_items)
    .bind(fields.total_points.filter(|_| fields.equal_items))
    .bind(position)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    let category = category_by_id(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(category.expect("categoria recien creada"))
}

pub async fn update_grade_category(
    pool: &SqlitePool,
    id: &str,
    fields: GradeCategoryFields,
) -> anyhow::Result<Option<GradeCategory>> {
    let mut tx = crate::db::begin_write(pool).await?;
    let Some(old) = category_by_id(&mut tx, id).await? else {
        return Ok(None);
    };
    let count = old.items.len() as f64;
    if fields.equal_items
        && count > 0.0
        && !reaches_min_points(fields.total_points.unwrap_or(0.0) / count)
    {
        anyhow::bail!(SHARE_TOO_SMALL);
    }
    if old.equal_items && !fields.equal_items {
        sqlx::query(
            "UPDATE grade_components SET weight_points = ?2 / \
             (SELECT COUNT(*) FROM grade_components WHERE category_id = ?1) WHERE category_id = ?1",
        )
        .bind(id)
        .bind(old.total_points.unwrap_or(0.0))
        .execute(&mut *tx)
        .await?;
    }
    if old.kind == "informe" && fields.kind != "informe" {
        check_scores_seen(
            &mut tx,
            "cat.id = ?1 AND gs.source = 'informe'",
            id,
            fields.expected_scores,
            "la categoría",
        )
        .await?;
        for sql in [
            "DELETE FROM grade_scores WHERE source = 'informe' AND component_id IN \
             (SELECT id FROM grade_components WHERE category_id = ?1)",
            "UPDATE grade_components SET practice_id = NULL WHERE category_id = ?1",
        ] {
            sqlx::query(sql).bind(id).execute(&mut *tx).await?;
        }
    }
    sqlx::query(
        "UPDATE grade_categories SET kind = ?2, name = ?3, equal_items = ?4, total_points = ?5 WHERE id = ?1",
    )
    .bind(id)
    .bind(fields.kind)
    .bind(fields.name.trim())
    .bind(fields.equal_items)
    .bind(fields.total_points.filter(|_| fields.equal_items))
    .execute(&mut *tx)
    .await?;
    let category = category_by_id(&mut tx, id).await?;
    tx.commit().await?;
    Ok(category)
}

async fn check_scores_seen(
    conn: &mut sqlx::SqliteConnection,
    filter_sql: &str,
    id: &str,
    expected_scores: i64,
    place: &str,
) -> anyhow::Result<()> {
    let scores: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM grade_scores gs \
         JOIN grade_components gc ON gc.id = gs.component_id \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE {filter_sql} AND gs.raw_points IS NOT NULL \
         AND gs.student_id IN (SELECT u.id {COURSE_STUDENTS} AND cm.course_id = cat.course_id)"
    )))
    .bind(id)
    .fetch_one(conn)
    .await?;
    if scores > expected_scores {
        anyhow::bail!(
            "Hay {scores} {} en {place}; recargá y confirmá de nuevo.",
            if scores == 1 {
                "nota cargada"
            } else {
                "notas cargadas"
            }
        );
    }
    Ok(())
}

async fn delete_if_scores_seen(
    pool: &SqlitePool,
    table: &str,
    scores_sql: &str,
    id: &str,
    expected_scores: i64,
    place: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    check_scores_seen(
        &mut tx,
        &format!("{scores_sql} = ?1"),
        id,
        expected_scores,
        place,
    )
    .await?;
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM {table} WHERE id = ?1"
    )))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(done.rows_affected() > 0)
}

pub async fn delete_grade_category(
    pool: &SqlitePool,
    id: &str,
    expected_scores: i64,
) -> anyhow::Result<bool> {
    delete_if_scores_seen(
        pool,
        "grade_categories",
        "gc.category_id",
        id,
        expected_scores,
        "la categoría",
    )
    .await
}

async fn require_weight(
    conn: &mut sqlx::SqliteConnection,
    category_id: &str,
    weight_points: Option<f64>,
    new_items: f64,
) -> anyhow::Result<()> {
    let found: Option<(bool, Option<f64>, i64)> = sqlx::query_as(
        "SELECT equal_items, total_points, \
         (SELECT COUNT(*) FROM grade_components WHERE category_id = ?1) \
         FROM grade_categories WHERE id = ?1",
    )
    .bind(category_id)
    .fetch_optional(conn)
    .await?;
    let Some((equal, total, count)) = found else {
        anyhow::bail!("la categoria no existe");
    };
    if equal {
        if !reaches_min_points(total.unwrap_or(0.0) / (count as f64 + new_items)) {
            anyhow::bail!(SHARE_TOO_SMALL);
        }
    } else if !weight_points.is_some_and(reaches_min_points) {
        anyhow::bail!("el aporte del item tiene que ser al menos 0,01");
    }
    Ok(())
}

async fn check_report_link(
    conn: &mut sqlx::SqliteConnection,
    category_id: &str,
    component_id: &str,
    practice_id: Option<&str>,
    kept_link: bool,
    max_points: f64,
) -> anyhow::Result<()> {
    let Some(practice_id) = practice_id else {
        return Ok(());
    };
    let (kind, course_id): (String, String) =
        sqlx::query_as("SELECT kind, course_id FROM grade_categories WHERE id = ?1")
            .bind(category_id)
            .fetch_one(&mut *conn)
            .await?;
    if kind != "informe" {
        anyhow::bail!("solo los ítems de una categoría de informe se vinculan a una práctica");
    }
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND cp.practice_id = ?2 AND cp.enabled = 1 \
         AND p.status = 'publicada')",
    )
    .bind(&course_id)
    .bind(practice_id)
    .fetch_one(&mut *conn)
    .await?;
    if !enabled && !kept_link {
        anyhow::bail!("la práctica no está habilitada en el curso");
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE cat.course_id = ?1 AND gc.practice_id = ?2 AND gc.id <> ?3)",
    )
    .bind(&course_id)
    .bind(practice_id)
    .bind(component_id)
    .fetch_one(&mut *conn)
    .await?;
    if taken {
        anyhow::bail!("esa práctica ya tiene un ítem de informe");
    }
    let over: Vec<(String, String, Option<i64>, f64)> = sqlx::query_as(
        "SELECT s.student_name, s.group_name, s.subgroup_number, s.score FROM submissions s \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE COALESCE(s.course_id, g.course_id) = ?1 AND s.practice_id = ?2 AND s.score > ?3 \
         ORDER BY s.submitted_at",
    )
    .bind(&course_id)
    .bind(practice_id)
    .bind(max_points)
    .fetch_all(conn)
    .await?;
    if !over.is_empty() {
        let reviews: Vec<String> = over
            .into_iter()
            .map(|(student, group, subgroup, score)| {
                let subgroup = subgroup
                    .map(|n| format!(", subgrupo {n}"))
                    .unwrap_or_default();
                format!("{student} ({group}{subgroup}): {score} puntos")
            })
            .collect();
        anyhow::bail!(
            "hay revisiones de informe con puntos que superan el máximo del ítem: {}",
            reviews.join("; ")
        );
    }
    Ok(())
}

pub async fn create_grade_component(
    pool: &SqlitePool,
    input: CreateGradeComponent,
) -> anyhow::Result<GradeComponent> {
    let id = Uuid::new_v4().to_string();
    let mut tx = crate::db::begin_write(pool).await?;
    let fields = input.fields;
    require_weight(&mut tx, &input.category_id, fields.weight_points, 1.0).await?;
    let practice_id = chosen_practice(fields.practice_id, None);
    check_report_link(
        &mut tx,
        &input.category_id,
        &id,
        practice_id.as_deref(),
        false,
        fields.max_points,
    )
    .await?;
    let position = next_position(
        &mut tx,
        "grade_components",
        "category_id",
        &input.category_id,
    )
    .await?;
    sqlx::query(
        "INSERT INTO grade_components (id, category_id, name, max_points, weight_points, position, created_at, practice_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&id)
    .bind(&input.category_id)
    .bind(fields.name.trim())
    .bind(fields.max_points)
    .bind(fields.weight_points)
    .bind(position)
    .bind(Utc::now())
    .bind(&practice_id)
    .execute(&mut *tx)
    .await?;
    if let Some(practice_id) = &practice_id {
        sync_practice_grades(&mut tx, practice_id, &input.category_id).await?;
    }
    let component = effective_component(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(component.expect("item recien creado"))
}

pub async fn update_grade_component(
    pool: &SqlitePool,
    id: &str,
    fields: GradeComponentFields,
) -> anyhow::Result<Option<GradeComponent>> {
    let mut tx = crate::db::begin_write(pool).await?;
    let Some(old) = component_by_id(&mut tx, id).await? else {
        return Ok(None);
    };
    require_weight(&mut tx, &old.category_id, fields.weight_points, 0.0).await?;
    let practice_id = chosen_practice(fields.practice_id, old.practice_id.clone());
    check_report_link(
        &mut tx,
        &old.category_id,
        id,
        practice_id.as_deref(),
        old.practice_id == practice_id,
        fields.max_points,
    )
    .await?;
    let relinked = old.practice_id != practice_id;
    if relinked {
        let (seen, sql) = match (&old.practice_id, &practice_id) {
            (Some(_), Some(_)) => (
                "gc.id = ?1",
                "DELETE FROM grade_scores WHERE component_id = ?1",
            ),
            _ => (
                "gc.id = ?1 AND gs.source = 'informe'",
                "DELETE FROM grade_scores WHERE component_id = ?1 AND source = 'informe'",
            ),
        };
        check_scores_seen(&mut tx, seen, id, fields.expected_scores, "el ítem").await?;
        sqlx::query(sql).bind(id).execute(&mut *tx).await?;
    }
    let over: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM grade_scores gs \
         JOIN grade_components gc ON gc.id = gs.component_id \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE gs.component_id = ?1 AND gs.raw_points > ?2 \
         AND gs.student_id IN (SELECT u.id {COURSE_STUDENTS} AND cm.course_id = cat.course_id))"
    )))
    .bind(id)
    .bind(fields.max_points)
    .fetch_one(&mut *tx)
    .await?;
    if over {
        anyhow::bail!("hay notas que superan el nuevo máximo");
    }
    sqlx::query(
        "UPDATE grade_components SET name = ?2, max_points = ?3, \
         weight_points = ?4, practice_id = ?5 WHERE id = ?1",
    )
    .bind(id)
    .bind(fields.name.trim())
    .bind(fields.max_points)
    .bind(fields.weight_points)
    .bind(&practice_id)
    .execute(&mut *tx)
    .await?;
    if let Some(practice_id) = practice_id.as_deref().filter(|_| relinked) {
        sync_practice_grades(&mut tx, practice_id, &old.category_id).await?;
    }
    let component = effective_component(&mut tx, id).await?;
    tx.commit().await?;
    Ok(component)
}

pub async fn delete_grade_component(
    pool: &SqlitePool,
    id: &str,
    expected_scores: i64,
) -> anyhow::Result<bool> {
    delete_if_scores_seen(
        pool,
        "grade_components",
        "gc.id",
        id,
        expected_scores,
        "el ítem",
    )
    .await
}

pub async fn upsert_grade_score(pool: &SqlitePool, input: UpsertGradeScore) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    let component: Option<(f64, Option<String>, String)> = sqlx::query_as(
        "SELECT gc.max_points, gc.practice_id, cat.course_id FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id WHERE gc.id = ?1",
    )
    .bind(&input.component_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((max_points, practice_id, course_id)) = component else {
        return Err(anyhow::anyhow!("el componente de nota no existe"));
    };
    let Some(raw_points) = input.raw_points else {
        let comment: Option<String> = sqlx::query_scalar(
            "DELETE FROM grade_scores WHERE component_id = ?1 AND student_id = ?2 RETURNING comment",
        )
        .bind(&input.component_id)
        .bind(&input.student_id)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        if let Some(practice_id) = practice_id {
            sync_report_grade(&mut tx, &practice_id, &course_id, &input.student_id).await?;
            sqlx::query(
                "UPDATE grade_scores SET comment = ?3 WHERE component_id = ?1 AND student_id = ?2",
            )
            .bind(&input.component_id)
            .bind(&input.student_id)
            .bind(input.comment.unwrap_or(comment))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        return Ok(());
    };
    if raw_points > max_points {
        return Err(anyhow::anyhow!(
            "el puntaje supera el maximo del componente"
        ));
    }
    let enrolled: Option<(i64,)> = sqlx::query_as(
        r#"
        SELECT 1 FROM grade_components gc
        JOIN grade_categories cat ON cat.id = gc.category_id
        JOIN course_members cm ON cm.course_id = cat.course_id
        WHERE gc.id = ?1 AND cm.user_id = ?2
        "#,
    )
    .bind(&input.component_id)
    .bind(&input.student_id)
    .fetch_optional(&mut *tx)
    .await?;
    if enrolled.is_none() {
        return Err(anyhow::anyhow!(
            "el estudiante no esta inscripto en el curso"
        ));
    }

    sqlx::query(
        r#"
        INSERT INTO grade_scores (component_id, student_id, raw_points, comment, updated_at, source)
        VALUES (?1, ?2, ?3, ?4, ?5, 'manual')
        ON CONFLICT(component_id, student_id) DO UPDATE SET
            raw_points = excluded.raw_points,
            source = CASE WHEN grade_scores.source = 'informe'
                AND grade_scores.raw_points = excluded.raw_points THEN 'informe' ELSE 'manual' END,
            comment = CASE WHEN ?6 THEN grade_scores.comment ELSE excluded.comment END,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(input.component_id)
    .bind(input.student_id)
    .bind(raw_points)
    .bind(input.comment.clone().flatten())
    .bind(Utc::now())
    .bind(input.comment.is_none())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Serialize, FromRow)]
pub struct ReportItem {
    pub component_id: String,
    pub name: String,
    pub max_points: f64,
}

pub async fn report_item(
    conn: &mut sqlx::SqliteConnection,
    practice_id: &str,
    course_id: &str,
) -> anyhow::Result<Option<ReportItem>> {
    Ok(sqlx::query_as(
        "SELECT gc.id AS component_id, gc.name, gc.max_points FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE cat.course_id = ?1 AND gc.practice_id = ?2",
    )
    .bind(course_id)
    .bind(practice_id)
    .fetch_optional(conn)
    .await?)
}

#[derive(Debug, PartialEq)]
pub struct ReportScoreRejected(pub String);

impl std::fmt::Display for ReportScoreRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReportScoreRejected {}

/// Rechaza puntos de revisión nuevos sin ítem de informe vinculado o fuera de 0..=máximo.
///
/// ```
/// use quantify::db::check_report_score;
/// assert!(check_report_score(None, None, None).is_ok());
/// assert!(check_report_score(Some(7.0), None, Some(10.0)).is_ok());
/// assert!(check_report_score(Some(11.0), None, Some(10.0)).is_err());
/// assert!(check_report_score(Some(-1.0), None, Some(10.0)).is_err());
/// assert!(check_report_score(Some(7.0), None, None).is_err());
/// assert!(check_report_score(Some(7.0), Some(7.0), None).is_ok());
/// assert!(check_report_score(Some(8.0), Some(7.0), None).is_err());
/// ```
pub fn check_report_score(
    score: Option<f64>,
    stored: Option<f64>,
    max_points: Option<f64>,
) -> Result<(), ReportScoreRejected> {
    match (score, max_points) {
        (Some(_), None) if score != stored => Err(ReportScoreRejected(
            "la práctica no tiene un ítem de informe vinculado".into(),
        )),
        (Some(score), Some(max)) if !(0.0..=max).contains(&score) => Err(ReportScoreRejected(
            format!("los puntos tienen que estar entre 0 y {max}"),
        )),
        _ => Ok(()),
    }
}

async fn sync_practice_grades(
    conn: &mut sqlx::SqliteConnection,
    practice_id: &str,
    category_id: &str,
) -> anyhow::Result<()> {
    let course_id: String =
        sqlx::query_scalar("SELECT course_id FROM grade_categories WHERE id = ?1")
            .bind(category_id)
            .fetch_one(&mut *conn)
            .await?;
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT rm.user_id FROM report_members rm \
         JOIN submissions s ON s.id = rm.submission_id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE s.practice_id = ?1 AND COALESCE(s.course_id, g.course_id) = ?2 \
         AND rm.status = 'accepted'",
    )
    .bind(practice_id)
    .bind(&course_id)
    .fetch_all(&mut *conn)
    .await?;
    for user in members {
        sync_report_grade(&mut *conn, practice_id, &course_id, &user).await?;
    }
    Ok(())
}

pub async fn sync_report_grade(
    tx: &mut sqlx::SqliteConnection,
    practice_id: &str,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let Some(item) = report_item(&mut *tx, practice_id, course_id).await? else {
        return Ok(());
    };
    let manual: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grade_scores \
         WHERE component_id = ?1 AND student_id = ?2 AND source = 'manual')",
    )
    .bind(&item.component_id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if manual {
        return Ok(());
    }
    let score: Option<f64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT s.score FROM submissions s \
         JOIN report_members rm ON rm.submission_id = s.id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE s.practice_id = ?1 AND COALESCE(s.course_id, g.course_id) = ?2 AND rm.user_id = ?3 \
         AND rm.status = 'accepted' AND s.score IS NOT NULL AND s.status = 'aprobada' \
         AND rm.user_id IN (SELECT u.id {COURSE_STUDENTS} AND cm.course_id = ?2) \
         ORDER BY s.reviewed_at DESC LIMIT 1"
    )))
    .bind(practice_id)
    .bind(course_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(score) = score else {
        sqlx::query(
            "DELETE FROM grade_scores WHERE component_id = ?1 AND student_id = ?2 \
             AND source = 'informe'",
        )
        .bind(&item.component_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO grade_scores (component_id, student_id, raw_points, updated_at, source) \
         VALUES (?1, ?2, ?3, ?4, 'informe') \
         ON CONFLICT(component_id, student_id) DO UPDATE SET \
         raw_points = excluded.raw_points, updated_at = excluded.updated_at",
    )
    .bind(&item.component_id)
    .bind(user_id)
    .bind(score)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    Ok(())
}

pub async fn gradebook_for_user(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<Vec<CourseGradebook>> {
    let courses = if user.role.is_staff() {
        sqlx::query_as::<_, Course>(
            r#"
            SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id, u_sig_figs, notation
            FROM courses c
            WHERE ?1 = 'admin'
               OR EXISTS (SELECT 1 FROM course_staff cs WHERE cs.course_id = c.id AND cs.user_id = ?2)
               OR EXISTS (
                    SELECT 1 FROM institute_staff s
                    WHERE s.institute_id = c.institute_id AND s.user_id = ?2 AND s.manager = 1
               )
            ORDER BY term DESC, name
            "#,
        )
        .bind(user.role)
        .bind(&user.id)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, Course>(
            r#"
            SELECT c.id, c.name, c.term, c.active, c.submission_edit_hours, c.acceptance_window_hours, c.institute_id, c.u_sig_figs, c.notation
            FROM courses c
            JOIN course_members cm ON cm.course_id = c.id
            WHERE cm.user_id = ?1
            ORDER BY c.term DESC, c.name
            "#,
        )
        .bind(&user.id)
        .fetch_all(pool)
        .await?
    };

    let mut gradebooks = Vec::with_capacity(courses.len());
    for course in courses {
        let categories = grade_categories(pool, &course.id).await?;
        let students = if user.role.is_staff() {
            students_for_course(pool, &course.id).await?
        } else {
            vec![user.clone()]
        };

        let mut summaries = Vec::with_capacity(students.len());
        for student in students {
            summaries.push(student_grade_summary(pool, student, &categories).await?);
        }

        let scale = super::course_scale(pool, &course.id).await?;
        let outcomes = super::course_outcomes(pool, &course.id).await?;
        gradebooks.push(CourseGradebook {
            course,
            categories,
            students: summaries,
            scale,
            outcomes,
        });
    }

    Ok(gradebooks)
}

async fn grade_categories(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<GradeCategory>> {
    let mut categories: Vec<GradeCategory> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CATEGORY_COLUMNS} WHERE course_id = ?1 ORDER BY position, name"
    )))
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    let mut items: Vec<GradeComponent> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COMPONENT_COLUMNS} WHERE category_id IN (SELECT id FROM grade_categories WHERE course_id = ?1) \
         ORDER BY position, name"
    )))
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    for category in &mut categories {
        let (mine, rest) = items
            .into_iter()
            .partition(|item| item.category_id == category.id);
        items = rest;
        category.items = mine;
        apply_weights(category);
    }
    Ok(categories)
}

const COURSE_STUDENTS: &str = "FROM users u JOIN course_members cm ON cm.user_id = u.id \
     WHERE u.role = 'estudiante'";

async fn students_for_course(pool: &SqlitePool, course_id: &str) -> anyhow::Result<Vec<AuthUser>> {
    Ok(sqlx::query_as::<_, AuthUser>(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT u.id, u.username, u.email, u.display_name, u.role \
         {COURSE_STUDENTS} AND cm.course_id = ?1 ORDER BY u.display_name"
    )))
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

async fn student_grade_summary(
    pool: &SqlitePool,
    student: AuthUser,
    categories: &[GradeCategory],
) -> anyhow::Result<StudentGradeSummary> {
    let scores = sqlx::query_as::<_, GradeScore>(
        r#"
        SELECT component_id, student_id, raw_points, comment, source
        FROM grade_scores
        WHERE student_id = ?1
        "#,
    )
    .bind(&student.id)
    .fetch_all(pool)
    .await?;

    let mut details = Vec::new();
    let mut totals_by_category = Vec::with_capacity(categories.len());
    let mut total_points = 0.0;
    for category in categories {
        let mut points = 0.0;
        for item in &category.items {
            let score = scores.iter().find(|score| score.component_id == item.id);
            let raw_points = score.map(|score| score.raw_points);
            let weight_points = item.weight_points.unwrap_or(0.0);
            let normalized_points = raw_points
                .map(|raw| raw / item.max_points * weight_points)
                .unwrap_or(0.0);
            points += normalized_points;
            details.push(GradeScoreDetail {
                component_id: item.id.clone(),
                category_id: category.id.clone(),
                name: item.name.clone(),
                max_points: item.max_points,
                weight_points,
                raw_points,
                normalized_points: clean_zero(normalized_points),
                comment: score.and_then(|score| score.comment.clone()),
                source: score.map(|score| score.source.clone()),
            });
        }
        total_points += points;
        let possible = if category.items.is_empty() {
            0.0
        } else {
            category.total_points.unwrap_or(0.0)
        };
        totals_by_category.push(GradeCategoryTotal {
            category_id: category.id.clone(),
            name: category.name.clone(),
            kind: category.kind.clone(),
            points: tidy(points),
            possible,
            pct: pct(points, possible),
        });
    }

    let total_possible = tidy(totals_by_category.iter().map(|t| t.possible).sum());
    Ok(StudentGradeSummary {
        student,
        scores: details,
        totals_by_category,
        total_points: tidy(total_points),
        total_possible,
        total_pct: pct(total_points, total_possible),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_items_split_the_total_and_follow_the_item_count() {
        assert_eq!(
            category_weights(true, Some(30.0), &[None; 3]),
            (vec![10.0; 3], 30.0)
        );
        assert_eq!(
            category_weights(true, Some(30.0), &[Some(99.0), None, None, None]),
            (vec![7.5; 4], 30.0)
        );
    }

    #[test]
    fn unequal_items_add_up_to_the_category_total() {
        assert_eq!(
            category_weights(false, Some(99.0), &[Some(4.0), Some(6.0), None]),
            (vec![4.0, 6.0, 0.0], 10.0)
        );
    }

    #[test]
    fn summed_totals_drop_float_noise() {
        assert_eq!(
            category_weights(false, None, &[Some(0.1), Some(0.2)]).1,
            0.3
        );
        assert_eq!(tidy(0.1 + 0.2), 0.3);
    }

    #[test]
    fn a_missing_practice_keeps_the_link_and_a_blank_one_clears_it() {
        let current = || Some("p1".to_string());
        assert_eq!(chosen_practice(None, current()), current());
        assert_eq!(chosen_practice(Some(None), current()), None);
        assert_eq!(chosen_practice(Some(Some("  ".into())), current()), None);
        assert_eq!(
            chosen_practice(Some(Some(" p2 ".into())), current()),
            Some("p2".into())
        );
    }

    #[test]
    fn an_empty_category_has_nothing_to_earn() {
        assert_eq!(category_weights(true, Some(30.0), &[]), (vec![], 30.0));
        assert_eq!(category_weights(false, None, &[]), (vec![], 0.0));
        assert_eq!(pct(0.0, 0.0), None);
        assert_eq!(pct(7.5, 10.0), Some(75.0));
    }
}
