use chrono::Utc;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use super::{ensure_default_group, Course};
use crate::users::{AuthUser, Role};

pub async fn duplicate_course(
    pool: &SqlitePool,
    user: &AuthUser,
    source_id: &str,
    name: &str,
    term: &str,
) -> anyhow::Result<Option<Course>> {
    let mut tx = crate::db::begin_write(pool).await?;
    if !manages_source_institute(&mut tx, user, source_id).await? {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let inserted = sqlx::query(
        "INSERT INTO courses (id, name, term, active, created_at, institute_id, \
         submission_edit_hours, acceptance_window_hours) \
         SELECT ?2, ?3, ?4, 1, ?5, institute_id, submission_edit_hours, acceptance_window_hours \
         FROM courses WHERE id = ?1",
    )
    .bind(source_id)
    .bind(&id)
    .bind(name.trim())
    .bind(term.trim())
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(None);
    }

    for group in ids(
        &mut tx,
        "SELECT id FROM lab_groups WHERE course_id = ?1",
        source_id,
    )
    .await?
    {
        sqlx::query(
            "INSERT INTO lab_groups (id, course_id, name, subgroup_count, group_type, created_at) \
             SELECT ?2, ?3, name, subgroup_count, group_type, ?4 FROM lab_groups WHERE id = ?1",
        )
        .bind(group)
        .bind(Uuid::new_v4().to_string())
        .bind(&id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    ensure_default_group(&mut tx, &id).await?;

    sqlx::query(
        "INSERT INTO course_practices (course_id, practice_id, enabled, created_at) \
         SELECT ?2, cp.practice_id, cp.enabled, ?3 FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND p.status = 'publicada'",
    )
    .bind(source_id)
    .bind(&id)
    .bind(now)
    .execute(&mut *tx)
    .await?;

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

    let course = sqlx::query_as::<_, Course>(
        "SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id FROM courses WHERE id = ?1",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(course))
}

async fn manages_source_institute(
    conn: &mut SqliteConnection,
    user: &AuthUser,
    course_id: &str,
) -> anyhow::Result<bool> {
    match user.role {
        Role::Admin => return Ok(true),
        Role::Estudiante => return Ok(false),
        Role::Docente => {}
    }
    let row: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM courses c JOIN institute_staff s ON s.institute_id = c.institute_id \
         WHERE c.id = ?1 AND s.user_id = ?2 AND s.manager = 1",
    )
    .bind(course_id)
    .bind(&user.id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.is_some())
}

async fn ids(
    conn: &mut SqliteConnection,
    sql: &'static str,
    parent: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(sql).bind(parent).fetch_all(conn).await?)
}
