use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};

#[derive(Debug, Serialize, FromRow)]
pub struct PracticeSubgroupAssignment {
    pub course_id: String,
    pub practice_id: String,
    pub group_id: String,
    pub user_id: String,
    pub subgroup_number: i64,
    pub self_assigned: bool,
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
    let mut tx = crate::db::begin_write(pool).await?;
    if super::import::in_group(&mut tx, group_id, user_id).await? {
        super::ensure_group_open_for_student(&mut tx, group_id).await?;
    }
    super::ensure_on_time_in(
        &mut tx,
        Some(user_id),
        group_id,
        &input.practice_id,
        Utc::now(),
    )
    .await?;
    let before = invites_in_own_subgroup(&mut tx, group_id, user_id).await?;
    let inserted = sqlx::query(concat!(
        r#"
        INSERT INTO practice_subgroup_assignments (
            course_id, practice_id, group_id, user_id, subgroup_number, self_assigned,
            created_at, updated_at
        )
        SELECT g.course_id, cp.practice_id, g.id, gm.user_id, ?4, TRUE, ?5, ?5
        FROM lab_groups g
        JOIN group_members gm ON gm.group_id = g.id AND gm.user_id = ?2
        JOIN course_practices cp
            ON cp.course_id = g.course_id AND cp.practice_id = ?3 AND cp.enabled = TRUE
        WHERE g.id = ?1 AND ?4 BETWEEN 1 AND g.subgroup_count AND gm.subgroup_number IS NULL
          AND NOT EXISTS (SELECT 1 FROM report_members rm
            JOIN submissions s ON s.id = rm.submission_id
            WHERE rm.user_id = ?2 AND rm.status = 'accepted' AND s.group_id = ?1 AND s.practice_id = ?3)
          AND NOT "#,
        course_staff_sql!("g.course_id", "?2"),
        r#"
        ON CONFLICT(practice_id, group_id, user_id) DO UPDATE SET
            subgroup_number = excluded.subgroup_number,
            updated_at = excluded.updated_at
        WHERE practice_subgroup_assignments.self_assigned
        "#,
    ))
    .bind(group_id)
    .bind(user_id)
    .bind(&input.practice_id)
    .bind(input.subgroup_number)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(None);
    }
    drop_left_behind_invites(&mut tx, group_id, user_id, before).await?;
    let assignment = sqlx::query_as::<_, PracticeSubgroupAssignment>(
        r#"
            SELECT course_id, practice_id, group_id, user_id, subgroup_number, self_assigned
            FROM practice_subgroup_assignments
            WHERE practice_id = ?1 AND group_id = ?2 AND user_id = ?3
            "#,
    )
    .bind(input.practice_id)
    .bind(group_id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(assignment))
}

