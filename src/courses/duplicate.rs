use chrono::Utc;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use super::{manages_course_institute, Course};
use crate::users::AuthUser;

pub async fn duplicate_course(
    pool: &SqlitePool,
    user: &AuthUser,
    source_id: &str,
    name: &str,
    term: &str,
) -> anyhow::Result<Option<Course>> {
    let mut tx = crate::db::begin_write(pool).await?;
    if !manages_course_institute(&mut tx, user, source_id).await? {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    sqlx::query(
        "INSERT INTO courses (id, name, term, active, created_at, institute_id, \
         submission_edit_hours, acceptance_window_hours, u_sig_figs, notation) \
         SELECT ?2, ?3, ?4, 1, ?5, institute_id, submission_edit_hours, acceptance_window_hours, u_sig_figs, notation \
         FROM courses WHERE id = ?1",
    )
    .bind(source_id)
    .bind(&id)
    .bind(name.trim())
    .bind(term.trim())
    .bind(now)
    .execute(&mut *tx)
    .await?;

    for group in ids(
        &mut tx,
        "SELECT id FROM lab_groups WHERE course_id = ?1",
        source_id,
    )
    .await?
    {
        sqlx::query(
            "INSERT INTO lab_groups (id, course_id, name, subgroup_count, group_type, created_at, weekday, start_time, end_time) \
             SELECT ?2, ?3, name, subgroup_count, group_type, ?4, weekday, start_time, end_time FROM lab_groups WHERE id = ?1",
        )
        .bind(group)
        .bind(Uuid::new_v4().to_string())
        .bind(&id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query(
        "INSERT INTO course_practices (course_id, practice_id, enabled, show_reference, created_at) \
         SELECT ?2, cp.practice_id, cp.enabled, cp.show_reference, ?3 FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND p.status = 'publicada'",
    )
    .bind(source_id)
    .bind(&id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let references: Vec<(String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT rv.id, ng.id FROM reference_values rv \
         JOIN course_practices cp ON cp.course_id = ?2 AND cp.practice_id = rv.practice_id \
         LEFT JOIN lab_groups og ON og.id = rv.group_id \
         LEFT JOIN lab_groups ng ON ng.course_id = ?2 AND ng.name = og.name \
         WHERE rv.course_id = ?1 AND (rv.group_id IS NULL OR ng.id IS NOT NULL) \
         AND rv.result_id IN (SELECT id FROM ({}))",
        super::practice_results_sql("rv.practice_id")
    )))
    .bind(source_id)
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    for (reference, group) in references {
        sqlx::query(
            "INSERT INTO reference_values (id, course_id, practice_id, result_id, group_id, \
             subgroup_number, value, u_expanded, k) \
             SELECT ?2, ?3, practice_id, result_id, ?4, subgroup_number, value, u_expanded, k \
             FROM reference_values WHERE id = ?1",
        )
        .bind(reference)
        .bind(Uuid::new_v4().to_string())
        .bind(&id)
        .bind(group)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query(
        "INSERT INTO course_staff (course_id, user_id, manager, created_at) \
         SELECT ?2, user_id, manager, ?3 FROM course_staff WHERE course_id = ?1",
    )
    .bind(source_id)
    .bind(&id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    for instrument in ids(
        &mut tx,
        "SELECT id FROM instruments WHERE course_id = ?1",
        source_id,
    )
    .await?
    {
        let new_instrument = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
             SELECT ?2, ?3, name, kind, quantity, unit, ?4 FROM instruments WHERE id = ?1",
        )
        .bind(&instrument)
        .bind(&new_instrument)
        .bind(&id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        let scales = ids(
            &mut tx,
            "SELECT id FROM instrument_scales WHERE instrument_id = ?1",
            &instrument,
        )
        .await?;
        for scale in scales {
            sqlx::query(
                "INSERT INTO instrument_scales (id, instrument_id, label, full_scale, step, \
                 appreciation, internal_res, internal_res_u, b_model, spec_pct_reading, \
                 spec_step_coeff, spec_fixed, u_cal_pct, u_cal_fixed, unit, position, created_at) \
                 SELECT ?2, ?3, label, full_scale, step, appreciation, internal_res, \
                 internal_res_u, b_model, spec_pct_reading, spec_step_coeff, spec_fixed, \
                 u_cal_pct, u_cal_fixed, unit, position, ?4 FROM instrument_scales WHERE id = ?1",
            )
            .bind(scale)
            .bind(Uuid::new_v4().to_string())
            .bind(&new_instrument)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
    }

    for category in ids(
        &mut tx,
        "SELECT id FROM grade_categories WHERE course_id = ?1",
        source_id,
    )
    .await?
    {
        let new_category = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, \
             position, created_at, min_pct) SELECT ?2, ?3, kind, name, equal_items, total_points, \
             position, ?4, min_pct FROM grade_categories WHERE id = ?1",
        )
        .bind(&category)
        .bind(&new_category)
        .bind(&id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        for item in ids(
            &mut tx,
            "SELECT id FROM grade_components WHERE category_id = ?1",
            &category,
        )
        .await?
        {
            sqlx::query(
                "INSERT INTO grade_components (id, category_id, name, max_points, weight_points, \
                 position, created_at, practice_id) SELECT ?2, ?3, name, max_points, weight_points, \
                 position, ?4, (SELECT cp.practice_id FROM course_practices cp \
                 JOIN practices p ON p.id = cp.practice_id \
                 WHERE cp.course_id = ?5 AND cp.practice_id = gc.practice_id AND cp.enabled = 1 \
                 AND p.status = 'publicada') \
                 FROM grade_components gc WHERE gc.id = ?1",
            )
            .bind(item)
            .bind(Uuid::new_v4().to_string())
            .bind(&new_category)
            .bind(now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        }
    }

    for (rows, sql) in [
        (
            "SELECT id FROM grade_scale WHERE course_id = ?1",
            "INSERT INTO grade_scale (id, course_id, label, min_pct, passing) \
             SELECT ?2, ?3, label, min_pct, passing FROM grade_scale WHERE id = ?1",
        ),
        (
            "SELECT id FROM course_outcomes WHERE course_id = ?1",
            "INSERT INTO course_outcomes (id, course_id, label, min_pct, position) \
             SELECT ?2, ?3, label, min_pct, position FROM course_outcomes WHERE id = ?1",
        ),
    ] {
        for row in ids(&mut tx, rows, source_id).await? {
            sqlx::query(sql)
                .bind(row)
                .bind(Uuid::new_v4().to_string())
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
    }

    let course = sqlx::query_as::<_, Course>(
        "SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id, u_sig_figs, notation, results_published FROM courses WHERE id = ?1",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(course))
}

async fn ids(
    conn: &mut SqliteConnection,
    sql: &'static str,
    parent: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(sql).bind(parent).fetch_all(conn).await?)
}
