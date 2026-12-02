use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use super::group::LabGroup;

#[derive(Debug, Serialize, FromRow)]
pub struct PracticeSubgroupAssignment {
    pub course_id: String,
    pub practice_id: String,
    pub group_id: String,
    pub user_id: String,
    pub subgroup_number: i64,
}

#[derive(Debug, Deserialize)]
pub struct SetPracticeSubgroup {
    pub practice_id: String,
    pub subgroup_number: i64,
}

pub async fn set_practice_subgroup_assignment(
    pool: &SqlitePool,
    group_id: &str,
    user_id: &str,
    input: SetPracticeSubgroup,
) -> anyhow::Result<Option<PracticeSubgroupAssignment>> {
    let group = sqlx::query_as::<_, LabGroup>(
        "SELECT id, course_id, name, subgroup_count, group_type FROM lab_groups WHERE id = ?1",
    )
    .bind(group_id)
    .fetch_optional(pool)
    .await?;

    let Some(group) = group else {
        return Ok(None);
    };

    if input.subgroup_number < 1 || input.subgroup_number > group.subgroup_count {
        return Ok(None);
    }

    let allowed: Option<(i64,)> = sqlx::query_as(
        r#"
        SELECT 1
        FROM group_members gm
        JOIN course_practices cp ON cp.course_id = ?3 AND cp.practice_id = ?4 AND cp.enabled = TRUE
        WHERE gm.group_id = ?1 AND gm.user_id = ?2
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .bind(&group.course_id)
    .bind(&input.practice_id)
    .fetch_optional(pool)
    .await?;

    if allowed.is_none() {
        return Ok(None);
    }

    let now = Utc::now();
    sqlx::query(
        r#"
        INSERT INTO practice_subgroup_assignments (
            course_id, practice_id, group_id, user_id, subgroup_number, created_at, updated_at
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
        ON CONFLICT(practice_id, group_id, user_id) DO UPDATE SET
            subgroup_number = excluded.subgroup_number,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&group.course_id)
    .bind(&input.practice_id)
    .bind(group_id)
    .bind(user_id)
    .bind(input.subgroup_number)
    .bind(now)
    .execute(pool)
    .await?;

    Ok(Some(
        sqlx::query_as::<_, PracticeSubgroupAssignment>(
            r#"
            SELECT course_id, practice_id, group_id, user_id, subgroup_number
            FROM practice_subgroup_assignments
            WHERE practice_id = ?1 AND group_id = ?2 AND user_id = ?3
            "#,
        )
        .bind(input.practice_id)
        .bind(group_id)
        .bind(user_id)
        .fetch_one(pool)
        .await?,
    ))
}

pub(super) async fn subgroup_assignments_for_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<PracticeSubgroupAssignment>> {
    Ok(sqlx::query_as::<_, PracticeSubgroupAssignment>(
        r#"
        SELECT course_id, practice_id, group_id, user_id, subgroup_number
        FROM practice_subgroup_assignments
        WHERE course_id = ?1
        ORDER BY practice_id, group_id, subgroup_number
        "#,
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}
