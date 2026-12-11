use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Reference {
    pub id: String,
    pub result_id: String,
    pub group_id: Option<String>,
    pub subgroup_number: Option<i64>,
    pub value: f64,
    pub u_expanded: Option<f64>,
    pub k: f64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ListedReference {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub reference: Reference,
    pub result_symbol: String,
    pub result_name: String,
    pub result_unit: String,
    pub orphan: bool,
}

#[derive(Debug, Serialize)]
pub struct PracticeReferences {
    pub show_reference: bool,
    pub references: Vec<ListedReference>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertReference {
    pub result_id: String,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub subgroup_number: Option<i64>,
    pub value: f64,
    #[serde(default)]
    pub u_expanded: Option<f64>,
    #[serde(default)]
    pub k: Option<f64>,
}

const COLUMNS: &str = "id, result_id, group_id, subgroup_number, value, u_expanded, k";

pub(crate) fn practice_results_sql(practice: &str) -> String {
    format!(
        "SELECT id, symbol, name, unit FROM practice_results WHERE practice_id = {practice} \
         UNION ALL \
         SELECT json_extract(jr.value, '$.id'), json_extract(jr.value, '$.symbol'), \
         json_extract(jr.value, '$.name'), json_extract(jr.value, '$.unit') \
         FROM practices jp JOIN practice_versions jv ON jv.id = jp.current_version_id, \
         json_each(jv.definition_json, '$.results') jr \
         WHERE jp.id = {practice} AND json_extract(jr.value, '$.id') NOT IN \
         (SELECT id FROM practice_results WHERE practice_id = {practice})"
    )
}

pub async fn list_references(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
) -> anyhow::Result<Option<PracticeReferences>> {
    let show: Option<bool> = sqlx::query_scalar(
        "SELECT show_reference FROM course_practices \
         WHERE course_id = ?1 AND practice_id = ?2 AND enabled = TRUE",
    )
    .bind(course_id)
    .bind(practice_id)
    .fetch_optional(pool)
    .await?;
    let Some(show_reference) = show else {
        return Ok(None);
    };
    let references = sqlx::query_as::<_, ListedReference>(sqlx::AssertSqlSafe(format!(
        "SELECT rv.id, rv.result_id, rv.group_id, rv.subgroup_number, rv.value, rv.u_expanded, \
         rv.k, COALESCE(pr.symbol, json_extract(old.value, '$.symbol'), rv.result_id) \
         AS result_symbol, COALESCE(pr.name, json_extract(old.value, '$.name'), rv.result_id) \
         AS result_name, COALESCE(pr.unit, json_extract(old.value, '$.unit'), '') AS result_unit, \
         pr.id IS NULL AS orphan \
         FROM reference_values rv LEFT JOIN ({}) pr ON pr.id = rv.result_id \
         LEFT JOIN lab_groups g ON g.id = rv.group_id \
         LEFT JOIN json_each((SELECT jv.definition_json FROM practice_versions jv, \
         json_each(jv.definition_json, '$.results') jr WHERE jv.practice_id = ?2 \
         AND json_extract(jr.value, '$.id') = rv.result_id ORDER BY jv.number DESC LIMIT 1), \
         '$.results') old ON pr.id IS NULL AND json_extract(old.value, '$.id') = rv.result_id \
         WHERE rv.course_id = ?1 AND rv.practice_id = ?2 \
         ORDER BY result_symbol, rv.group_id IS NOT NULL, g.name, rv.subgroup_number",
        practice_results_sql("?2")
    )))
    .bind(course_id)
    .bind(practice_id)
    .fetch_all(pool)
    .await?;
    Ok(Some(PracticeReferences {
        show_reference,
        references,
    }))
}

pub async fn upsert_reference(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
    input: UpsertReference,
) -> anyhow::Result<Option<Reference>> {
    let mut tx = crate::db::begin_write(pool).await?;
    let in_course: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM course_practices \
         WHERE course_id = ?1 AND practice_id = ?2 AND enabled = TRUE",
    )
    .bind(course_id)
    .bind(practice_id)
    .fetch_optional(&mut *tx)
    .await?;
    if in_course.is_none() {
        return Ok(None);
    }
    super::ensure_course_open(&mut tx, course_id).await?;
    let k = input
        .k
        .filter(|_| input.u_expanded.is_some())
        .unwrap_or(2.0);
    if !input.value.is_finite() {
        anyhow::bail!("El valor de referencia tiene que ser un número finito.");
    }
    if input
        .u_expanded
        .is_some_and(|u| !(u.is_finite() && u >= 0.0))
    {
        anyhow::bail!("La incertidumbre expandida tiene que ser mayor o igual a cero.");
    }
    if !(1.0..=4.0).contains(&k) {
        anyhow::bail!("El factor de cobertura k tiene que estar entre 1 y 4.");
    }
    let result: Option<(i64,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM ({}) WHERE id = ?2",
        practice_results_sql("?1")
    )))
    .bind(practice_id)
    .bind(&input.result_id)
    .fetch_optional(&mut *tx)
    .await?;
    if result.is_none() {
        anyhow::bail!("El resultado no es de esta práctica.");
    }
    match (&input.group_id, input.subgroup_number) {
        (None, Some(_)) => anyhow::bail!("Un subgrupo necesita su grupo."),
        (None, None) => {}
        (Some(group_id), number) => {
            let count: Option<i64> = sqlx::query_scalar(
                "SELECT subgroup_count FROM lab_groups WHERE id = ?1 AND course_id = ?2",
            )
            .bind(group_id)
            .bind(course_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(count) = count else {
                anyhow::bail!("El grupo no es de este curso.");
            };
            if let Some(n) = number.filter(|n| !(1..=count).contains(n)) {
                anyhow::bail!("El subgrupo {n} no existe en este grupo (1..={count}).");
            }
        }
    }
    let reference = sqlx::query_as::<_, Reference>(sqlx::AssertSqlSafe(format!(
        "INSERT INTO reference_values (id, course_id, practice_id, result_id, group_id, \
         subgroup_number, value, u_expanded, k) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT(course_id, practice_id, result_id, COALESCE(group_id, ''), \
         COALESCE(subgroup_number, 0)) DO UPDATE SET value = excluded.value, \
         u_expanded = excluded.u_expanded, k = excluded.k RETURNING {COLUMNS}"
    )))
    .bind(Uuid::new_v4().to_string())
    .bind(course_id)
    .bind(practice_id)
    .bind(&input.result_id)
    .bind(&input.group_id)
    .bind(input.subgroup_number)
    .bind(input.value)
    .bind(input.u_expanded)
    .bind(k)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(reference))
}

