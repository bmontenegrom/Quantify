use super::{CourseOutcome, ScaleStep};
use crate::courses::Course;
use crate::db::{clean_zero, next_position};
use crate::users::AuthUser;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use std::collections::HashMap;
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
    pub min_pct: Option<f64>,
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
    pub scale_label: Option<String>,
    pub passing: Option<bool>,
    pub outcome: Option<String>,
    pub missing_minimums: Vec<MissingMinimum>,
    pub attendance: Vec<crate::courses::AttendanceCell>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MissingMinimum {
    pub category_id: String,
    pub name: String,
    pub min_pct: f64,
    pub pct: f64,
}

#[derive(Debug, Serialize)]
pub struct GradeCategoryTotal {
    pub category_id: String,
    pub name: String,
    pub kind: String,
    pub points: f64,
    pub possible: f64,
    pub pct: Option<f64>,
    pub min_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct CourseGradebook {
    pub course: Course,
    pub categories: Vec<GradeCategory>,
    pub students: Vec<StudentGradeSummary>,
    pub scale: Vec<super::ScaleStep>,
    pub outcomes: Vec<super::CourseOutcome>,
    pub attendance_practices: Vec<crate::courses::AttendancePractice>,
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
    #[serde(default, deserialize_with = "nullable")]
    pub min_pct: Option<Option<f64>>,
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

#[derive(Debug, Deserialize)]
pub struct SchemeItems {
    pub expected: Vec<SeenSchemeItem>,
    pub add: Vec<NewSchemeItem>,
    pub weights: Vec<SchemeItemWeight>,
}

#[derive(Debug, Deserialize)]
pub struct SeenSchemeItem {
    pub id: String,
    pub weight_points: f64,
    #[serde(deserialize_with = "present")]
    pub practice_id: Option<String>,
    pub kind: String,
}

#[derive(Debug, Deserialize)]
pub struct NewSchemeItem {
    pub kind: String,
    pub category_name: String,
    #[serde(flatten)]
    pub fields: GradeComponentFields,
}

impl NewSchemeItem {
    pub fn category_fields(&self) -> GradeCategoryFields {
        GradeCategoryFields {
            kind: self.kind.clone(),
            name: self.category_name.clone(),
            equal_items: false,
            total_points: None,
            min_pct: None,
            expected_scores: 0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SchemeItemWeight {
    pub id: String,
    pub weight_points: f64,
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

fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

pub const MIN_GRADE_POINTS: f64 = 0.01;
pub const MAX_GRADE_POINTS: f64 = 100_000.0;
pub const TOO_MANY_POINTS: &str = "Los puntos no pueden superar 100.000.";

/// Indica si unos puntos llegan al mínimo de 0,01, tolerando el error de redondeo.
///
/// ```
/// use quantify::db::reaches_min_points;
/// assert!(reaches_min_points(0.29 / 29.0) && !reaches_min_points(0.009));
/// assert!(!reaches_min_points(f64::INFINITY));
/// ```
pub fn reaches_min_points(points: f64) -> bool {
    points.is_finite() && points + 1e-9 >= MIN_GRADE_POINTS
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
    (possible > 0.0).then(|| tidy(points / possible * 100.0))
}

const CATEGORY_COLUMNS: &str =
    "SELECT id, course_id, kind, name, equal_items, total_points, position, min_pct FROM grade_categories";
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
    let mut tx = crate::db::begin_write(pool).await?;
    let id = insert_category(&mut tx, &input.course_id, input.fields).await?;
    let category = category_by_id(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(category.expect("categoria recien creada"))
}

async fn insert_category(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    fields: GradeCategoryFields,
) -> anyhow::Result<String> {
    let id = Uuid::new_v4().to_string();
    let position = next_position(&mut *conn, "grade_categories", "course_id", course_id).await?;
    sqlx::query(
        "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, position, created_at, min_pct) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )
    .bind(&id)
    .bind(course_id)
    .bind(fields.kind)
    .bind(fields.name.trim())
    .bind(fields.equal_items)
    .bind(fields.total_points.filter(|_| fields.equal_items))
    .bind(position)
    .bind(Utc::now())
    .bind(fields.min_pct.flatten())
    .execute(conn)
    .await?;
    Ok(id)
}

async fn make_items_individual(
    conn: &mut sqlx::SqliteConnection,
    category: &GradeCategory,
) -> anyhow::Result<()> {
    if !category.equal_items {
        return Ok(());
    }
    for item in &category.items {
        sqlx::query("UPDATE grade_components SET weight_points = ?2 WHERE id = ?1")
            .bind(&item.id)
            .bind(item.weight_points)
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query("UPDATE grade_categories SET equal_items = 0, total_points = NULL WHERE id = ?1")
        .bind(&category.id)
        .execute(conn)
        .await?;
    Ok(())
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
    if !fields.equal_items {
        make_items_individual(&mut tx, &old).await?;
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
    if old.kind == "pregunta" && fields.kind != "pregunta" {
        sqlx::query("UPDATE grade_components SET practice_id = NULL WHERE category_id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE grade_categories SET kind = ?2, name = ?3, equal_items = ?4, total_points = ?5, \
         min_pct = ?6 WHERE id = ?1",
    )
    .bind(id)
    .bind(fields.kind)
    .bind(fields.name.trim())
    .bind(fields.equal_items)
    .bind(fields.total_points.filter(|_| fields.equal_items))
    .bind(fields.min_pct.unwrap_or(old.min_pct))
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
    } else if weight_points.is_some_and(|points| points > MAX_GRADE_POINTS) {
        anyhow::bail!(TOO_MANY_POINTS);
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
) -> anyhow::Result<String> {
    let (kind, course_id): (String, String) =
        sqlx::query_as("SELECT kind, course_id FROM grade_categories WHERE id = ?1")
            .bind(category_id)
            .fetch_one(&mut *conn)
            .await?;
    let Some(practice_id) = practice_id else {
        return Ok(kind);
    };
    if kind != "informe" && kind != "pregunta" {
        anyhow::bail!("solo los ítems de informe o de pregunta se vinculan a una práctica");
    }
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND cp.practice_id = ?2 AND cp.enabled = 1 \
         AND (p.status = 'publicada' OR (?3 = 'pregunta' AND p.status <> 'borrador')))",
    )
    .bind(&course_id)
    .bind(practice_id)
    .bind(&kind)
    .fetch_one(&mut *conn)
    .await?;
    if !enabled && !kept_link {
        anyhow::bail!("la práctica no está habilitada en el curso");
    }
    if kind == "pregunta" {
        return Ok(kind);
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE cat.course_id = ?1 AND cat.kind = 'informe' AND gc.practice_id = ?2 \
         AND gc.id <> ?3)",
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
    Ok(kind)
}

pub async fn create_grade_component(
    pool: &SqlitePool,
    input: CreateGradeComponent,
) -> anyhow::Result<GradeComponent> {
    let mut tx = crate::db::begin_write(pool).await?;
    let id = insert_component(&mut tx, &input.category_id, input.fields).await?;
    let component = effective_component(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(component.expect("item recien creado"))
}

async fn insert_component(
    conn: &mut sqlx::SqliteConnection,
    category_id: &str,
    fields: GradeComponentFields,
) -> anyhow::Result<String> {
    let id = Uuid::new_v4().to_string();
    require_weight(&mut *conn, category_id, fields.weight_points, 1.0).await?;
    let practice_id = chosen_practice(fields.practice_id, None);
    check_report_link(
        &mut *conn,
        category_id,
        &id,
        practice_id.as_deref(),
        false,
        fields.max_points,
    )
    .await?;
    let position =
        next_position(&mut *conn, "grade_components", "category_id", category_id).await?;
    sqlx::query(
        "INSERT INTO grade_components (id, category_id, name, max_points, weight_points, position, created_at, practice_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&id)
    .bind(category_id)
    .bind(fields.name.trim())
    .bind(fields.max_points)
    .bind(fields.weight_points)
    .bind(position)
    .bind(Utc::now())
    .bind(&practice_id)
    .execute(&mut *conn)
    .await?;
    if let Some(practice_id) = &practice_id {
        sync_practice_grades(&mut *conn, practice_id, category_id).await?;
    }
    Ok(id)
}

fn name_item(name: &str, err: anyhow::Error) -> anyhow::Error {
    if err.downcast_ref::<sqlx::Error>().is_some() {
        return err;
    }
    anyhow::anyhow!("\"{}\": {err}", name.trim())
}

fn same_scheme(expected: &[SeenSchemeItem], categories: &[GradeCategory]) -> bool {
    let seen: HashMap<&str, &SeenSchemeItem> = expected
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let current: Vec<(&str, &GradeComponent)> = categories
        .iter()
        .flat_map(|c| c.items.iter().map(|item| (c.kind.as_str(), item)))
        .collect();
    expected.len() == current.len()
        && current.iter().all(|(kind, item)| {
            let points = item.weight_points.unwrap_or(0.0);
            seen.get(item.id.as_str()).is_some_and(|seen| {
                seen.kind == *kind
                    && seen.practice_id == item.practice_id
                    && (seen.weight_points - points).abs() <= 1e-9 * points.abs().max(1.0)
            })
        })
}

pub async fn save_scheme_items(
    pool: &SqlitePool,
    course_id: &str,
    input: SchemeItems,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    let mut categories = grade_categories(&mut tx, course_id).await?;
    if !same_scheme(&input.expected, &categories) {
        anyhow::bail!("El esquema cambió mientras lo editabas. Revisá la tabla y volvé a guardar.");
    }
    for item in input.weights {
        let found = categories.iter_mut().find_map(|category| {
            let name = category
                .items
                .iter()
                .find(|i| i.id == item.id)?
                .name
                .clone();
            Some((category, name))
        });
        let Some((category, name)) = found else {
            anyhow::bail!("Uno de los ítems ya no existe en este curso.");
        };
        make_items_individual(&mut tx, category).await?;
        category.equal_items = false;
        require_weight(&mut tx, &category.id, Some(item.weight_points), 0.0)
            .await
            .map_err(|err| name_item(&name, err))?;
        sqlx::query("UPDATE grade_components SET weight_points = ?2 WHERE id = ?1")
            .bind(&item.id)
            .bind(item.weight_points)
            .execute(&mut *tx)
            .await?;
    }
    for item in input.add {
        let practice_id = chosen_practice(item.fields.practice_id.clone(), None);
        let target: Option<String> = sqlx::query_scalar(
            "SELECT id FROM grade_categories cat WHERE course_id = ?1 AND kind = ?2 \
             ORDER BY EXISTS (SELECT 1 FROM grade_components gc \
             WHERE gc.category_id = cat.id AND gc.practice_id = ?3) DESC, position, name LIMIT 1",
        )
        .bind(course_id)
        .bind(&item.kind)
        .bind(practice_id)
        .fetch_optional(&mut *tx)
        .await?;
        let category_id = match target {
            Some(id) => {
                if let Some(category) = category_by_id(&mut tx, &id).await? {
                    make_items_individual(&mut tx, &category).await?;
                }
                id
            }
            None => insert_category(&mut tx, course_id, item.category_fields()).await?,
        };
        let name = item.fields.name.clone();
        insert_component(&mut tx, &category_id, item.fields)
            .await
            .map_err(|err| name_item(&name, err))?;
    }
    tx.commit().await?;
    Ok(())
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
    let kind = check_report_link(
        &mut tx,
        &old.category_id,
        id,
        practice_id.as_deref(),
        old.practice_id == practice_id,
        fields.max_points,
    )
    .await?;
    let relinked = old.practice_id != practice_id && kind == "informe";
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
        "SELECT gc.max_points, CASE WHEN cat.kind = 'informe' THEN gc.practice_id END, \
         cat.course_id FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id WHERE gc.id = ?1",
    )
    .bind(&input.component_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((max_points, practice_id, course_id)) = component else {
        return Err(anyhow::anyhow!("el componente de nota no existe"));
    };
    let Some(raw_points) = input.raw_points else {
        let enrolled_admin: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM course_members cm JOIN users u ON u.id = cm.user_id \
             WHERE cm.course_id = ?1 AND cm.user_id = ?2 AND u.role = 'admin')",
        )
        .bind(&course_id)
        .bind(&input.student_id)
        .fetch_one(&mut *tx)
        .await?;
        anyhow::ensure!(
            !enrolled_admin,
            "el estudiante no esta inscripto en el curso"
        );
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
        JOIN users u ON u.id = cm.user_id AND u.role <> 'admin'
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
         WHERE cat.course_id = ?1 AND cat.kind = 'informe' AND gc.practice_id = ?2",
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
    let (course_id, kind): (String, String) =
        sqlx::query_as("SELECT course_id, kind FROM grade_categories WHERE id = ?1")
            .bind(category_id)
            .fetch_one(&mut *conn)
            .await?;
    if kind != "informe" {
        return Ok(());
    }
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
    let score: Option<f64> = sqlx::query_scalar(
        "SELECT s.score FROM submissions s \
         JOIN report_members rm ON rm.submission_id = s.id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE s.practice_id = ?1 AND COALESCE(s.course_id, g.course_id) = ?2 AND rm.user_id = ?3 \
         AND rm.status = 'accepted' AND s.score IS NOT NULL AND s.status = 'aprobada' \
         AND EXISTS (SELECT 1 FROM course_members cm WHERE cm.course_id = ?2 AND cm.user_id = ?3) \
         ORDER BY s.reviewed_at DESC LIMIT 1",
    )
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
        sqlx::query_as::<_, Course>(concat!(
            r#"
            SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id, u_sig_figs, notation, results_published
            FROM courses c
            WHERE ?2 = 'admin' OR "#,
            crate::courses::course_staff_sql!("c.id", "?1"),
            " ORDER BY term DESC, name"
        ))
        .bind(&user.id)
        .bind(user.role)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as::<_, Course>(
            r#"
            SELECT c.id, c.name, c.term, c.active, c.submission_edit_hours, c.acceptance_window_hours, c.institute_id, c.u_sig_figs, c.notation, c.results_published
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

    let only = (!user.role.is_staff()).then_some(user);
    let mut gradebooks = Vec::with_capacity(courses.len());
    for course in courses {
        gradebooks.push(course_gradebook(pool, course, only).await?);
    }
    Ok(gradebooks)
}

pub async fn course_gradebook(
    pool: &SqlitePool,
    course: Course,
    only: Option<&AuthUser>,
) -> anyhow::Result<CourseGradebook> {
    let mut categories = grade_categories(&mut *pool.acquire().await?, &course.id).await?;
    let students = match only {
        Some(user) => vec![user.clone()],
        None => students_for_course(pool, &course.id).await?,
    };
    let mut scale = super::course_scale(pool, &course.id).await?;
    let mut outcomes = super::course_outcomes(pool, &course.id).await?;

    let attendance = crate::courses::course_attendance(
        &mut *pool.acquire().await?,
        &course.id,
        only.map(|user| user.id.as_str()),
    )
    .await?;
    let mut summaries = Vec::with_capacity(students.len());
    for student in students {
        let mut summary =
            student_grade_summary(pool, student, &categories, &scale, &outcomes).await?;
        summary.attendance = attendance.cells(&summary.student.id);
        summaries.push(summary);
    }

    if only.is_some() && !course.results_published {
        scale.clear();
        outcomes.clear();
        categories.iter_mut().for_each(|c| c.min_pct = None);
        summaries.iter_mut().for_each(hide_result);
    }
    Ok(CourseGradebook {
        course,
        categories,
        students: summaries,
        scale,
        outcomes,
        attendance_practices: attendance.practices,
    })
}

async fn grade_categories(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
) -> anyhow::Result<Vec<GradeCategory>> {
    let mut categories: Vec<GradeCategory> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{CATEGORY_COLUMNS} WHERE course_id = ?1 ORDER BY position, name"
    )))
    .bind(course_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut items: Vec<GradeComponent> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{COMPONENT_COLUMNS} WHERE category_id IN (SELECT id FROM grade_categories WHERE course_id = ?1) \
         ORDER BY position, name"
    )))
    .bind(course_id)
    .fetch_all(conn)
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
     WHERE u.role <> 'admin'";

async fn students_for_course(pool: &SqlitePool, course_id: &str) -> anyhow::Result<Vec<AuthUser>> {
    Ok(sqlx::query_as::<_, AuthUser>(sqlx::AssertSqlSafe(format!(
        "SELECT DISTINCT u.id, u.username, u.email, u.display_name, u.role \
         {COURSE_STUDENTS} AND cm.course_id = ?1 ORDER BY u.display_name"
    )))
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

fn hide_result(summary: &mut StudentGradeSummary) {
    summary.scale_label = None;
    summary.passing = None;
    summary.outcome = None;
    summary.missing_minimums.clear();
    summary
        .totals_by_category
        .iter_mut()
        .for_each(|t| t.min_pct = None);
}

/// Corte de la escala que alcanza el % total: el de mayor `min_pct` que no lo supera.
///
/// ```
/// use quantify::db::{default_scale, scale_step};
/// let scale = default_scale();
/// assert_eq!(scale_step(Some(89.99), &scale).unwrap().label, "Muy bueno");
/// assert_eq!(scale_step(Some(90.0), &scale).unwrap().label, "Excelente");
/// assert!(scale_step(None, &scale).is_none());
/// ```
pub fn scale_step(total_pct: Option<f64>, scale: &[ScaleStep]) -> Option<&ScaleStep> {
    let total = total_pct?;
    scale
        .iter()
        .filter(|step| step.min_pct <= total)
        .max_by(|a, b| a.min_pct.total_cmp(&b.min_pct))
}

/// Categorías con mínimo cuyo % queda por debajo; sin ítems (`pct` vacío) no falta.
///
/// ```
/// use quantify::db::{missing_minimums, GradeCategoryTotal};
/// let total = |pct, min_pct| GradeCategoryTotal {
///     category_id: "c".into(), name: "Parciales".into(), kind: "parcial".into(),
///     points: 0.0, possible: 0.0, pct, min_pct,
/// };
/// assert_eq!(missing_minimums(&[total(Some(40.0), Some(50.0))]).len(), 1);
/// assert!(missing_minimums(&[total(None, Some(50.0)), total(Some(50.0), Some(50.0))]).is_empty());
/// ```
pub fn missing_minimums(totals: &[GradeCategoryTotal]) -> Vec<MissingMinimum> {
    totals
        .iter()
        .filter_map(|t| match (t.pct, t.min_pct) {
            (Some(pct), Some(min_pct)) if pct < min_pct => Some(MissingMinimum {
                category_id: t.category_id.clone(),
                name: t.name.clone(),
                min_pct,
                pct,
            }),
            _ => None,
        })
        .collect()
}

/// Estado del curso: el primero que alcanza el % total sin mínimos faltantes, si no el último.
///
/// ```
/// use quantify::db::{course_outcome, CourseOutcome};
/// let outcome = |label: &str, min_pct| CourseOutcome { label: label.into(), min_pct };
/// let outcomes = [outcome("Exonera", 80.0), outcome("Gana el curso", 50.0), outcome("Reprueba", 0.0)];
/// assert_eq!(course_outcome(Some(85.0), &[], &outcomes), Some("Exonera"));
/// assert_eq!(course_outcome(Some(60.0), &[], &outcomes), Some("Gana el curso"));
/// assert_eq!(course_outcome(None, &[], &outcomes), None);
/// assert_eq!(course_outcome(Some(85.0), &[], &[]), None);
/// ```
pub fn course_outcome<'a>(
    total_pct: Option<f64>,
    missing: &[MissingMinimum],
    outcomes: &'a [CourseOutcome],
) -> Option<&'a str> {
    let total = total_pct?;
    outcomes
        .iter()
        .find(|o| missing.is_empty() && o.min_pct <= total)
        .or(outcomes.last())
        .map(|o| o.label.as_str())
}

async fn student_grade_summary(
    pool: &SqlitePool,
    student: AuthUser,
    categories: &[GradeCategory],
    scale: &[ScaleStep],
    outcomes: &[CourseOutcome],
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
    Ok(summarize(student, &scores, categories, scale, outcomes))
}

fn summarize(
    student: AuthUser,
    scores: &[GradeScore],
    categories: &[GradeCategory],
    scale: &[ScaleStep],
    outcomes: &[CourseOutcome],
) -> StudentGradeSummary {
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
            min_pct: category.min_pct,
        });
    }

    let total_possible = tidy(totals_by_category.iter().map(|t| t.possible).sum());
    let total_pct = pct(total_points, total_possible);
    let step = scale_step(total_pct, scale);
    let missing = missing_minimums(&totals_by_category);
    StudentGradeSummary {
        student,
        scores: details,
        total_points: tidy(total_points),
        total_possible,
        total_pct,
        scale_label: step.map(|s| s.label.clone()),
        passing: step.map(|s| s.passing),
        outcome: course_outcome(total_pct, &missing, outcomes).map(str::to_string),
        missing_minimums: missing,
        totals_by_category,
        attendance: Vec::new(),
    }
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

    fn total(pct: Option<f64>, min_pct: Option<f64>) -> GradeCategoryTotal {
        GradeCategoryTotal {
            category_id: "c1".into(),
            name: "Parciales".into(),
            kind: "parcial".into(),
            points: 0.0,
            possible: 0.0,
            pct,
            min_pct,
        }
    }

    fn outcomes() -> Vec<CourseOutcome> {
        [
            ("Exonera", 80.0),
            ("Gana el curso", 50.0),
            ("Reprueba", 0.0),
        ]
        .into_iter()
        .map(|(label, min_pct)| CourseOutcome {
            label: label.into(),
            min_pct,
        })
        .collect()
    }

    #[test]
    fn the_scale_picks_the_highest_cut_reached() {
        let scale = crate::db::default_scale();
        let label = |pct| scale_step(pct, &scale).map(|s| s.label.as_str());
        assert_eq!(label(Some(89.99)), Some("Muy bueno"));
        assert_eq!(label(Some(89.9999999995)), Some("Muy bueno"));
        assert_eq!(label(Some(49.9999999995)), Some("Insuficiente"));
        assert_eq!(label(Some(90.0)), Some("Excelente"));
        assert_eq!(label(Some(100.0)), Some("Excelente"));
        assert_eq!(label(Some(0.0)), Some("Muy insuficiente"));
        assert_eq!(label(None), None);
        assert!(scale_step(Some(50.0), &scale).unwrap().passing);
        assert!(!scale_step(Some(49.99), &scale).unwrap().passing);
    }

    #[test]
    fn a_category_without_items_never_misses_its_minimum() {
        assert!(missing_minimums(&[total(None, Some(50.0))]).is_empty());
        assert!(missing_minimums(&[total(Some(10.0), None)]).is_empty());
        assert!(missing_minimums(&[total(Some(50.0), Some(50.0))]).is_empty());
        assert_eq!(
            missing_minimums(&[total(Some(49.9999999995), Some(50.0))]).len(),
            1
        );
        assert_eq!(
            missing_minimums(&[total(Some(0.0), Some(50.0))]),
            vec![MissingMinimum {
                category_id: "c1".into(),
                name: "Parciales".into(),
                min_pct: 50.0,
                pct: 0.0,
            }]
        );
    }

    #[test]
    fn a_missing_minimum_drops_the_outcome_to_the_last() {
        let outcomes = outcomes();
        let missing = missing_minimums(&[total(Some(40.0), Some(50.0))]);
        assert_eq!(course_outcome(Some(95.0), &[], &outcomes), Some("Exonera"));
        assert_eq!(
            course_outcome(Some(79.99), &[], &outcomes),
            Some("Gana el curso")
        );
        assert_eq!(course_outcome(Some(10.0), &[], &outcomes), Some("Reprueba"));
        assert_eq!(
            course_outcome(Some(79.9999999995), &[], &outcomes),
            Some("Gana el curso")
        );
        assert_eq!(
            course_outcome(Some(95.0), &missing, &outcomes),
            Some("Reprueba")
        );
        assert_eq!(course_outcome(Some(95.0), &[], &[]), None);
        assert_eq!(course_outcome(None, &[], &outcomes), None);
    }

    fn student() -> AuthUser {
        AuthUser {
            id: "u1".into(),
            username: "u1".into(),
            email: None,
            display_name: "Alumno".into(),
            role: crate::users::Role::Estudiante,
            document: None,
        }
    }

    fn summary_for(
        equal_items: bool,
        total_points: Option<f64>,
        items: &[(f64, Option<f64>, f64)],
    ) -> StudentGradeSummary {
        let mut category = GradeCategory {
            id: "c1".into(),
            course_id: "k".into(),
            kind: "parcial".into(),
            name: "Parciales".into(),
            equal_items,
            total_points,
            position: 0,
            min_pct: Some(90.0),
            items: items
                .iter()
                .enumerate()
                .map(|(i, &(max_points, weight_points, _))| GradeComponent {
                    id: format!("i{i}"),
                    category_id: "c1".into(),
                    name: format!("Ítem {i}"),
                    max_points,
                    weight_points,
                    position: i as i64,
                    practice_id: None,
                })
                .collect(),
        };
        apply_weights(&mut category);
        let scores: Vec<GradeScore> = items
            .iter()
            .enumerate()
            .map(|(i, &(_, _, raw_points))| GradeScore {
                component_id: format!("i{i}"),
                student_id: "u1".into(),
                raw_points,
                comment: None,
                source: "manual".into(),
            })
            .collect();
        summarize(
            student(),
            &scores,
            &[category],
            &crate::db::default_scale(),
            &outcomes(),
        )
    }

    #[test]
    fn a_course_without_items_has_no_grade_or_outcome() {
        let summary = summarize(
            student(),
            &[],
            &[],
            &crate::db::default_scale(),
            &outcomes(),
        );
        assert_eq!(summary.total_pct, None);
        assert_eq!(summary.scale_label, None);
        assert_eq!(summary.passing, None);
        assert_eq!(summary.outcome, None);
        assert!(summary.missing_minimums.is_empty());
    }

    #[test]
    fn a_true_ninety_percent_reaches_the_cut_and_a_lower_one_does_not() {
        let seven = |first: f64| {
            let mut items = vec![(10.0, None, 10.0); 7];
            items[0].2 = first;
            summary_for(true, Some(30.0), &items)
        };
        let raw: f64 = (0..7)
            .map(|i| (if i == 0 { 3.0 } else { 10.0 }) / 10.0 * (30.0 / 7.0))
            .sum();
        assert_ne!(raw / 30.0 * 100.0, 90.0);

        let exact = seven(3.0);
        assert_eq!(exact.total_pct, Some(90.0));
        assert_eq!(exact.scale_label.as_deref(), Some("Excelente"));
        assert_eq!(exact.outcome.as_deref(), Some("Exonera"));
        assert!(exact.missing_minimums.is_empty());

        let lower = seven(2.99);
        assert!(lower.total_pct.unwrap() < 90.0);
        assert_eq!(lower.scale_label.as_deref(), Some("Muy bueno"));
        assert_eq!(lower.missing_minimums.len(), 1);
        assert_eq!(lower.outcome.as_deref(), Some("Reprueba"));

        let single = summary_for(false, None, &[(100.0, Some(100.0), 89.99)]);
        assert_eq!(single.total_pct, Some(89.99));
        assert_eq!(single.scale_label.as_deref(), Some("Muy bueno"));
        assert_eq!(single.missing_minimums.len(), 1);
    }

    #[test]
    fn an_empty_category_has_nothing_to_earn() {
        assert_eq!(category_weights(true, Some(30.0), &[]), (vec![], 30.0));
        assert_eq!(category_weights(false, None, &[]), (vec![], 0.0));
        assert_eq!(pct(0.0, 0.0), None);
        assert_eq!(pct(7.5, 10.0), Some(75.0));
    }
}