pub(super) async fn subgroup_assignments_for_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<PracticeSubgroupAssignment>> {
    Ok(sqlx::query_as::<_, PracticeSubgroupAssignment>(
        r#"
        SELECT course_id, practice_id, group_id, user_id, subgroup_number, self_assigned
        FROM practice_subgroup_assignments
        WHERE course_id = ?1
        ORDER BY practice_id, group_id, subgroup_number
        "#,
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

pub async fn practice_subgroup_exists(
    pool: &SqlitePool,
    group_id: &str,
    practice_id: &str,
    number: i64,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(
        r#"
        SELECT 1 FROM lab_groups g
        JOIN course_practices cp
            ON cp.course_id = g.course_id AND cp.practice_id = ?2 AND cp.enabled = TRUE
        WHERE g.id = ?1 AND ?3 BETWEEN 1 AND g.subgroup_count
        "#,
    )
    .bind(group_id)
    .bind(practice_id)
    .bind(number)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

pub async fn is_usual_subgroup_member(
    pool: &SqlitePool,
    group_id: &str,
    user_id: &str,
    number: i64,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM group_members WHERE group_id = ?1 AND user_id = ?2 AND subgroup_number = ?3",
    )
    .bind(group_id)
    .bind(user_id)
    .bind(number)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

pub async fn set_subgroup_name(
    pool: &SqlitePool,
    group_id: &str,
    number: i64,
    name: &str,
) -> anyhow::Result<bool> {
    let name = name.trim();
    if name.is_empty() {
        let in_range: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM lab_groups WHERE id = ?1 AND ?2 BETWEEN 1 AND subgroup_count",
        )
        .bind(group_id)
        .bind(number)
        .fetch_optional(pool)
        .await?;
        if in_range.is_none() {
            return Ok(false);
        }
        sqlx::query("DELETE FROM subgroup_names WHERE group_id = ?1 AND number = ?2")
            .bind(group_id)
            .bind(number)
            .execute(pool)
            .await?;
        return Ok(true);
    }
    let written = sqlx::query(
        r#"
        INSERT INTO subgroup_names (group_id, number, name, updated_at)
        SELECT id, ?2, ?3, ?4 FROM lab_groups WHERE id = ?1 AND ?2 BETWEEN 1 AND subgroup_count
        ON CONFLICT(group_id, number) DO UPDATE SET
            name = excluded.name,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(group_id)
    .bind(number)
    .bind(name)
    .bind(Utc::now())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(written > 0)
}

#[derive(Debug, Deserialize)]
pub struct SubgroupAssignment {
    pub user_id: String,
    pub subgroup_number: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct AssignSubgroups {
    #[serde(default)]
    pub practice_id: Option<String>,
    pub assignments: Vec<SubgroupAssignment>,
}

pub async fn assign_subgroups(
    pool: &SqlitePool,
    group_id: &str,
    input: AssignSubgroups,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_group_course_open(&mut tx, group_id).await?;
    let Some((course_id, count)): Option<(String, i64)> =
        sqlx::query_as("SELECT course_id, subgroup_count FROM lab_groups WHERE id = ?1")
            .bind(group_id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        anyhow::bail!("El grupo no existe.");
    };
    if let Some(practice_id) = &input.practice_id {
        let enabled: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM course_practices WHERE course_id = ?1 AND practice_id = ?2 AND enabled = TRUE",
        )
        .bind(&course_id)
        .bind(practice_id)
        .fetch_optional(&mut *tx)
        .await?;
        if enabled.is_none() {
            anyhow::bail!("La práctica no está habilitada en el curso.");
        }
    }
    let now = Utc::now();
    for assignment in &input.assignments {
        let member: Option<(String, Option<i64>)> = sqlx::query_as(
            "SELECT u.display_name, gm.subgroup_number FROM group_members gm JOIN users u ON u.id = gm.user_id \
             WHERE gm.group_id = ?1 AND gm.user_id = ?2 AND u.role <> 'admin'",
        )
        .bind(group_id)
        .bind(&assignment.user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((name, usual)) = member else {
            anyhow::bail!("Hay un estudiante en la lista que no es integrante del grupo.");
        };
        if let Some(n) = assignment.subgroup_number {
            if !(1..=count).contains(&n) {
                anyhow::bail!("El subgrupo {n} de {name} no existe en este grupo (1..={count}).");
            }
        }
        if let Some(practice_id) = &input.practice_id {
            let reported: Option<(i64, String)> = sqlx::query_as(
                "SELECT s.subgroup_number, p.name FROM report_members rm \
                 JOIN submissions s ON s.id = rm.submission_id JOIN practices p ON p.id = s.practice_id \
                 WHERE rm.user_id = ?1 AND rm.status = 'accepted' AND s.group_id = ?2 \
                   AND s.practice_id = ?3 AND s.subgroup_number IS NOT NULL",
            )
            .bind(&assignment.user_id)
            .bind(group_id)
            .bind(practice_id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some((r, practice)) = reported {
                if assignment.subgroup_number.or(usual) != Some(r) {
                    anyhow::bail!(
                        "{name} ya entregó {practice} en el subgrupo {r}: mové el informe desde la entrega."
                    );
                }
            }
        }
        let before = invites_in_own_subgroup(&mut tx, group_id, &assignment.user_id).await?;
        let number = assignment
            .subgroup_number
            .filter(|n| input.practice_id.is_none() || Some(*n) != usual);
        match (&input.practice_id, number) {
            (None, number) => {
                sqlx::query(
                    r#"
                    INSERT INTO practice_subgroup_assignments (
                        course_id, practice_id, group_id, user_id, subgroup_number, report_id,
                        created_at, updated_at
                    )
                    SELECT DISTINCT ?4, s.practice_id, ?1, ?2, s.subgroup_number, s.id, ?5, ?5
                    FROM report_members rm JOIN submissions s ON s.id = rm.submission_id
                    WHERE rm.user_id = ?2 AND rm.status = 'accepted' AND s.group_id = ?1
                      AND s.subgroup_number IS NOT NULL AND s.subgroup_number IS NOT ?3
                    ON CONFLICT(practice_id, group_id, user_id) DO NOTHING
                    "#,
                )
                .bind(group_id)
                .bind(&assignment.user_id)
                .bind(number)
                .bind(&course_id)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "UPDATE group_members SET subgroup_number = ?3 WHERE group_id = ?1 AND user_id = ?2",
                )
                .bind(group_id)
                .bind(&assignment.user_id)
                .bind(number)
                .execute(&mut *tx)
                .await?;
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DELETE FROM practice_subgroup_assignments \
                     WHERE group_id = ?1 AND user_id = ?2 \
                       AND (subgroup_number = ?3 OR (?3 IS NOT NULL AND self_assigned AND {NOT_REPORTED}))"
                )))
                .bind(group_id)
                .bind(&assignment.user_id)
                .bind(number)
                .execute(&mut *tx)
                .await?;
            }
            (Some(practice_id), Some(number)) => {
                sqlx::query(
                    r#"
                    INSERT INTO practice_subgroup_assignments (
                        course_id, practice_id, group_id, user_id, subgroup_number, created_at, updated_at
                    )
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                    ON CONFLICT(practice_id, group_id, user_id) DO UPDATE SET
                        subgroup_number = excluded.subgroup_number,
                        self_assigned = FALSE,
                        report_id = CASE
                            WHEN practice_subgroup_assignments.subgroup_number = excluded.subgroup_number
                            THEN practice_subgroup_assignments.report_id
                        END,
                        updated_at = excluded.updated_at
                    "#,
                )
                .bind(&course_id)
                .bind(practice_id)
                .bind(group_id)
                .bind(&assignment.user_id)
                .bind(number)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }
            (Some(practice_id), None) => {
                sqlx::query(
                    "DELETE FROM practice_subgroup_assignments \
                     WHERE practice_id = ?1 AND group_id = ?2 AND user_id = ?3",
                )
                .bind(practice_id)
                .bind(group_id)
                .bind(&assignment.user_id)
                .execute(&mut *tx)
                .await?;
            }
        }
        drop_left_behind_invites(&mut tx, group_id, &assignment.user_id, before).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn pin_practice_subgroup(
    conn: &mut SqliteConnection,
    report_id: &str,
    group_id: &str,
    user_id: &str,
    number: i64,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        DELETE FROM practice_subgroup_assignments
        WHERE practice_id = (SELECT practice_id FROM submissions WHERE id = ?1)
          AND group_id = ?2 AND user_id = ?3 AND subgroup_number IS NOT ?4
        "#,
    )
    .bind(report_id)
    .bind(group_id)
    .bind(user_id)
    .bind(number)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"
        INSERT INTO practice_subgroup_assignments (
            course_id, practice_id, group_id, user_id, subgroup_number, report_id, created_at, updated_at
        )
        SELECT g.course_id, s.practice_id, g.id, gm.user_id, ?4, s.id, ?5, ?5
        FROM submissions s
        JOIN lab_groups g ON g.id = ?2
        JOIN group_members gm ON gm.group_id = g.id AND gm.user_id = ?3
        WHERE s.id = ?1 AND gm.subgroup_number IS NOT ?4
        ON CONFLICT(practice_id, group_id, user_id) DO NOTHING
        "#,
    )
    .bind(report_id)
    .bind(group_id)
    .bind(user_id)
    .bind(number)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

const NOT_REPORTED: &str = "NOT EXISTS (SELECT 1 FROM report_members rm \
     JOIN submissions s ON s.id = rm.submission_id \
     WHERE rm.user_id = ?2 AND rm.status = 'accepted' AND s.group_id = ?1 \
       AND s.practice_id = practice_subgroup_assignments.practice_id)";

pub async fn drop_own_picks(
    conn: &mut SqliteConnection,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let before = invites_in_own_subgroup(conn, group_id, user_id).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM practice_subgroup_assignments \
         WHERE group_id = ?1 AND user_id = ?2 AND self_assigned AND {NOT_REPORTED}"
    )))
    .bind(group_id)
    .bind(user_id)
    .execute(&mut *conn)
    .await?;
    drop_left_behind_invites(conn, group_id, user_id, before).await
}

async fn drop_left_behind_invites(
    conn: &mut SqliteConnection,
    group_id: &str,
    user_id: &str,
    before: Vec<String>,
) -> anyhow::Result<()> {
    let after = invites_in_own_subgroup(conn, group_id, user_id).await?;
    for submission_id in before.iter().filter(|id| !after.contains(id)) {
        sqlx::query(
            "DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2 AND status = 'pending'",
        )
        .bind(submission_id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

async fn invites_in_own_subgroup(
    conn: &mut SqliteConnection,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        r#"
        SELECT rm.submission_id FROM report_members rm
        JOIN submissions s ON s.id = rm.submission_id
        WHERE rm.user_id = ?2 AND rm.status = 'pending' AND s.group_id = ?1
          AND s.subgroup_number = COALESCE(
            (SELECT a.subgroup_number FROM practice_subgroup_assignments a
             WHERE a.group_id = ?1 AND a.user_id = ?2 AND a.practice_id = s.practice_id),
            (SELECT gm.subgroup_number FROM group_members gm
             WHERE gm.group_id = ?1 AND gm.user_id = ?2)
          )
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_all(conn)
    .await?)
}