pub async fn delete_reference(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
    id: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let deleted = sqlx::query(
        "DELETE FROM reference_values WHERE id = ?1 AND course_id = ?2 AND practice_id = ?3 \
         AND EXISTS (SELECT 1 FROM course_practices \
         WHERE course_id = ?2 AND practice_id = ?3 AND enabled = TRUE)",
    )
    .bind(id)
    .bind(course_id)
    .bind(practice_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(deleted > 0)
}

pub async fn set_show_reference(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
    show: bool,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let updated = sqlx::query(
        "UPDATE course_practices SET show_reference = ?3 \
         WHERE course_id = ?1 AND practice_id = ?2 AND enabled = TRUE",
    )
    .bind(course_id)
    .bind(practice_id)
    .bind(show)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(updated > 0)
}

/// Valores de referencia que valen para una entrega: el del subgrupo, si no el del grupo y si no el del curso.
///
/// ```no_run
/// # async fn f(pool: &sqlx::SqlitePool) -> anyhow::Result<()> {
/// let refs = quantify::db::resolve_references(pool, "curso", "practica", Some("grupo"), Some(1)).await?;
/// let g = refs.get("id-del-resultado").map(|r| r.value);
/// # Ok(()) }
/// ```
pub async fn resolve_references(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
    group_id: Option<&str>,
    subgroup_number: Option<i64>,
) -> anyhow::Result<HashMap<String, Reference>> {
    let rows = sqlx::query_as::<_, Reference>(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM reference_values WHERE course_id = ?1 AND practice_id = ?2 \
         AND (group_id IS NULL OR (group_id = ?3 AND (subgroup_number IS NULL OR subgroup_number = ?4))) \
         AND EXISTS (SELECT 1 FROM course_practices cp WHERE cp.course_id = ?1 \
         AND cp.practice_id = ?2 AND cp.enabled = TRUE) \
         ORDER BY group_id IS NOT NULL, subgroup_number IS NOT NULL"
    )))
    .bind(course_id)
    .bind(practice_id)
    .bind(group_id)
    .bind(subgroup_number)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| (r.result_id.clone(), r)).collect())
}
