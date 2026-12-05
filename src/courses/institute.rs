use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use super::StaffMember;
use crate::users::{AuthUser, Role};

#[derive(Debug, Serialize, FromRow)]
pub struct Institute {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct InstituteSummary {
    pub id: String,
    pub name: String,
    pub can_manage: bool,
    pub can_edit_practices: bool,
    pub staff: Vec<StaffMember>,
}

#[derive(Debug, Deserialize)]
pub struct InstituteInput {
    pub name: String,
}

pub async fn create_institute(pool: &SqlitePool, name: &str) -> anyhow::Result<Institute> {
    let institute = Institute {
        id: Uuid::new_v4().to_string(),
        name: name.trim().to_string(),
    };
    sqlx::query("INSERT INTO institutes (id, name, name_key, created_at) VALUES (?1, ?2, ?3, ?4)")
        .bind(&institute.id)
        .bind(&institute.name)
        .bind(institute.name.to_lowercase())
        .bind(Utc::now())
        .execute(pool)
        .await?;
    Ok(institute)
}

pub async fn rename_institute(pool: &SqlitePool, id: &str, name: &str) -> anyhow::Result<bool> {
    let result = sqlx::query("UPDATE institutes SET name = ?2, name_key = ?3 WHERE id = ?1")
        .bind(id)
        .bind(name.trim())
        .bind(name.trim().to_lowercase())
        .execute(pool)
        .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn institute_exists(pool: &SqlitePool, id: &str) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM institutes WHERE id = ?1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some())
}

pub async fn institute_of_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT institute_id FROM courses WHERE id = ?1")
            .bind(course_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(id,)| id))
}

pub async fn institute_of_practice(
    pool: &SqlitePool,
    practice_id: &str,
) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT institute_id FROM practices WHERE id = ?1")
            .bind(practice_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.and_then(|(id,)| id))
}

pub async fn set_practice_institute(
    pool: &SqlitePool,
    practice_id: &str,
    institute_id: &str,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE practices SET institute_id = ?2 WHERE id = ?1")
        .bind(practice_id)
        .bind(institute_id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn institute_ids(
    pool: &SqlitePool,
    user: &AuthUser,
    sql: &'static str,
) -> anyhow::Result<Vec<String>> {
    if user.role == Role::Admin {
        return Ok(
            sqlx::query_scalar("SELECT id FROM institutes ORDER BY name")
                .fetch_all(pool)
                .await?,
        );
    }
    if user.role != Role::Docente {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(sql)
        .bind(&user.id)
        .fetch_all(pool)
        .await?)
}

pub async fn managed_institutes(pool: &SqlitePool, user: &AuthUser) -> anyhow::Result<Vec<String>> {
    institute_ids(
        pool,
        user,
        "SELECT institute_id FROM institute_staff WHERE user_id = ?1 AND manager = 1",
    )
    .await
}

pub async fn practice_institutes(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<Vec<String>> {
    institute_ids(
        pool,
        user,
        r#"
        SELECT institute_id FROM institute_staff WHERE user_id = ?1 AND manager = 1
        UNION
        SELECT c.institute_id FROM course_staff cs JOIN courses c ON c.id = cs.course_id
        WHERE cs.user_id = ?1 AND cs.manager = 1 AND c.institute_id IS NOT NULL
        "#,
    )
    .await
}

pub async fn visible_institutes(pool: &SqlitePool, user: &AuthUser) -> anyhow::Result<Vec<String>> {
    institute_ids(
        pool,
        user,
        r#"
        SELECT institute_id FROM institute_staff WHERE user_id = ?1
        UNION
        SELECT c.institute_id FROM course_staff cs JOIN courses c ON c.id = cs.course_id
        WHERE cs.user_id = ?1 AND c.institute_id IS NOT NULL
        "#,
    )
    .await
}

pub async fn is_institute_manager(
    pool: &SqlitePool,
    user: &AuthUser,
    institute_id: &str,
) -> anyhow::Result<bool> {
    Ok(managed_institutes(pool, user)
        .await?
        .iter()
        .any(|id| id == institute_id))
}

pub async fn in_institute_staff(
    pool: &SqlitePool,
    institute_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM institute_staff WHERE institute_id = ?1 AND user_id = ?2")
            .bind(institute_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.is_some())
}

pub async fn institute_manager_flag(
    pool: &SqlitePool,
    institute_id: &str,
    user_id: &str,
) -> anyhow::Result<Option<bool>> {
    let row: Option<(bool,)> = sqlx::query_as(
        "SELECT manager FROM institute_staff WHERE institute_id = ?1 AND user_id = ?2",
    )
    .bind(institute_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(manager,)| manager))
}

pub async fn add_institute_staff(
    pool: &SqlitePool,
    institute_id: &str,
    user_id: &str,
    manager: Option<bool>,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        INSERT INTO institute_staff (institute_id, user_id, manager, created_at)
        SELECT ?1, id, COALESCE(?3, 0), ?4 FROM users WHERE id = ?2 AND role = 'docente'
        ON CONFLICT(institute_id, user_id) DO UPDATE SET manager = COALESCE(?3, manager)
        "#,
    )
    .bind(institute_id)
    .bind(user_id)
    .bind(manager)
    .bind(Utc::now())
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn remove_institute_staff(
    pool: &SqlitePool,
    institute_id: &str,
    user_id: &str,
    only_plain: bool,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    let result = sqlx::query(
        "DELETE FROM institute_staff WHERE institute_id = ?1 AND user_id = ?2 \
         AND (?3 = 0 OR manager = 0)",
    )
    .bind(institute_id)
    .bind(user_id)
    .bind(only_plain)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query(
        "DELETE FROM course_staff WHERE user_id = ?2 \
         AND course_id IN (SELECT id FROM courses WHERE institute_id = ?1)",
    )
    .bind(institute_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

async fn staff_for_institute(
    pool: &SqlitePool,
    institute_id: &str,
) -> anyhow::Result<Vec<StaffMember>> {
    Ok(sqlx::query_as::<_, StaffMember>(
        r#"
        SELECT u.id, u.email, u.display_name, s.manager
        FROM users u
        JOIN institute_staff s ON s.user_id = u.id
        WHERE s.institute_id = ?1
        ORDER BY u.display_name
        "#,
    )
    .bind(institute_id)
    .fetch_all(pool)
    .await?)
}

pub async fn institute_summaries(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<Vec<InstituteSummary>> {
    let visible = visible_institutes(pool, user).await?;
    let managed = managed_institutes(pool, user).await?;
    let editable = practice_institutes(pool, user).await?;
    let all = sqlx::query_as::<_, Institute>("SELECT id, name FROM institutes ORDER BY name")
        .fetch_all(pool)
        .await?;
    let mut summaries = Vec::new();
    for institute in all.into_iter().filter(|i| visible.contains(&i.id)) {
        summaries.push(InstituteSummary {
            staff: staff_for_institute(pool, &institute.id).await?,
            can_manage: managed.contains(&institute.id),
            can_edit_practices: editable.contains(&institute.id),
            id: institute.id,
            name: institute.name,
        });
    }
    Ok(summaries)
}
