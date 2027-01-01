use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use std::path::Path;
use uuid::Uuid;

use crate::analysis::AnalysisResult;
use crate::users::AuthUser;

macro_rules! submission_course_join {
    () => {
        " LEFT JOIN lab_groups g ON g.id = s.group_id \
          LEFT JOIN courses c ON c.id = COALESCE(s.course_id, g.course_id) "
    };
}

mod grade_scale;
mod gradebook;
pub use grade_scale::*;
pub use gradebook::*;

#[derive(Debug, Serialize)]
pub struct ReportMember {
    pub user_id: String,
    pub display_name: String,
    pub role: String,
    pub status: String,
    pub accepted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct PendingInvitation {
    pub submission_id: String,
    pub practice_name: String,
    pub course: String,
    pub group_name: String,
    pub subgroup_number: Option<i64>,
    pub subgroup_name: Option<String>,
    pub owner_name: String,
    pub invited_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub late: Option<String>,
}

#[derive(Debug)]
pub enum AcceptOutcome {
    Accepted,
    NotInvited,
    Expired,
    AlreadyAccepted,
    InAnotherReport,
    NotInGroup,
    CourseArchived,
    Late(chrono::NaiveDate),
}

#[derive(Debug, Serialize, FromRow)]
pub struct SubmissionListItem {
    pub id: String,
    pub submitted_by_user_id: Option<String>,
    pub group_id: Option<String>,
    pub student_name: String,
    pub group_name: String,
    pub course: String,
    pub course_id: Option<String>,
    pub practice_id: String,
    pub practice_name: String,
    pub status: String,
    pub score: Option<f64>,
    pub submitted_at: DateTime<Utc>,
    pub entry_mode: String,
    pub subgroup_number: Option<i64>,
    pub subgroup_name: Option<String>,
    pub member_count: i64,
}

#[derive(Debug, Serialize, FromRow)]
pub struct SubmissionRecord {
    pub id: String,
    pub student_name: String,
    pub group_name: String,
    pub course: String,
    pub practice_id: String,
    pub practice_name: String,
    pub file_name: String,
    pub csv_path: String,
    pub analysis_json: String,
    pub entry_mode: String,
    pub results_visible_to_student: bool,
    pub status: String,
    pub teacher_comment: Option<String>,
    pub score: Option<f64>,
    pub submitted_at: DateTime<Utc>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub measurement_meta_json: Option<String>,
    pub course_id: Option<String>,
    pub group_id: Option<String>,
    pub submission_edit_hours: f64,
    pub course_active: bool,
    pub u_sig_figs: String,
    pub notation: String,
    pub subgroup_number: Option<i64>,
    pub subgroup_name: Option<String>,
    pub student_comment: Option<String>,
    pub show_reference: bool,
}

#[derive(Debug, Serialize)]
pub struct SubmissionDetail {
    pub id: String,
    pub student_name: String,
    pub group_name: String,
    pub course: String,
    pub course_id: Option<String>,
    pub group_id: Option<String>,
    pub practice_id: String,
    pub practice_name: String,
    pub file_name: String,
    pub entry_mode: String,
    pub results_visible_to_student: bool,
    pub analysis: serde_json::Value,
    pub student_results: Vec<StudentResult>,
    pub status: String,
    pub teacher_comment: Option<String>,
    pub score: Option<f64>,
    pub submitted_at: DateTime<Utc>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub measurement_meta: Option<serde_json::Value>,
    pub editable_until: Option<DateTime<Utc>>,
    pub can_edit: bool,
    pub can_attach: bool,
    pub late: Option<String>,
    pub course_active: bool,
    pub u_sig_figs: String,
    pub notation: String,
    pub measurements: Vec<SubmissionMeasurement>,
    pub subgroup_number: Option<i64>,
    pub subgroup_name: Option<String>,
    pub members: Vec<ReportMember>,
    pub report_item: Option<ReportItem>,
    pub manual_report_members: Vec<String>,
    pub report_grade: Option<ReportGrade>,
    pub result_tolerances: HashMap<String, f64>,
    pub result_tolerances_u: HashMap<String, f64>,
    pub display_symbols: std::collections::BTreeMap<String, String>,
    pub comparisons: std::collections::BTreeMap<String, crate::practices::Comparison>,
    pub student_comment: Option<String>,
    pub show_reference: bool,
    pub references: std::collections::BTreeMap<String, SubmissionReference>,
}

#[derive(Debug, Serialize)]
pub struct SubmissionReference {
    pub value: f64,
    pub u_expanded: Option<f64>,
    pub k: f64,
    pub level: &'static str,
    pub has_uncertainty: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub averaged: bool,
    pub app: Option<ReferenceRow>,
    pub student: Option<ReferenceRow>,
}

#[derive(Debug, Serialize)]
pub struct ReferenceRow {
    pub value: f64,
    pub u_expanded: Option<f64>,
    pub has_uncertainty: bool,
    pub deviation_pct: Option<f64>,
    pub compatibility: Option<crate::uncertainty::Compatibility>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct StudentResult {
    pub symbol: String,
    pub value: f64,
    pub u_expanded: Option<f64>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SubmissionMeasurement {
    pub quantity_id: String,
    pub instrument_id: Option<String>,
    pub scale_id: Option<String>,
    pub operator_index: i64,
    pub point_index: i64,
    pub replicate_index: i64,
    pub value: f64,
    pub value_u: Option<f64>,
    pub appreciation: Option<f64>,
    pub appreciation_unit: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct StudentResultInput {
    pub symbol: String,
    pub value: f64,
    pub u_expanded: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct NewSubmission {
    pub submitted_by_user_id: String,
    pub course_id: String,
    pub group_id: String,
    pub practice_id: String,
    pub file_name: String,
    pub csv_content: String,
    pub analysis: AnalysisResult,
}

#[derive(Debug, Deserialize)]
pub struct ReviewSubmission {
    pub status: String,
    pub teacher_comment: Option<String>,
    pub score: Option<f64>,
    pub results_visible: Option<bool>,
}

pub async fn create_submission(
    pool: &SqlitePool,
    upload_dir: &Path,
    submission: NewSubmission,
) -> anyhow::Result<Option<SubmissionDetail>> {
    let (versioned,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM practices WHERE id = ?1 AND current_version_id IS NOT NULL)",
    )
    .bind(&submission.practice_id)
    .fetch_one(pool)
    .await?;
    if !versioned {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    let submitted_at = Utc::now();
    let csv_path = upload_dir.join(format!("{id}.csv"));
    tokio::fs::write(&csv_path, submission.csv_content.as_bytes()).await?;
    let analysis_json = serde_json::to_string(&submission.analysis)?;

    if let Err(error) = insert_csv_submission(
        pool,
        &id,
        &submission,
        &csv_path,
        &analysis_json,
        submitted_at,
    )
    .await
    {
        let _ = tokio::fs::remove_file(&csv_path).await;
        return Err(error);
    }

    submission_detail(pool, &id)
        .await?
        .map(Some)
        .ok_or_else(|| {
            anyhow::Error::from(sqlx::Error::RowNotFound)
                .context("no se pudo leer la entrega recien creada")
        })
}

async fn insert_csv_submission(
    pool: &SqlitePool,
    id: &str,
    submission: &NewSubmission,
    csv_path: &Path,
    analysis_json: &str,
    submitted_at: DateTime<Utc>,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    if crate::courses::course_archived(&mut tx, &submission.course_id).await? {
        anyhow::bail!("El curso está archivado: ya no se aceptan entregas.");
    }
    if crate::courses::is_unenrolled_student(
        &mut tx,
        &submission.course_id,
        &submission.submitted_by_user_id,
    )
    .await?
    {
        anyhow::bail!("No estás inscripto en el curso: no podés entregar.");
    }
    if has_report_for_practice(
        &mut tx,
        &submission.submitted_by_user_id,
        &submission.practice_id,
        &submission.course_id,
    )
    .await?
    {
        anyhow::bail!(
            "Ya estás en otro informe de esta práctica en el curso: no podés entregarla de nuevo."
        );
    }
    crate::courses::ensure_on_time_in(
        &mut tx,
        Some(&submission.submitted_by_user_id),
        &submission.group_id,
        &submission.practice_id,
        Utc::now(),
    )
    .await?;
    let inserted = sqlx::query(
        r#"
        INSERT INTO submissions (
            id, student_name, group_name, course, practice_id, file_name,
            csv_path, analysis_json, status, submitted_at,
            submitted_by_user_id, course_id, group_id, practice_version_id
        )
        SELECT ?1, u.display_name, g.name, c.name, ?5, ?6, ?7, ?8,
            'pendiente', ?9, ?10, ?11, ?12, p.current_version_id
        FROM users u, lab_groups g, courses c, practices p
        WHERE u.id = ?10 AND g.id = ?12 AND c.id = ?11
            AND p.id = ?5 AND p.current_version_id IS NOT NULL
        "#,
    )
    .bind(id)
    .bind(&submission.submitted_by_user_id)
    .bind(&submission.group_id)
    .bind(&submission.course_id)
    .bind(&submission.practice_id)
    .bind(&submission.file_name)
    .bind(csv_path.to_string_lossy().to_string())
    .bind(analysis_json)
    .bind(submitted_at)
    .bind(&submission.submitted_by_user_id)
    .bind(&submission.course_id)
    .bind(&submission.group_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(anyhow::Error::from(sqlx::Error::RowNotFound)
            .context(format!("no se pudo crear la entrega {id}")));
    }
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
         VALUES (?1, ?2, 'owner', 'accepted', ?3, ?3)",
    )
    .bind(id)
    .bind(&submission.submitted_by_user_id)
    .bind(submitted_at)
    .execute(&mut *tx)
    .await?;
    drop_other_invitations(&mut tx, id, &submission.submitted_by_user_id).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn submission_list_for_user(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<Vec<SubmissionListItem>> {
    let member_count_sq = "(SELECT COUNT(*) FROM report_members rm \
                            WHERE rm.submission_id = s.id AND rm.status = 'accepted')";

    let is_teacher = user.role.is_staff();
    let course_join = submission_course_join!();
    let as_staff = crate::courses::course_staff_sql!("COALESCE(s.course_id, g.course_id)", "?1");
    let as_student =
        crate::courses::course_student_sql!("COALESCE(s.course_id, g.course_id)", "?1");

    let query = if is_teacher {
        format!(
            r#"
            SELECT
                s.id, s.submitted_by_user_id, s.group_id,
                s.student_name, s.group_name, s.course,
                COALESCE(s.course_id, g.course_id) AS course_id,
                s.practice_id, p.name AS practice_name,
                s.status, s.score, s.submitted_at,
                COALESCE(s.entry_mode, 'csv') AS entry_mode,
                s.subgroup_number,
                (SELECT sn.name FROM subgroup_names sn WHERE sn.group_id = s.group_id AND sn.number = s.subgroup_number) AS subgroup_name,
                MAX({member_count_sq}, 1) AS member_count
            FROM submissions s
            JOIN practices p ON p.id = s.practice_id
            {course_join}
            WHERE {as_staff}
            ORDER BY c.term DESC, COALESCE(c.name, s.course), COALESCE(s.course_id, g.course_id), s.group_name, s.submitted_at DESC
            "#
        )
    } else {
        format!(
            r#"
            SELECT
                s.id, s.submitted_by_user_id, s.group_id,
                s.student_name, s.group_name, s.course,
                COALESCE(s.course_id, g.course_id) AS course_id,
                s.practice_id, p.name AS practice_name,
                s.status, NULL AS score, s.submitted_at,
                COALESCE(s.entry_mode, 'csv') AS entry_mode,
                s.subgroup_number,
                (SELECT sn.name FROM subgroup_names sn WHERE sn.group_id = s.group_id AND sn.number = s.subgroup_number) AS subgroup_name,
                MAX({member_count_sq}, 1) AS member_count
            FROM submissions s
            JOIN practices p ON p.id = s.practice_id
            {course_join}
            JOIN report_members rm_me ON rm_me.submission_id = s.id
                AND rm_me.user_id = ?1 AND rm_me.status = 'accepted'
            WHERE {as_student}
            ORDER BY s.course, s.group_name, s.submitted_at DESC
            "#
        )
    };

    Ok(
        sqlx::query_as::<_, SubmissionListItem>(sqlx::AssertSqlSafe(query))
            .bind(&user.id)
            .fetch_all(pool)
            .await?,
    )
}

pub async fn submission_owner_id(pool: &SqlitePool, id: &str) -> anyhow::Result<Option<String>> {
    let owner: Option<(Option<String>,)> =
        sqlx::query_as("SELECT submitted_by_user_id FROM submissions WHERE id = ?1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(owner.and_then(|(user_id,)| user_id))
}

pub async fn is_accepted_member(
    pool: &SqlitePool,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM report_members WHERE submission_id = ?1 AND user_id = ?2 AND status = 'accepted'",
    )
    .bind(submission_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.is_some())
}

pub async fn resolve_user_subgroup(
    conn: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    group_id: &str,
    practice_id: &str,
) -> anyhow::Result<Option<i64>> {
    let row: Option<(Option<i64>,)> = sqlx::query_as(
        r#"
        SELECT COALESCE(pta.subgroup_number, gm.subgroup_number)
        FROM group_members gm
        LEFT JOIN practice_subgroup_assignments pta
            ON pta.group_id = gm.group_id AND pta.user_id = gm.user_id
            AND pta.practice_id = ?3
        WHERE gm.group_id = ?2 AND gm.user_id = ?1
        LIMIT 1
        "#,
    )
    .bind(user_id)
    .bind(group_id)
    .bind(practice_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.and_then(|(t,)| t))
}

pub async fn find_existing_report(
    conn: impl sqlx::SqliteExecutor<'_>,
    practice_id: &str,
    group_id: &str,
    subgroup_number: i64,
) -> anyhow::Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM submissions WHERE practice_id = ?1 AND group_id = ?2 AND subgroup_number = ?3",
    )
    .bind(practice_id)
    .bind(group_id)
    .bind(subgroup_number)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|(id,)| id))
}

pub async fn report_members_for(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Vec<ReportMember>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        user_id: String,
        display_name: String,
        role: String,
        status: String,
        accepted_at: Option<DateTime<Utc>>,
    }
    let rows = sqlx::query_as::<_, Row>(
        r#"
        SELECT rm.user_id, u.display_name, rm.role, rm.status, rm.accepted_at
        FROM report_members rm
        JOIN users u ON u.id = rm.user_id
        WHERE rm.submission_id = ?1
        ORDER BY CASE rm.role WHEN 'owner' THEN 0 ELSE 1 END, u.display_name
        "#,
    )
    .bind(submission_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ReportMember {
            user_id: r.user_id,
            display_name: r.display_name,
            role: r.role,
            status: r.status,
            accepted_at: r.accepted_at,
        })
        .collect())
}

pub async fn invite_subgroup_members(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    group_id: &str,
    practice_id: &str,
    subgroup_number: i64,
    owner_user_id: &str,
    invited_at: DateTime<Utc>,
) -> anyhow::Result<()> {
    sqlx::query(concat!(
        r#"
        INSERT INTO report_members (submission_id, user_id, role, status, invited_at)
        SELECT ?5, gm.user_id, 'member', 'pending', ?6
        FROM group_members gm
        JOIN lab_groups g ON g.id = gm.group_id
        LEFT JOIN practice_subgroup_assignments pta
            ON pta.group_id = gm.group_id AND pta.user_id = gm.user_id
            AND pta.practice_id = ?2
        WHERE gm.group_id = ?1
          AND gm.user_id != ?3
          AND "#,
        crate::courses::course_student_sql!("g.course_id", "gm.user_id"),
        " AND ",
        crate::courses::course_student_sql!("g.course_id", "?3"),
        r#"
          AND COALESCE(pta.subgroup_number, gm.subgroup_number) = ?4
          AND NOT EXISTS (
              SELECT 1 FROM report_members rm
              JOIN submissions other ON other.id = rm.submission_id
              JOIN submissions this ON this.id = ?5
              LEFT JOIN lab_groups og ON og.id = other.group_id
              LEFT JOIN lab_groups tg ON tg.id = this.group_id
              WHERE rm.user_id = gm.user_id AND rm.status = 'accepted' AND other.id != ?5
                AND other.practice_id = ?2
                AND COALESCE(other.course_id, og.course_id) = COALESCE(this.course_id, tg.course_id)
          )
        ON CONFLICT(submission_id, user_id) DO NOTHING
        "#
    ))
    .bind(group_id)
    .bind(practice_id)
    .bind(owner_user_id)
    .bind(subgroup_number)
    .bind(submission_id)
    .bind(invited_at)
    .execute(conn)
    .await?;
    Ok(())
}

macro_rules! invitee_shut_out_sql {
    () => {
        concat!(
            "NOT (",
            crate::courses::course_student_sql!("COALESCE(s.course_id, g.course_id)", "rm.user_id"),
            " OR (SELECT role FROM users WHERE id = rm.user_id) <> 'admin' AND ",
            crate::courses::course_staff_sql!("COALESCE(s.course_id, g.course_id)", "rm.user_id"),
            ")"
        )
    };
}

pub async fn pending_invitations_for(
    pool: &SqlitePool,
    user_id: &str,
) -> anyhow::Result<Vec<PendingInvitation>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        submission_id: String,
        practice_name: String,
        course: String,
        group_name: String,
        subgroup_number: Option<i64>,
        subgroup_name: Option<String>,
        owner_name: String,
        invited_at: DateTime<Utc>,
        acceptance_window_hours: f64,
        group_id: Option<String>,
        practice_id: String,
    }
    let rows = sqlx::query_as::<_, Row>(concat!(
        r#"
        SELECT
            s.id AS submission_id,
            p.name AS practice_name,
            s.course,
            s.group_name,
            s.subgroup_number,
            (SELECT sn.name FROM subgroup_names sn WHERE sn.group_id = s.group_id AND sn.number = s.subgroup_number) AS subgroup_name,
            owner_u.display_name AS owner_name,
            rm.invited_at,
            COALESCE(c.acceptance_window_hours, 4.0) AS acceptance_window_hours,
            s.group_id,
            s.practice_id
        FROM report_members rm
        JOIN submissions s ON s.id = rm.submission_id
        JOIN practices p ON p.id = s.practice_id
        "#,
        submission_course_join!(),
        r#"
        JOIN report_members rm_owner ON rm_owner.submission_id = s.id AND rm_owner.role = 'owner'
        JOIN users owner_u ON owner_u.id = rm_owner.user_id
        WHERE rm.user_id = ?1 AND rm.status = 'pending' AND COALESCE(c.active, 1) = 1 AND NOT "#,
        invitee_shut_out_sql!(),
        " ORDER BY rm.invited_at DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;

    let now = Utc::now();
    let mut conn = pool.acquire().await?;
    let mut invitations = Vec::with_capacity(rows.len());
    for r in rows {
        let expires_at = r.invited_at
            + chrono::Duration::milliseconds((r.acceptance_window_hours * 3_600_000.0) as i64);
        if now >= expires_at {
            continue;
        }
        let late = match r.group_id.as_deref() {
            Some(group_id) => {
                crate::courses::late_in(&mut conn, Some(user_id), group_id, &r.practice_id, now)
                    .await?
            }
            None => None,
        };
        invitations.push(PendingInvitation {
            submission_id: r.submission_id,
            practice_name: r.practice_name,
            course: r.course,
            group_name: r.group_name,
            subgroup_number: r.subgroup_number,
            subgroup_name: r.subgroup_name,
            owner_name: r.owner_name,
            invited_at: r.invited_at,
            expires_at,
            late: late.map(crate::courses::late_submission_message),
        });
    }
    Ok(invitations)
}

pub async fn accept_report_invitation(
    pool: &SqlitePool,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<AcceptOutcome> {
    #[derive(sqlx::FromRow)]
    struct Row {
        status: String,
        invited_at: DateTime<Utc>,
        acceptance_window_hours: f64,
        course_active: bool,
        shut_out: bool,
    }
    let mut tx = crate::db::begin_write(pool).await?;
    let row: Option<Row> = sqlx::query_as(concat!(
        r#"
        SELECT rm.status, rm.invited_at,
               COALESCE(c.acceptance_window_hours, 4.0) AS acceptance_window_hours,
               COALESCE(c.active, 1) AS course_active,
               "#,
        invitee_shut_out_sql!(),
        r#" AS shut_out
        FROM report_members rm
        JOIN submissions s ON s.id = rm.submission_id
        "#,
        submission_course_join!(),
        "WHERE rm.submission_id = ?1 AND rm.user_id = ?2"
    ))
    .bind(submission_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        return Ok(AcceptOutcome::NotInvited);
    };

    if row.shut_out {
        return Ok(AcceptOutcome::NotInvited);
    }
    if row.status == "accepted" {
        return Ok(AcceptOutcome::AlreadyAccepted);
    }
    if !row.course_active {
        return Ok(AcceptOutcome::CourseArchived);
    }
    if let Some(due) =
        crate::courses::submission_late_in(&mut tx, Some(user_id), submission_id, Utc::now())
            .await?
    {
        return Ok(AcceptOutcome::Late(due));
    }

    let expires_at = row.invited_at
        + chrono::Duration::milliseconds((row.acceptance_window_hours * 3_600_000.0) as i64);
    if Utc::now() >= expires_at {
        return Ok(AcceptOutcome::Expired);
    }
    if !in_report_group(&mut tx, submission_id, user_id).await? {
        return Ok(AcceptOutcome::NotInGroup);
    }
    if in_another_report(&mut tx, submission_id, user_id).await? {
        return Ok(AcceptOutcome::InAnotherReport);
    }

    sqlx::query(
        "UPDATE report_members SET status = 'accepted', accepted_at = ?3 \
         WHERE submission_id = ?1 AND user_id = ?2 AND status = 'pending'",
    )
    .bind(submission_id)
    .bind(user_id)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    join_report(&mut tx, submission_id, user_id).await?;
    sync_member_grade(&mut tx, submission_id, user_id).await?;
    tx.commit().await?;

    Ok(AcceptOutcome::Accepted)
}

async fn in_report_group(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM submissions s WHERE s.id = ?1 AND (s.group_id IS NULL OR EXISTS \
         (SELECT 1 FROM group_members gm WHERE gm.group_id = s.group_id AND gm.user_id = ?2))",
    )
    .bind(submission_id)
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.is_some())
}

async fn in_another_report(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(concat!(
        r#"
        SELECT 1 FROM report_members o
        JOIN submissions os ON os.id = o.submission_id
        JOIN submissions s ON s.id = ?1
        LEFT JOIN lab_groups og ON og.id = os.group_id
        LEFT JOIN lab_groups g ON g.id = s.group_id
        WHERE o.user_id = ?2 AND o.status = 'accepted' AND os.id != ?1
          AND os.practice_id = s.practice_id
          AND COALESCE(os.course_id, og.course_id) = COALESCE(s.course_id, g.course_id)
          AND NOT "#,
        crate::courses::course_staff_sql!("COALESCE(s.course_id, g.course_id)", "?2")
    ))
    .bind(submission_id)
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.is_some())
}

async fn join_report(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let report: Option<(Option<String>, Option<i64>)> =
        sqlx::query_as("SELECT group_id, subgroup_number FROM submissions WHERE id = ?1")
            .bind(submission_id)
            .fetch_optional(&mut *conn)
            .await?;
    drop_other_invitations(conn, submission_id, user_id).await?;
    if let Some((Some(group_id), Some(number))) = report {
        crate::courses::pin_practice_subgroup(conn, submission_id, &group_id, user_id, number)
            .await?;
    }
    Ok(())
}

pub async fn drop_other_invitations(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        DELETE FROM report_members
        WHERE user_id = ?2 AND status = 'pending' AND submission_id != ?1
          AND submission_id IN (
              SELECT o.id FROM submissions o JOIN submissions s ON s.id = ?1
              LEFT JOIN lab_groups og ON og.id = o.group_id
              LEFT JOIN lab_groups g ON g.id = s.group_id
              WHERE o.practice_id = s.practice_id
                AND COALESCE(o.course_id, og.course_id) = COALESCE(s.course_id, g.course_id)
          )
        "#,
    )
    .bind(submission_id)
    .bind(user_id)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn has_report_for_practice(
    conn: &mut sqlx::SqliteConnection,
    user_id: &str,
    practice_id: &str,
    course_id: &str,
) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as(concat!(
        r#"
        SELECT 1 FROM report_members rm
        JOIN submissions s ON s.id = rm.submission_id
        LEFT JOIN lab_groups g ON g.id = s.group_id
        WHERE rm.user_id = ?1 AND rm.status = 'accepted' AND s.practice_id = ?2
          AND COALESCE(s.course_id, g.course_id) = ?3
          AND "#,
        crate::courses::course_student_sql!("?3", "?1")
    ))
    .bind(user_id)
    .bind(practice_id)
    .bind(course_id)
    .fetch_optional(conn)
    .await?;
    Ok(row.is_some())
}

pub(crate) async fn ensure_submission_course_open(
    conn: &mut SqliteConnection,
    submission_id: &str,
) -> anyhow::Result<()> {
    let active: Option<bool> = sqlx::query_scalar(
        "SELECT c.active FROM submissions s \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         JOIN courses c ON c.id = COALESCE(s.course_id, g.course_id) \
         WHERE s.id = ?1",
    )
    .bind(submission_id)
    .fetch_optional(&mut *conn)
    .await?;
    if active == Some(false) {
        anyhow::bail!("El curso fue archivado: ya no podés modificar esta entrega.");
    }
    Ok(())
}

pub const MAX_SUBMISSION_FILES: i64 = 10;

#[derive(Debug, PartialEq)]
pub enum AttachRefusal {
    NotFound,
    NotMember,
    Refused(String),
}

async fn attach_allowed(
    conn: &mut SqliteConnection,
    submission_id: &str,
    user_id: &str,
    adding: bool,
) -> anyhow::Result<Result<(), AttachRefusal>> {
    let row: Option<(i64, bool)> = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM files f WHERE f.owner_kind = 'submission' AND f.owner_id = s.id), \
         EXISTS (SELECT 1 FROM report_members rm WHERE rm.submission_id = s.id \
                 AND rm.user_id = ?2 AND rm.status = 'accepted') \
         FROM submissions s WHERE s.id = ?1",
    )
    .bind(submission_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((count, member)) = row else {
        return Ok(Err(AttachRefusal::NotFound));
    };
    if !member {
        return Ok(Err(AttachRefusal::NotMember));
    }
    match edit_refusal_in(conn, submission_id).await? {
        None => return Ok(Err(AttachRefusal::NotFound)),
        Some(Some(refusal)) => {
            return Ok(Err(AttachRefusal::Refused(refusal.message("modificar"))))
        }
        Some(None) => {}
    }
    if let Some(due) =
        crate::courses::submission_late_in(conn, Some(user_id), submission_id, Utc::now()).await?
    {
        return Ok(Err(AttachRefusal::Refused(
            crate::courses::late_submission_message(due),
        )));
    }
    if adding && count >= MAX_SUBMISSION_FILES {
        return Ok(Err(AttachRefusal::Refused(format!(
            "La entrega ya tiene {MAX_SUBMISSION_FILES} adjuntos: borrá alguno para subir otro."
        ))));
    }
    Ok(Ok(()))
}

pub async fn store_submission_file(
    pool: &SqlitePool,
    upload_dir: &Path,
    file: &crate::files::StoredFile,
    bytes: &[u8],
    uploaded_by: &str,
) -> anyhow::Result<Result<(), AttachRefusal>> {
    crate::files::write(upload_dir, &file.id, bytes).await?;
    let stored = insert_submission_file(pool, file, uploaded_by).await;
    if !matches!(stored, Ok(Ok(()))) {
        crate::files::remove_from_disk(upload_dir, &file.id).await;
    }
    stored
}

async fn insert_submission_file(
    pool: &SqlitePool,
    file: &crate::files::StoredFile,
    uploaded_by: &str,
) -> anyhow::Result<Result<(), AttachRefusal>> {
    let mut tx = crate::db::begin_write(pool).await?;
    if let Err(refusal) = attach_allowed(&mut tx, &file.owner_id, uploaded_by, true).await? {
        return Ok(Err(refusal));
    }
    let inserted = crate::files::insert(&mut *tx, file, uploaded_by).await?;
    anyhow::ensure!(inserted, "la entrega del adjunto no existe");
    tx.commit().await?;
    Ok(Ok(()))
}

pub async fn delete_submission_file(
    pool: &SqlitePool,
    upload_dir: &Path,
    submission_id: &str,
    file_id: &str,
    user_id: &str,
) -> anyhow::Result<Result<bool, AttachRefusal>> {
    let mut tx = crate::db::begin_write(pool).await?;
    if let Err(refusal) = attach_allowed(&mut tx, submission_id, user_id, false).await? {
        return Ok(Err(refusal));
    }
    let deleted = sqlx::query(
        "DELETE FROM files WHERE id = ?1 AND owner_kind = 'submission' AND owner_id = ?2",
    )
    .bind(file_id)
    .bind(submission_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    tx.commit().await?;
    if deleted {
        crate::files::remove_from_disk(upload_dir, file_id).await;
    }
    Ok(Ok(deleted))
}

pub async fn add_report_member(
    pool: &SqlitePool,
    submission_id: &str,
    user_id: &str,
    force_accept: bool,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_submission_course_open(&mut tx, submission_id).await?;
    let exists: Option<(i64,)> = sqlx::query_as(concat!(
        r#"
        SELECT 1
        FROM users u
        JOIN submissions s ON s.id = ?2
        LEFT JOIN lab_groups g ON g.id = s.group_id
        WHERE u.id = ?1
          AND "#,
        crate::courses::course_student_sql!("COALESCE(s.course_id, g.course_id)", "?1"),
        r#"
          AND (
            COALESCE(s.course_id, g.course_id) IS NULL
            OR EXISTS (
                SELECT 1 FROM course_members cm
                WHERE cm.user_id = u.id AND cm.course_id = COALESCE(s.course_id, g.course_id)
            )
          )
        "#
    ))
    .bind(user_id)
    .bind(submission_id)
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_none() {
        return Ok(false);
    }
    if !in_report_group(&mut tx, submission_id, user_id).await? {
        anyhow::bail!("Agregalo primero al grupo del informe.");
    }
    if in_another_report(&mut tx, submission_id, user_id).await? {
        anyhow::bail!("Ya está en otro informe de esta práctica en el curso.");
    }

    let now = Utc::now();
    let status = if force_accept { "accepted" } else { "pending" };
    let accepted_at: Option<DateTime<Utc>> = if force_accept { Some(now) } else { None };

    sqlx::query(
        r#"
        INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at)
        VALUES (?1, ?2, 'member', ?3, ?4, ?5)
        ON CONFLICT(submission_id, user_id) DO UPDATE SET
            status = excluded.status,
            invited_at = excluded.invited_at,
            accepted_at = excluded.accepted_at
        WHERE report_members.role <> 'owner' AND report_members.status <> 'accepted'
        "#,
    )
    .bind(submission_id)
    .bind(user_id)
    .bind(status)
    .bind(now)
    .bind(accepted_at)
    .execute(&mut *tx)
    .await?;
    if force_accept {
        join_report(&mut tx, submission_id, user_id).await?;
        sync_member_grade(&mut tx, submission_id, user_id).await?;
    }
    tx.commit().await?;

    Ok(true)
}

pub async fn remove_report_member(
    pool: &SqlitePool,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_submission_course_open(&mut tx, submission_id).await?;
    let removed =
        sqlx::query("DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2")
            .bind(submission_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    if removed.rows_affected() == 0 {
        return Ok(false);
    }
    sync_member_grade(&mut tx, submission_id, user_id).await?;
    sqlx::query("DELETE FROM practice_subgroup_assignments WHERE report_id = ?1 AND user_id = ?2")
        .bind(submission_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    let has_owner: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM report_members WHERE submission_id = ?1 AND role = 'owner'")
            .bind(submission_id)
            .fetch_optional(&mut *tx)
            .await?;

    if has_owner.is_none() {
        sqlx::query(
            r#"
            UPDATE report_members
            SET role = 'owner'
            WHERE submission_id = ?1 AND status = 'accepted'
              AND rowid = (
                  SELECT rowid FROM report_members
                  WHERE submission_id = ?1 AND status = 'accepted'
                  ORDER BY accepted_at ASC LIMIT 1
              )
            "#,
        )
        .bind(submission_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    Ok(true)
}

pub async fn update_report_meta(
    pool: &SqlitePool,
    submission_id: &str,
    group_id: Option<&str>,
    subgroup_number: Option<i64>,
) -> anyhow::Result<Option<SubmissionDetail>> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_submission_course_open(&mut tx, submission_id).await?;
    let current: Option<(String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT practice_id, group_id, subgroup_number FROM submissions WHERE id = ?1",
    )
    .bind(submission_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((practice_id, current_group, current_subgroup)) = current else {
        return Ok(None);
    };

    let new_group = group_id.unwrap_or(current_group.as_deref().unwrap_or(""));
    let new_subgroup = subgroup_number.or(current_subgroup);
    let group_changed = group_id.is_some_and(|g| Some(g) != current_group.as_deref());
    let count: Option<(i64,)> = sqlx::query_as(
        "SELECT g.subgroup_count FROM lab_groups g JOIN submissions s ON s.id = ?2 \
         WHERE g.id = ?1 AND (s.course_id IS NULL OR g.course_id = s.course_id)",
    )
    .bind(new_group)
    .bind(submission_id)
    .fetch_optional(&mut *tx)
    .await?;
    if group_changed && count.is_none() {
        anyhow::bail!("grupo no encontrado en el curso de la entrega");
    }

    if let Some(t) = new_subgroup {
        if subgroup_number.is_some() || group_changed {
            let Some((count,)) = count else {
                anyhow::bail!("La entrega no tiene grupo: no se le puede asignar un subgrupo");
            };
            if !(1..=count).contains(&t) {
                anyhow::bail!("El subgrupo {t} no existe en ese grupo (1..={count})");
            }
        }
        let collision: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM submissions WHERE practice_id = ?1 AND group_id = ?2 AND subgroup_number = ?3 AND id != ?4",
        )
        .bind(&practice_id)
        .bind(new_group)
        .bind(t)
        .bind(submission_id)
        .fetch_optional(&mut *tx)
        .await?;

        if collision.is_some() {
            anyhow::bail!("Ya existe un informe para esa combinación de grupo y subgrupo");
        }
    }

    let old_report = report_course(&mut tx, submission_id).await?;
    sqlx::query(
        r#"
        UPDATE submissions
        SET group_id = COALESCE(?2, group_id),
            group_name = COALESCE((SELECT name FROM lab_groups WHERE id = ?2), group_name),
            subgroup_number = ?3
        WHERE id = ?1
        "#,
    )
    .bind(submission_id)
    .bind(group_id)
    .bind(new_subgroup)
    .execute(&mut *tx)
    .await?;
    if group_changed || new_subgroup != current_subgroup {
        move_report_members(
            &mut tx,
            submission_id,
            &practice_id,
            new_group,
            new_subgroup,
            current_group.as_deref().filter(|_| group_changed),
            group_changed,
        )
        .await?;
    }
    let new_report = report_course(&mut tx, submission_id).await?;
    if old_report != new_report {
        let members = accepted_members(&mut tx, submission_id).await?;
        sync_report_grades(&mut tx, old_report, &members).await?;
        sync_report_grades(&mut tx, new_report, &members).await?;
    }
    tx.commit().await?;

    submission_detail(pool, submission_id).await
}

async fn move_report_members(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    practice_id: &str,
    group_id: &str,
    subgroup_number: Option<i64>,
    source_group: Option<&str>,
    group_changed: bool,
) -> anyhow::Result<()> {
    let members: Vec<(String, String, bool, String)> = sqlx::query_as(concat!(
        "SELECT rm.user_id, u.display_name, NOT ",
        crate::courses::course_student_sql!("COALESCE(s.course_id, g.course_id)", "rm.user_id"),
        r#" OR EXISTS
                   (SELECT 1 FROM group_members gm WHERE gm.group_id = ?2 AND gm.user_id = rm.user_id),
               rm.role
        FROM report_members rm JOIN users u ON u.id = rm.user_id
        JOIN submissions s ON s.id = rm.submission_id
        LEFT JOIN lab_groups g ON g.id = s.group_id
        WHERE rm.submission_id = ?1 AND rm.status = 'accepted'
        ORDER BY u.display_name
        "#
    ))
    .bind(submission_id)
    .bind(group_id)
    .fetch_all(&mut *conn)
    .await?;
    let outside: Vec<&str> = members
        .iter()
        .filter(|(_, _, in_group, _)| !in_group)
        .map(|(_, name, _, _)| name.as_str())
        .collect();
    if group_changed && !outside.is_empty() {
        anyhow::bail!(
            "Agregá primero al grupo de destino a: {}.",
            outside.join(", ")
        );
    }
    let reported_elsewhere: Vec<String> = sqlx::query_scalar(concat!(
        r#"
        SELECT DISTINCT u.display_name
        FROM report_members rm
        JOIN users u ON u.id = rm.user_id
        JOIN report_members other ON other.user_id = rm.user_id AND other.status = 'accepted'
        JOIN submissions s ON s.id = other.submission_id
        LEFT JOIN lab_groups sg ON sg.id = s.group_id
        WHERE rm.submission_id = ?1 AND rm.status = 'accepted' AND s.id != ?1
          AND s.practice_id = ?2
          AND COALESCE(s.course_id, sg.course_id) = (
              SELECT COALESCE(t.course_id, tg.course_id) FROM submissions t
              LEFT JOIN lab_groups tg ON tg.id = t.group_id WHERE t.id = ?1
          )
          AND "#,
        crate::courses::course_student_sql!("COALESCE(s.course_id, sg.course_id)", "rm.user_id"),
        " ORDER BY u.display_name"
    ))
    .bind(submission_id)
    .bind(practice_id)
    .fetch_all(&mut *conn)
    .await?;
    if !reported_elsewhere.is_empty() {
        anyhow::bail!(
            "Ya están en otro informe de esta práctica en el curso: {}.",
            reported_elsewhere.join(", ")
        );
    }
    sqlx::query(
        r#"
        DELETE FROM practice_subgroup_assignments
        WHERE practice_id = ?1 AND group_id = ?2 AND user_id IN
            (SELECT user_id FROM report_members WHERE submission_id = ?3 AND status = 'accepted')
        "#,
    )
    .bind(practice_id)
    .bind(source_group)
    .bind(submission_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM report_members WHERE submission_id = ?1 AND status = 'pending'")
        .bind(submission_id)
        .execute(&mut *conn)
        .await?;
    let Some(number) = subgroup_number else {
        return Ok(());
    };
    for (user_id, _, _, _) in &members {
        crate::courses::pin_practice_subgroup(conn, submission_id, group_id, user_id, number)
            .await?;
    }
    if let Some((owner, _, _, _)) = members.iter().find(|(_, _, _, role)| role == "owner") {
        invite_subgroup_members(
            conn,
            submission_id,
            group_id,
            practice_id,
            number,
            owner,
            Utc::now(),
        )
        .await?;
    }
    Ok(())
}

pub async fn submission_detail(
    pool: &SqlitePool,
    id: &str,
) -> anyhow::Result<Option<SubmissionDetail>> {
    let row = sqlx::query_as::<_, SubmissionRecord>(concat!(
        r#"
        SELECT
            s.id,
            s.student_name,
            s.group_name,
            s.course,
            s.practice_id,
            p.name AS practice_name,
            s.file_name,
            s.csv_path,
            s.analysis_json,
            COALESCE(s.entry_mode, 'csv') AS entry_mode,
            COALESCE(s.results_visible_to_student, 0) AS results_visible_to_student,
            s.status,
            s.teacher_comment,
            s.score,
            s.submitted_at,
            s.reviewed_at,
            s.measurement_meta_json,
            c.id AS course_id,
            s.group_id,
            COALESCE(c.submission_edit_hours, 4.0) AS submission_edit_hours,
            COALESCE(c.active, 1) AS course_active,
            COALESCE(c.u_sig_figs, 'auto') AS u_sig_figs,
            COALESCE(c.notation, 'auto') AS notation,
            s.subgroup_number,
            (SELECT sn.name FROM subgroup_names sn WHERE sn.group_id = s.group_id AND sn.number = s.subgroup_number) AS subgroup_name,
            s.student_comment,
            COALESCE((SELECT cp.show_reference FROM course_practices cp WHERE cp.course_id = c.id AND cp.practice_id = s.practice_id AND cp.enabled = TRUE), 0) AS show_reference
        FROM submissions s
        JOIN practices p ON p.id = s.practice_id
        "#,
        submission_course_join!(),
        "WHERE s.id = ?1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    let analysis = serde_json::from_str(&row.analysis_json)?;
    let measurement_meta = match &row.measurement_meta_json {
        Some(json) => serde_json::from_str(json).ok(),
        None => None,
    };
    let student_results = student_results_for(pool, &row.id).await?;
    let measurements = measurements_for(pool, &row.id).await?;
    let members = report_members_for(pool, &row.id).await?;
    let result_tolerances = result_tolerances_for(pool, &row.id, "tolerance").await?;
    let result_tolerances_u = result_tolerances_for(pool, &row.id, "tolerance_u").await?;
    let editable_until = editable_until(row.submitted_at, row.submission_edit_hours);
    let can_edit = edit_refusal(
        &row.entry_mode,
        &row.status,
        row.results_visible_to_student,
        row.course_active,
        editable_until,
        Utc::now(),
    )
    .is_none();
    let display_symbols = crate::practices::submission_display_symbols(pool, &row.id).await?;
    let comparisons = crate::practices::submission_comparisons(pool, &row.id).await?;
    let references = submission_references(pool, &row, &analysis, &student_results).await?;
    let report_item = report_item_for(pool, &row.id).await?;
    let manual_report_members = match &report_item {
        Some(item) => manual_members(pool, &row.id, &item.component_id).await?,
        None => Vec::new(),
    };
    Ok(Some(SubmissionDetail {
        show_reference: row.show_reference,
        references,
        display_symbols,
        comparisons,
        id: row.id,
        student_name: row.student_name,
        group_name: row.group_name,
        course: row.course,
        course_id: row.course_id,
        group_id: row.group_id,
        practice_id: row.practice_id,
        practice_name: row.practice_name,
        file_name: row.file_name,
        entry_mode: row.entry_mode,
        results_visible_to_student: row.results_visible_to_student,
        analysis,
        student_results,
        status: row.status,
        teacher_comment: row.teacher_comment,
        score: row.score,
        submitted_at: row.submitted_at,
        reviewed_at: row.reviewed_at,
        measurement_meta,
        editable_until: Some(editable_until),
        can_edit,
        can_attach: can_edit,
        late: None,
        course_active: row.course_active,
        u_sig_figs: row.u_sig_figs,
        notation: row.notation,
        measurements,
        subgroup_number: row.subgroup_number,
        subgroup_name: row.subgroup_name,
        members,
        report_item,
        manual_report_members,
        report_grade: None,
        result_tolerances,
        result_tolerances_u,
        student_comment: row.student_comment,
    }))
}

async fn submission_references(
    pool: &SqlitePool,
    row: &SubmissionRecord,
    analysis: &serde_json::Value,
    student_results: &[StudentResult],
) -> anyhow::Result<std::collections::BTreeMap<String, SubmissionReference>> {
    let Some(course_id) = row.course_id.as_deref() else {
        return Ok(Default::default());
    };
    let refs = crate::db::resolve_references(
        pool,
        course_id,
        &row.practice_id,
        row.group_id.as_deref(),
        row.subgroup_number,
    )
    .await?;
    if refs.is_empty() {
        return Ok(Default::default());
    }
    let definition = match crate::practices::submission_definition(pool, &row.id).await {
        Ok(Some(definition)) => definition,
        Ok(None) => return Ok(Default::default()),
        Err(error) => {
            tracing::warn!(submission_id = %row.id, %error, "la versión de la entrega es ilegible: sin referencias");
            return Ok(Default::default());
        }
    };
    Ok(references_for(
        &definition,
        analysis,
        student_results,
        &refs,
    ))
}

fn references_for(
    definition: &crate::practices::PracticeDefinition,
    analysis: &serde_json::Value,
    student_results: &[StudentResult],
    refs: &HashMap<String, crate::db::Reference>,
) -> std::collections::BTreeMap<String, SubmissionReference> {
    let alpha = definition.alpha();
    let repeated = definition.determination_results();
    let averaged = definition.averaged_results();
    let mut out = std::collections::BTreeMap::new();
    for result in &definition.results {
        let Some(reference) = refs.get(&result.id) else {
            continue;
        };
        let ref_u = reference.u_expanded.map_or(0.0, |u| u / reference.k);
        let target = if averaged.contains(&result.symbol) {
            Some(format!("{}_medio", result.symbol))
        } else if repeated.iter().any(|(s, _)| s == &result.symbol) {
            None
        } else {
            Some(result.symbol.clone())
        };
        let part = definition.result_part(&result.symbol);
        let part_section = part
            .and_then(|part| {
                analysis["parts"]
                    .as_array()?
                    .iter()
                    .find(|p| p["part_id"] == part)
            })
            .map(|p| &p["analysis"]);
        let section = match part {
            Some(_) => part_section,
            None => Some(analysis),
        };
        let found = target.as_deref().and_then(|target| {
            section?["derived"]
                .as_array()?
                .iter()
                .find(|d| d["symbol"] == target)
        });
        let row_for = |value: f64, u: f64, nu: f64, u_expanded: Option<f64>, has_uncertainty| {
            let (deviation_pct, compatibility) = crate::uncertainty::reference_row(
                value,
                u,
                nu,
                reference.value,
                ref_u,
                &result.tails,
                alpha,
            );
            ReferenceRow {
                value,
                u_expanded,
                has_uncertainty,
                deviation_pct,
                compatibility,
            }
        };
        let mut factor = section
            .filter(|section| section["confidence"].is_null())
            .and_then(|section| section["k"].as_f64())
            .filter(|k| k.is_finite() && *k > 0.0)
            .unwrap_or_else(|| {
                let coverage = part
                    .and_then(|part| definition.parts.iter().find(|p| p.id == part))
                    .and_then(|p| p.expansion.as_ref())
                    .and_then(crate::practices::Expansion::coverage)
                    .unwrap_or_else(|| definition.coverage());
                match coverage {
                    crate::uncertainty::Coverage::K(k) => k,
                    crate::uncertainty::Coverage::T(_) => f64::NAN,
                }
            });
        let mut app_nu = f64::INFINITY;
        let app = found.and_then(|d| {
            let value = d["value"].as_f64()?;
            let has_u = d["has_uncertainty"].as_bool().unwrap_or(true);
            if has_u {
                app_nu = match d.get("nu") {
                    None => f64::NAN,
                    Some(nu) => nu.as_f64().unwrap_or(f64::INFINITY),
                };
            }
            let u = if has_u {
                d["u"].as_f64().unwrap_or(f64::NAN)
            } else {
                0.0
            };
            let u_expanded = d["u_expanded"].as_f64().filter(|_| has_u);
            if let Some(f) = u_expanded
                .map(|e| e / u)
                .filter(|f| f.is_finite() && *f > 0.0)
            {
                factor = f;
            }
            Some(row_for(value, u, app_nu, u_expanded, has_u))
        });
        let student = target.as_deref().and_then(|target| {
            let s = student_results.iter().find(|s| s.symbol == target)?;
            let u = match s.u_expanded {
                Some(e) => e / factor,
                None if result.has_uncertainty => f64::NAN,
                None => 0.0,
            };
            Some(row_for(
                s.value,
                u,
                app_nu,
                s.u_expanded,
                result.has_uncertainty,
            ))
        });
        let level = match (&reference.group_id, reference.subgroup_number) {
            (None, _) => "curso",
            (Some(_), None) => "grupo",
            (Some(_), Some(_)) => "subgrupo",
        };
        out.insert(
            result.symbol.clone(),
            SubmissionReference {
                value: reference.value,
                u_expanded: reference.u_expanded,
                k: reference.k,
                level,
                has_uncertainty: result.has_uncertainty,
                averaged: averaged.contains(&result.symbol),
                app,
                student,
            },
        );
    }
    out
}

async fn result_tolerances_for(
    pool: &SqlitePool,
    submission_id: &str,
    column: &str,
) -> anyhow::Result<HashMap<String, f64>> {
    Ok(
        sqlx::query_as::<_, (String, f64)>(sqlx::AssertSqlSafe(format!(
            "SELECT json_extract(r.value, '$.symbol'), json_extract(r.value, '$.{column}') \
         FROM submissions s JOIN practices p ON p.id = s.practice_id \
         JOIN practice_versions v ON v.id = COALESCE(s.practice_version_id, p.current_version_id), \
         json_each(v.definition_json, '$.results') r \
         WHERE s.id = ?1 AND json_extract(r.value, '$.{column}') IS NOT NULL \
         UNION ALL \
         SELECT pr.symbol, pr.{column} FROM submissions s \
         JOIN practices p ON p.id = s.practice_id \
         JOIN practice_results pr ON pr.practice_id = s.practice_id \
         WHERE s.id = ?1 AND pr.{column} IS NOT NULL \
         AND COALESCE(s.practice_version_id, p.current_version_id) IS NULL"
        )))
        .bind(submission_id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect(),
    )
}

pub async fn measurements_for(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Vec<SubmissionMeasurement>> {
    Ok(sqlx::query_as::<_, SubmissionMeasurement>(
        "SELECT quantity_id, instrument_id, scale_id, operator_index, point_index, replicate_index, \
         value, value_u, appreciation, appreciation_unit \
         FROM submission_measurements WHERE submission_id = ?1 \
         ORDER BY quantity_id, operator_index, point_index, replicate_index",
    )
    .bind(submission_id)
    .fetch_all(pool)
    .await?)
}

pub async fn student_results_for(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Vec<StudentResult>> {
    Ok(sqlx::query_as::<_, StudentResult>(
        "SELECT symbol, value, u_expanded FROM submission_student_results \
         WHERE submission_id = ?1 ORDER BY symbol",
    )
    .bind(submission_id)
    .fetch_all(pool)
    .await?)
}

pub async fn save_student_results(
    pool: &SqlitePool,
    submission_id: &str,
    results: &[StudentResultInput],
    by_student: bool,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    if by_student {
        ensure_submission_course_open(&mut tx, submission_id).await?;
        crate::courses::ensure_submission_on_time_in(&mut tx, None, submission_id, Utc::now())
            .await?;
    }
    save_student_results_in(&mut tx, submission_id, results).await?;
    tx.commit().await?;
    Ok(())
}

pub async fn save_student_results_in(
    conn: &mut sqlx::SqliteConnection,
    submission_id: &str,
    results: &[StudentResultInput],
) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM submission_student_results WHERE submission_id = ?1")
        .bind(submission_id)
        .execute(&mut *conn)
        .await?;
    for input in results {
        if !input.value.is_finite() {
            continue;
        }
        let u = input.u_expanded.filter(|u| u.is_finite());
        sqlx::query(
            "INSERT INTO submission_student_results \
             (id, submission_id, symbol, value, u_expanded, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(submission_id, symbol) DO UPDATE SET \
             value = excluded.value, u_expanded = excluded.u_expanded",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(submission_id)
        .bind(input.symbol.trim())
        .bind(input.value)
        .bind(u)
        .bind(Utc::now())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
pub enum EditRefusal {
    CourseArchived,
    NotForm,
    Expired,
    Reviewed,
    ResultsVisible,
}

impl EditRefusal {
    /// El aviso para el alumno, con el verbo de la acción rechazada.
    ///
    /// ```
    /// use quantify::submissions::EditRefusal;
    /// assert_eq!(EditRefusal::Reviewed.message("cancelar"), "No podés cancelar una entrega que ya fue corregida.");
    /// assert_eq!(EditRefusal::ResultsVisible.message("modificar"), "No podés modificar una entrega con los resultados habilitados por el docente.");
    /// ```
    pub fn message(&self, verb: &str) -> String {
        match self {
            EditRefusal::CourseArchived => {
                format!("El curso fue archivado: ya no podés {verb} esta entrega.")
            }
            EditRefusal::NotForm => format!("Las entregas por CSV no se pueden {verb}."),
            EditRefusal::Expired => {
                format!("El plazo de edición venció: ya no podés {verb} esta entrega.")
            }
            EditRefusal::Reviewed => format!("No podés {verb} una entrega que ya fue corregida."),
            EditRefusal::ResultsVisible => format!(
                "No podés {verb} una entrega con los resultados habilitados por el docente."
            ),
        }
    }
}

pub(crate) fn editable_until(submitted_at: DateTime<Utc>, edit_hours: f64) -> DateTime<Utc> {
    submitted_at + chrono::Duration::milliseconds((edit_hours * 3_600_000.0) as i64)
}

/// Por qué una entrega ya no se puede editar ni cancelar, o `None` si se puede.
///
/// ```
/// use quantify::submissions::{edit_refusal, EditRefusal};
/// let now = chrono::Utc::now();
/// let later = now + chrono::Duration::hours(1);
/// assert_eq!(edit_refusal("form", "pendiente", false, true, later, now), None);
/// assert_eq!(edit_refusal("form", "pendiente", false, false, later, now), Some(EditRefusal::CourseArchived));
/// assert_eq!(edit_refusal("form", "pendiente", false, true, now, now), Some(EditRefusal::Expired));
/// assert_eq!(edit_refusal("form", "aprobada", false, true, later, now), Some(EditRefusal::Reviewed));
/// assert_eq!(edit_refusal("form", "aprobada", true, true, later, now), Some(EditRefusal::Reviewed));
/// assert_eq!(edit_refusal("form", "pendiente", true, true, later, now), Some(EditRefusal::ResultsVisible));
/// assert_eq!(edit_refusal("csv", "pendiente", false, true, later, now), Some(EditRefusal::NotForm));
/// ```
pub fn edit_refusal(
    entry_mode: &str,
    status: &str,
    results_visible_to_student: bool,
    course_active: bool,
    editable_until: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<EditRefusal> {
    if !course_active {
        Some(EditRefusal::CourseArchived)
    } else if entry_mode != "form" {
        Some(EditRefusal::NotForm)
    } else if now >= editable_until {
        Some(EditRefusal::Expired)
    } else if status != "pendiente" {
        Some(EditRefusal::Reviewed)
    } else if results_visible_to_student {
        Some(EditRefusal::ResultsVisible)
    } else {
        None
    }
}

#[derive(Debug, PartialEq)]
pub enum SubmissionConflict {
    Gone,
    FilesChanged,
}

impl std::fmt::Display for SubmissionConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SubmissionConflict::Gone => "entrega no encontrada",
            SubmissionConflict::FilesChanged => {
                "Cambiaron los adjuntos de la entrega; volvé a intentarlo."
            }
        })
    }
}

impl std::error::Error for SubmissionConflict {}

async fn edit_refusal_in(
    conn: &mut SqliteConnection,
    id: &str,
) -> anyhow::Result<Option<Option<EditRefusal>>> {
    let row: Option<(String, String, bool, bool, DateTime<Utc>, f64)> = sqlx::query_as(concat!(
        "SELECT COALESCE(s.entry_mode, 'csv'), s.status, \
         COALESCE(s.results_visible_to_student, 0), COALESCE(c.active, 1), s.submitted_at, \
         COALESCE(c.submission_edit_hours, 4.0) FROM submissions s",
        submission_course_join!(),
        "WHERE s.id = ?1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(
        row.map(|(mode, status, published, active, submitted_at, hours)| {
            let until = editable_until(submitted_at, hours);
            edit_refusal(&mode, &status, published, active, until, Utc::now())
        }),
    )
}

pub(crate) async fn ensure_editable(
    conn: &mut SqliteConnection,
    id: &str,
    verb: &str,
) -> anyhow::Result<()> {
    match edit_refusal_in(conn, id).await? {
        None => Err(SubmissionConflict::Gone.into()),
        Some(Some(refusal)) => anyhow::bail!(refusal.message(verb)),
        Some(None) => Ok(()),
    }
}

pub async fn delete_submission(
    pool: &SqlitePool,
    upload_dir: &Path,
    id: &str,
    expected_files: Option<Vec<String>>,
    by_user: Option<&str>,
) -> anyhow::Result<()> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_editable(&mut tx, id, "cancelar").await?;
    if let Some(user_id) = by_user {
        crate::courses::ensure_submission_on_time_in(&mut tx, Some(user_id), id, Utc::now())
            .await?;
    }
    let report = report_course(&mut tx, id).await?;
    if let (Some(user_id), Some((practice_id, Some(course_id)))) = (by_user, &report) {
        ensure_student_keeps_access(&mut tx, user_id, course_id, practice_id).await?;
    }
    let group_id: Option<String> =
        sqlx::query_scalar("SELECT group_id FROM submissions WHERE id = ?1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let members = accepted_members(&mut tx, id).await?;
    let students = match by_user {
        Some(user_id) => students_losing_the_report(&mut tx, id, user_id).await?,
        None => Vec::new(),
    };
    sqlx::query("DELETE FROM submission_measurements WHERE submission_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM submission_student_results WHERE submission_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM report_members WHERE submission_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let mut files: Vec<String> = sqlx::query_scalar(
        "DELETE FROM files WHERE owner_kind = 'submission' AND owner_id = ?1 RETURNING id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    if let Some(mut expected) = expected_files {
        expected.sort();
        files.sort();
        if expected != files {
            return Err(SubmissionConflict::FilesChanged.into());
        }
    }
    sqlx::query("DELETE FROM submissions WHERE id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if let (Some(group_id), Some((practice_id, Some(course_id)))) = (&group_id, &report) {
        for (student_id, name) in &students {
            let teammate = (by_user != Some(student_id.as_str())).then_some(name.as_str());
            ensure_student_can_submit_again(
                &mut tx,
                student_id,
                teammate,
                group_id,
                course_id,
                practice_id,
            )
            .await?;
        }
    }
    sync_report_grades(&mut tx, report, &members).await?;
    tx.commit().await?;
    for file in files {
        crate::files::remove_from_disk(upload_dir, &file).await;
    }
    Ok(())
}

async fn ensure_student_keeps_access(
    conn: &mut SqliteConnection,
    user_id: &str,
    course_id: &str,
    practice_id: &str,
) -> anyhow::Result<()> {
    let lost: bool = sqlx::query_scalar(concat!(
        "SELECT NOT ",
        crate::courses::course_staff_sql!("?2", "?1"),
        " AND NOT EXISTS (SELECT 1 FROM course_members cm \
         JOIN course_practices cp ON cp.course_id = cm.course_id \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cm.user_id = ?1 AND cm.course_id = ?2 AND cp.practice_id = ?3 \
         AND cp.enabled = 1 AND p.status = 'publicada')"
    ))
    .bind(user_id)
    .bind(course_id)
    .bind(practice_id)
    .fetch_one(conn)
    .await?;
    anyhow::ensure!(
        !lost,
        "No podés cancelar esta entrega porque ya no tenés disponible el curso o la práctica, \
         y perderías de vista tus datos. Consultá con tu docente."
    );
    Ok(())
}

async fn students_losing_the_report(
    conn: &mut SqliteConnection,
    submission_id: &str,
    cancelled_by: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(concat!(
        "SELECT u.id, u.display_name FROM report_members rm \
         JOIN users u ON u.id = rm.user_id \
         JOIN submissions s ON s.id = rm.submission_id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE rm.submission_id = ?1 AND rm.status = 'accepted' AND NOT ",
        crate::courses::course_staff_sql!("COALESCE(s.course_id, g.course_id)", "rm.user_id"),
        " AND NOT ",
        crate::courses::course_staff_sql!("COALESCE(s.course_id, g.course_id)", "?2"),
        " ORDER BY u.id = ?2 DESC, u.display_name"
    ))
    .bind(submission_id)
    .bind(cancelled_by)
    .fetch_all(conn)
    .await?)
}

async fn ensure_student_can_submit_again(
    conn: &mut SqliteConnection,
    user_id: &str,
    teammate: Option<&str>,
    cancelled_group: &str,
    course_id: &str,
    practice_id: &str,
) -> anyhow::Result<()> {
    let current_group: Option<String> = sqlx::query_scalar(
        "SELECT g.id FROM users u \
         JOIN group_members gm ON gm.user_id = u.id \
         JOIN lab_groups g ON g.id = gm.group_id AND g.course_id = ?3 \
         WHERE u.id = ?2 ORDER BY g.id = ?1 DESC, g.id = u.default_group_id DESC, g.name LIMIT 1",
    )
    .bind(cancelled_group)
    .bind(user_id)
    .bind(course_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(group_id) = current_group else {
        return Ok(());
    };
    let moved = group_id != cancelled_group;
    let (in_other_group, changed_subgroup, their, could) = match teammate {
        None => (
            "ahora estás en otro grupo".to_string(),
            "tu subgrupo cambió".to_string(),
            "tu",
            "podrías",
        ),
        Some(name) => (
            format!("{name} está ahora en otro grupo"),
            format!("{name} cambió de subgrupo"),
            "su",
            "podría",
        ),
    };
    let can_pick_another: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM practice_subgroup_assignments pta \
         JOIN group_members gm ON gm.group_id = pta.group_id AND gm.user_id = pta.user_id \
         WHERE pta.group_id = ?1 AND pta.user_id = ?2 AND pta.practice_id = ?3 \
         AND pta.self_assigned AND gm.subgroup_number IS NULL)",
    )
    .bind(&group_id)
    .bind(user_id)
    .bind(practice_id)
    .fetch_one(&mut *conn)
    .await?;
    let assigned = resolve_user_subgroup(&mut *conn, user_id, &group_id, practice_id).await?;
    if let Some(number) = assigned.filter(|_| !can_pick_another) {
        let reported = find_existing_report(&mut *conn, practice_id, &group_id, number)
            .await?
            .is_some();
        anyhow::ensure!(
            !reported || !moved,
            "No podés cancelar esta entrega: {in_other_group} y {their} subgrupo ya tiene un \
             informe de esta práctica, así que no {could} volver a entregar. Consultá con tu docente."
        );
        anyhow::ensure!(
            !reported,
            "No podés cancelar esta entrega: {changed_subgroup} y el nuevo ya tiene un informe de \
             esta práctica, así que no {could} volver a entregar. Consultá con tu docente."
        );
    }
    anyhow::ensure!(
        !moved
            || crate::courses::late_in(conn, Some(user_id), &group_id, practice_id, Utc::now())
                .await?
                .is_none(),
        "No podés cancelar esta entrega: {in_other_group} y el plazo para entregar esta \
         práctica ya venció, así que no {could} volver a entregar. Consultá con tu docente."
    );
    Ok(())
}

async fn report_course(
    conn: &mut SqliteConnection,
    submission_id: &str,
) -> anyhow::Result<Option<(String, Option<String>)>> {
    Ok(sqlx::query_as(
        "SELECT s.practice_id, COALESCE(s.course_id, g.course_id) FROM submissions s \
             LEFT JOIN lab_groups g ON g.id = s.group_id WHERE s.id = ?1",
    )
    .bind(submission_id)
    .fetch_optional(conn)
    .await?)
}

async fn accepted_members(
    conn: &mut SqliteConnection,
    submission_id: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM report_members WHERE submission_id = ?1 AND status = 'accepted'",
    )
    .bind(submission_id)
    .fetch_all(conn)
    .await?)
}

async fn sync_report_grades(
    conn: &mut SqliteConnection,
    report: Option<(String, Option<String>)>,
    users: &[String],
) -> anyhow::Result<()> {
    let Some((practice_id, Some(course_id))) = report else {
        return Ok(());
    };
    for user in users {
        sync_report_grade(&mut *conn, &practice_id, &course_id, user).await?;
    }
    Ok(())
}

async fn sync_member_grade(
    conn: &mut SqliteConnection,
    submission_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let report = report_course(&mut *conn, submission_id).await?;
    sync_report_grades(conn, report, &[user_id.to_string()]).await
}

async fn manual_members(
    pool: &SqlitePool,
    submission_id: &str,
    component_id: &str,
) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT u.display_name FROM report_members rm \
         JOIN users u ON u.id = rm.user_id \
         JOIN grade_scores gs ON gs.student_id = rm.user_id \
         AND gs.component_id = ?2 AND gs.source = 'manual' \
         WHERE rm.submission_id = ?1 AND rm.status = 'accepted' ORDER BY u.display_name",
    )
    .bind(submission_id)
    .bind(component_id)
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Serialize)]
pub struct ReportGrade {
    pub raw_points: f64,
    pub max_points: f64,
}

pub async fn student_report_grade(
    pool: &SqlitePool,
    item: &ReportItem,
    user_id: &str,
) -> anyhow::Result<Option<ReportGrade>> {
    let raw: Option<f64> = sqlx::query_scalar(
        "SELECT raw_points FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
    )
    .bind(&item.component_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(raw.map(|raw_points| ReportGrade {
        raw_points,
        max_points: item.max_points,
    }))
}

pub async fn report_item_for(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Option<ReportItem>> {
    let mut conn = pool.acquire().await?;
    let Some((practice_id, Some(course_id))) = report_course(&mut conn, submission_id).await?
    else {
        return Ok(None);
    };
    report_item(&mut conn, &practice_id, &course_id).await
}

pub async fn update_review(
    pool: &SqlitePool,
    id: &str,
    review: ReviewSubmission,
) -> anyhow::Result<Option<SubmissionDetail>> {
    let mut tx = crate::db::begin_write(pool).await?;
    let Some(report) = report_course(&mut tx, id).await? else {
        return Ok(None);
    };
    let item = match &report {
        (practice_id, Some(course_id)) => report_item(&mut tx, practice_id, course_id).await?,
        _ => None,
    };
    let stored: Option<f64> = sqlx::query_scalar("SELECT score FROM submissions WHERE id = ?1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if report.1.is_none() && review.score.is_some() && review.score != stored {
        return Err(ReportScoreRejected(
            "la entrega no pertenece a un curso: no se le pueden poner puntos".into(),
        )
        .into());
    }
    check_report_score(review.score, stored, item.map(|item| item.max_points))?;
    let reviewed_at = (review.status != "pendiente").then(Utc::now);
    sqlx::query(
        r#"
        UPDATE submissions
        SET status = ?2,
            teacher_comment = ?3,
            score = ?4,
            reviewed_at = ?5,
            results_visible_to_student = COALESCE(?6, results_visible_to_student)
        WHERE id = ?1
        "#,
    )
    .bind(id)
    .bind(review.status)
    .bind(review.teacher_comment)
    .bind(review.score)
    .bind(reviewed_at)
    .bind(review.results_visible)
    .execute(&mut *tx)
    .await?;
    let members = accepted_members(&mut tx, id).await?;
    sync_report_grades(&mut tx, Some(report), &members).await?;
    tx.commit().await?;

    submission_detail(pool, id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrate, seed_academic, seed_users};
    use crate::users::AuthUser;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::str::FromStr;
    use tempfile::TempDir;

    const TEACHER: &str = "docente@quantify.local";
    const STUDENT: &str = "estudiante@quantify.local";
    const COURSE: &str = "fisica-experimental-i-2026";
    const GROUP: &str = "fisica-exp-i-grupo-1";

    async fn pool() -> (SqlitePool, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let url = format!("sqlite:{}", db_path.to_string_lossy());
        let opts = SqliteConnectOptions::from_str(&url)
            .unwrap()
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        migrate(&pool).await.unwrap();
        (pool, dir)
    }

    async fn seeded() -> (SqlitePool, TempDir) {
        let (pool, dir) = pool().await;
        crate::practices::seed_library(&pool).await.unwrap();
        seed_users(&pool).await.unwrap();
        seed_academic(&pool).await.unwrap();
        (pool, dir)
    }

    async fn find_user(pool: &SqlitePool, email: &str) -> AuthUser {
        sqlx::query_as::<_, AuthUser>(
            "SELECT id, username, email, display_name, role FROM users WHERE email = ?1",
        )
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn make_submission(pool: &SqlitePool, dir: &std::path::Path, student_id: &str) -> String {
        let analysis = crate::analysis::analyze_csv("x,y\n1,2\n2,4\n3,6\n").unwrap();
        create_submission(
            pool,
            dir,
            NewSubmission {
                submitted_by_user_id: student_id.to_string(),
                course_id: COURSE.into(),
                group_id: GROUP.into(),
                practice_id: "p1-estadistica".into(),
                file_name: "medidas.csv".into(),
                csv_content: "x,y\n1,2\n2,4\n3,6\n".into(),
                analysis,
            },
        )
        .await
        .unwrap()
        .unwrap()
        .id
    }

    #[tokio::test]
    async fn moving_a_report_requires_a_group_of_its_course() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;
        let error = update_report_meta(&pool, &id, Some("no-existe"), None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("grupo no encontrado"), "{error}");
        sqlx::query("INSERT INTO courses (id, name, term, created_at) VALUES ('otro', 'Otro', '2026', '2026-01-01')")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO lab_groups (id, course_id, name, subgroup_count, created_at) VALUES ('ajeno', 'otro', 'G', 4, '2026-01-01')")
            .execute(&pool)
            .await
            .unwrap();
        assert!(update_report_meta(&pool, &id, Some("ajeno"), None)
            .await
            .is_err());
        assert!(update_report_meta(&pool, &id, Some(GROUP), Some(2))
            .await
            .unwrap()
            .is_some());
    }

    async fn grade_category(pool: &SqlitePool, equal_items: bool) -> GradeCategory {
        create_grade_category(
            pool,
            CreateGradeCategory {
                course_id: COURSE.into(),
                fields: GradeCategoryFields {
                    kind: "pregunta".into(),
                    name: "Preguntas".into(),
                    equal_items,
                    total_points: Some(10.0),
                    min_pct: None,
                    expected_scores: 0,
                },
            },
        )
        .await
        .unwrap()
    }

    async fn grade_item(
        pool: &SqlitePool,
        category_id: &str,
        weight: Option<f64>,
    ) -> GradeComponent {
        create_grade_component(
            pool,
            CreateGradeComponent {
                category_id: category_id.into(),
                fields: GradeComponentFields {
                    name: "P1".into(),
                    max_points: 10.0,
                    weight_points: weight,
                    practice_id: None,
                    expected_scores: 0,
                },
            },
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn grade_component_position_increments() {
        let (pool, _dir) = seeded().await;
        let category = grade_category(&pool, true).await;
        let c1 = grade_item(&pool, &category.id, None).await;
        let c2 = grade_item(&pool, &category.id, None).await;
        assert_eq!(category.position, 1);
        assert_eq!(c1.position, 1);
        assert_eq!(c2.position, 2);
    }

    #[tokio::test]
    async fn upsert_grade_score_normalizes_and_rejects_over_max() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let category = grade_category(&pool, false).await;
        let component = grade_item(&pool, &category.id, Some(5.0)).await;
        grade_item(&pool, &category.id, Some(5.0)).await;
        let score = |component_id: &str, raw_points: Option<f64>| UpsertGradeScore {
            component_id: component_id.into(),
            student_id: student.id.clone(),
            raw_points,
            comment: None,
        };

        upsert_grade_score(&pool, score(&component.id, Some(8.0)))
            .await
            .unwrap();
        assert!(upsert_grade_score(&pool, score(&component.id, Some(11.0)))
            .await
            .is_err());
        assert!(upsert_grade_score(&pool, score("no-existe", Some(1.0)))
            .await
            .is_err());

        let teacher = find_user(&pool, TEACHER).await;
        let summary = |books: Vec<CourseGradebook>| {
            books
                .into_iter()
                .find(|b| b.course.id == COURSE)
                .unwrap()
                .students
                .into_iter()
                .find(|s| s.student.id == student.id)
                .unwrap()
        };
        let graded = summary(gradebook_for_user(&pool, &teacher).await.unwrap());
        assert!((graded.total_points - 4.0).abs() < 1e-9);
        assert_eq!(graded.total_possible, 10.0);
        assert_eq!(graded.total_pct, Some(40.0));
        assert_eq!(graded.scores[1].raw_points, None);
        assert_eq!(graded.scores[1].normalized_points, 0.0);
        assert_eq!(graded.totals_by_category[0].pct, Some(40.0));

        upsert_grade_score(&pool, score(&component.id, None))
            .await
            .unwrap();
        let cleared = summary(gradebook_for_user(&pool, &teacher).await.unwrap());
        assert_eq!(cleared.total_points, 0.0);
        assert_eq!(cleared.scores[0].raw_points, None);
    }

    #[tokio::test]
    async fn deleting_grade_schema_refuses_scores_the_teacher_did_not_see() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let category = grade_category(&pool, false).await;
        let item = grade_item(&pool, &category.id, Some(5.0)).await;
        let other = grade_item(&pool, &category.id, Some(5.0)).await;
        let scores = |pool: SqlitePool| async move {
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM grade_scores")
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        for component in [&item, &other] {
            upsert_grade_score(
                &pool,
                UpsertGradeScore {
                    component_id: component.id.clone(),
                    student_id: student.id.clone(),
                    raw_points: Some(7.0),
                    comment: None,
                },
            )
            .await
            .unwrap();
        }

        let err = delete_grade_component(&pool, &item.id, 0)
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Hay 1 nota cargada en el ítem; recargá y confirmá de nuevo."
        );
        let err = delete_grade_category(&pool, &category.id, 1)
            .await
            .unwrap_err();
        assert!(err
            .to_string()
            .starts_with("Hay 2 notas cargadas en la categoría"));
        assert_eq!(scores(pool.clone()).await, 2);

        assert!(delete_grade_component(&pool, &item.id, 1).await.unwrap());
        assert_eq!(scores(pool.clone()).await, 1);
        assert!(delete_grade_category(&pool, &category.id, 1).await.unwrap());
        assert_eq!(scores(pool.clone()).await, 0);
    }

    #[tokio::test]
    async fn deleting_grade_schema_ignores_scores_of_people_no_longer_shown() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let category = grade_category(&pool, false).await;
        let item = grade_item(&pool, &category.id, Some(5.0)).await;
        upsert_grade_score(
            &pool,
            UpsertGradeScore {
                component_id: item.id.clone(),
                student_id: student.id.clone(),
                raw_points: Some(7.0),
                comment: None,
            },
        )
        .await
        .unwrap();
        sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
            .bind(&student.id)
            .execute(&pool)
            .await
            .unwrap();

        assert!(delete_grade_component(&pool, &item.id, 0).await.unwrap());
        assert!(delete_grade_category(&pool, &category.id, 0).await.unwrap());
    }

    #[tokio::test]
    async fn lowering_the_max_ignores_scores_of_people_no_longer_shown() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let category = grade_category(&pool, false).await;
        let item = grade_item(&pool, &category.id, Some(5.0)).await;
        upsert_grade_score(
            &pool,
            UpsertGradeScore {
                component_id: item.id.clone(),
                student_id: student.id.clone(),
                raw_points: Some(9.0),
                comment: None,
            },
        )
        .await
        .unwrap();
        let lower = || GradeComponentFields {
            name: item.name.clone(),
            max_points: 8.0,
            weight_points: Some(5.0),
            practice_id: None,
            expected_scores: 0,
        };
        assert!(update_grade_component(&pool, &item.id, lower())
            .await
            .is_err());
        sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
            .bind(&student.id)
            .execute(&pool)
            .await
            .unwrap();

        let updated = update_grade_component(&pool, &item.id, lower())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.max_points, 8.0);
    }

    #[tokio::test]
    async fn a_student_turned_teacher_still_counts_where_they_are_enrolled() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let category = grade_category(&pool, false).await;
        let item = grade_item(&pool, &category.id, Some(5.0)).await;
        upsert_grade_score(
            &pool,
            UpsertGradeScore {
                component_id: item.id.clone(),
                student_id: student.id.clone(),
                raw_points: Some(9.0),
                comment: None,
            },
        )
        .await
        .unwrap();
        sqlx::query("UPDATE users SET role = 'docente' WHERE id = ?1")
            .bind(&student.id)
            .execute(&pool)
            .await
            .unwrap();

        let lower = GradeComponentFields {
            name: item.name.clone(),
            max_points: 8.0,
            weight_points: Some(5.0),
            practice_id: None,
            expected_scores: 0,
        };
        let err = update_grade_component(&pool, &item.id, lower)
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), "hay notas que superan el nuevo máximo");
        for err in [
            delete_grade_component(&pool, &item.id, 0).await,
            delete_grade_category(&pool, &category.id, 0).await,
        ] {
            assert!(err
                .unwrap_err()
                .to_string()
                .starts_with("Hay 1 nota cargada"));
        }
    }

    #[tokio::test]
    async fn an_archived_course_rejects_a_csv_submission_at_write_time() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        let csv = "x,y\n1,2\n2,4\n3,6\n";
        let err = create_submission(
            &pool,
            dir.path(),
            NewSubmission {
                submitted_by_user_id: student.id.clone(),
                course_id: COURSE.into(),
                group_id: GROUP.into(),
                practice_id: "p1-estadistica".into(),
                file_name: "medidas.csv".into(),
                csv_content: csv.into(),
                analysis: crate::analysis::analyze_csv(csv).unwrap(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "El curso está archivado: ya no se aceptan entregas."
        );
    }

    #[tokio::test]
    async fn an_archived_course_stays_in_the_student_gradebook() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        let books = gradebook_for_user(&pool, &student).await.unwrap();
        let book = books.into_iter().find(|b| b.course.id == COURSE).unwrap();
        assert!(!book.course.active);
    }

    #[tokio::test]
    async fn a_csv_submission_is_pinned_to_the_current_version() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let analysis = crate::analysis::analyze_csv(
            "x,y
1,2
2,4
3,6
",
        )
        .unwrap();
        let created = create_submission(
            &pool,
            dir.path(),
            NewSubmission {
                submitted_by_user_id: student.id.clone(),
                course_id: COURSE.into(),
                group_id: GROUP.into(),
                practice_id: "p1-estadistica".into(),
                file_name: "medidas.csv".into(),
                csv_content: "x,y
1,2
2,4
3,6
"
                .into(),
                analysis,
            },
        )
        .await
        .unwrap()
        .unwrap();
        let current = crate::practices::current_version(&pool, "p1-estadistica")
            .await
            .unwrap()
            .unwrap();
        let (pinned,): (Option<String>,) =
            sqlx::query_as("SELECT practice_version_id FROM submissions WHERE id = ?1")
                .bind(&created.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(pinned, Some(current.id));
    }

    #[tokio::test]
    async fn the_submission_list_carries_the_course_of_each_submission() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let practices: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM practices WHERE current_version_id IS NOT NULL ORDER BY id LIMIT 3",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(practices.len(), 3);
        let mut ids = Vec::new();
        for (practice_id,) in practices {
            let created = create_submission(
                &pool,
                dir.path(),
                NewSubmission {
                    submitted_by_user_id: student.id.clone(),
                    course_id: COURSE.into(),
                    group_id: GROUP.into(),
                    practice_id,
                    file_name: "medidas.csv".into(),
                    csv_content: "x,y\n1,2\n2,4\n3,6\n".into(),
                    analysis: crate::analysis::analyze_csv("x,y\n1,2\n2,4\n3,6\n").unwrap(),
                },
            )
            .await
            .unwrap()
            .unwrap();
            ids.push(created.id);
        }
        sqlx::query(
            "INSERT INTO courses (id, name, term, active, created_at) \
             VALUES ('zoologia-2027', 'Zoologia', '2027', 1, '2026-01-01T00:00:00Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
            .bind(&ids[0])
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE submissions SET group_id = NULL WHERE id = ?1")
            .bind(&ids[1])
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE submissions SET course_id = 'zoologia-2027', course = 'Zoologia (2027)' WHERE id = ?1")
            .bind(&ids[2])
            .execute(&pool)
            .await
            .unwrap();

        let teacher = find_user(&pool, TEACHER).await;
        sqlx::query(
            "INSERT INTO course_staff (course_id, user_id, manager, created_at) \
             VALUES ('zoologia-2027', ?1, 0, '2026-01-01T00:00:00Z')",
        )
        .bind(&teacher.id)
        .execute(&pool)
        .await
        .unwrap();
        for (user, expected) in [
            (
                &teacher,
                [Some("zoologia-2027"), Some(COURSE), Some(COURSE)],
            ),
            (
                &student,
                [Some(COURSE), Some(COURSE), Some("zoologia-2027")],
            ),
        ] {
            let list = submission_list_for_user(&pool, user).await.unwrap();
            let courses: Vec<_> = list.iter().map(|item| item.course_id.as_deref()).collect();
            assert_eq!(courses, expected);
        }
    }

    #[tokio::test]
    async fn submission_lifecycle() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let analysis = crate::analysis::analyze_csv("x,y\n1,2\n2,4\n3,6\n").unwrap();

        let created = create_submission(
            &pool,
            dir.path(),
            NewSubmission {
                submitted_by_user_id: student.id.clone(),
                course_id: COURSE.into(),
                group_id: GROUP.into(),
                practice_id: "p1-estadistica".into(),
                file_name: "medidas.csv".into(),
                csv_content: "x,y\n1,2\n2,4\n3,6\n".into(),
                analysis,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(created.status, "pendiente");

        let teacher = find_user(&pool, TEACHER).await;
        assert_eq!(
            submission_list_for_user(&pool, &teacher)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            submission_list_for_user(&pool, &student)
                .await
                .unwrap()
                .len(),
            1
        );

        assert_eq!(
            submission_owner_id(&pool, &created.id)
                .await
                .unwrap()
                .as_deref(),
            Some(student.id.as_str())
        );
        let detail = submission_detail(&pool, &created.id)
            .await
            .unwrap()
            .unwrap();
        assert!(!detail.results_visible_to_student);

        let reviewed = update_review(
            &pool,
            &created.id,
            ReviewSubmission {
                status: "aprobada".into(),
                teacher_comment: Some("ok".into()),
                score: None,
                results_visible: Some(true),
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(reviewed.status, "aprobada");
        assert_eq!(reviewed.score, None);
        assert!(reviewed.results_visible_to_student);
        assert!(reviewed.reviewed_at.is_some());

        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let retouched = update_review(
            &pool,
            &created.id,
            ReviewSubmission {
                status: "aprobada".into(),
                teacher_comment: Some("ok, corregido".into()),
                score: None,
                results_visible: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(retouched.teacher_comment.as_deref(), Some("ok, corregido"));
        assert!(retouched.reviewed_at > reviewed.reviewed_at);

        let again = update_review(
            &pool,
            &created.id,
            ReviewSubmission {
                status: "observada".into(),
                teacher_comment: None,
                score: None,
                results_visible: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert!(again.results_visible_to_student);
        assert!(again.reviewed_at >= retouched.reviewed_at);

        let draft = update_review(
            &pool,
            &created.id,
            ReviewSubmission {
                status: "pendiente".into(),
                teacher_comment: Some("borrador".into()),
                score: None,
                results_visible: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(draft.reviewed_at, None);
    }

    #[tokio::test]
    async fn attaching_to_a_missing_submission_is_not_found_and_leaves_no_file() {
        let (pool, dir) = seeded().await;
        let file = crate::files::StoredFile {
            id: Uuid::new_v4().to_string(),
            owner_kind: "submission".into(),
            owner_id: "no-existe".into(),
            original_name: "informe.pdf".into(),
            ext: "pdf".into(),
            size: 1,
            created_at: Utc::now(),
        };
        let student = find_user(&pool, STUDENT).await;
        let stored = store_submission_file(&pool, dir.path(), &file, b"x", &student.id)
            .await
            .unwrap();
        assert_eq!(stored, Err(AttachRefusal::NotFound));
        assert!(!crate::files::path(dir.path(), &file.id).exists());
        let deleted = delete_submission_file(&pool, dir.path(), "no-existe", &file.id, &student.id)
            .await
            .unwrap();
        assert_eq!(deleted, Err(AttachRefusal::NotFound));
    }

    #[tokio::test]
    async fn only_accepted_members_attach_inside_the_transaction() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let teacher = find_user(&pool, TEACHER).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;
        sqlx::query("UPDATE submissions SET entry_mode = 'form'")
            .execute(&pool)
            .await
            .unwrap();
        let file = crate::files::StoredFile {
            id: Uuid::new_v4().to_string(),
            owner_kind: "submission".into(),
            owner_id: id.clone(),
            original_name: "informe.pdf".into(),
            ext: "pdf".into(),
            size: 1,
            created_at: Utc::now(),
        };
        let stored = store_submission_file(&pool, dir.path(), &file, b"x", &teacher.id)
            .await
            .unwrap();
        assert_eq!(stored, Err(AttachRefusal::NotMember));
        assert!(!crate::files::path(dir.path(), &file.id).exists());
        store_submission_file(&pool, dir.path(), &file, b"x", &student.id)
            .await
            .unwrap()
            .unwrap();
        let deleted = delete_submission_file(&pool, dir.path(), &id, &file.id, &teacher.id)
            .await
            .unwrap();
        assert_eq!(deleted, Err(AttachRefusal::NotMember));
        assert!(crate::files::path(dir.path(), &file.id).exists());
    }

    #[tokio::test]
    async fn invitations_of_a_legacy_submission_follow_its_group_course() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let invitee = find_user(&pool, TEACHER).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;
        sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
             VALUES (?1, ?2, 'member', 'pending', ?3)",
        )
        .bind(&id)
        .bind(&invitee.id)
        .bind(Utc::now())
        .execute(&pool)
        .await
        .unwrap();
        let pending = pending_invitations_for(&pool, &invitee.id).await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].late, None);
        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        let pending = pending_invitations_for(&pool, &invitee.id).await.unwrap();
        assert!(pending.is_empty());
        let accepted = accept_report_invitation(&pool, &id, &invitee.id)
            .await
            .unwrap();
        assert!(matches!(accepted, AcceptOutcome::CourseArchived));
    }

    #[tokio::test]
    async fn writes_recheck_the_course_inside_their_transaction() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let teacher = find_user(&pool, TEACHER).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;
        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        let archived = |result: anyhow::Result<()>| {
            assert!(result.unwrap_err().to_string().contains("archivado"));
        };

        archived(save_student_results(&pool, &id, &[], true).await);
        archived(delete_submission(&pool, dir.path(), &id, None, None).await);
        archived(
            add_report_member(&pool, &id, &teacher.id, false)
                .await
                .map(drop),
        );
        archived(
            remove_report_member(&pool, &id, &student.id)
                .await
                .map(drop),
        );
        archived(
            update_report_meta(&pool, &id, None, Some(2))
                .await
                .map(drop),
        );
        save_student_results(&pool, &id, &[], false).await.unwrap();
        assert!(submission_detail(&pool, &id).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn student_results_save_read_and_replace() {
        let (pool, dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;

        assert!(student_results_for(&pool, &id).await.unwrap().is_empty());

        save_student_results(
            &pool,
            &id,
            &[
                StudentResultInput {
                    symbol: "Q".into(),
                    value: 11.0,
                    u_expanded: Some(0.5),
                },
                StudentResultInput {
                    symbol: "R".into(),
                    value: 3.0,
                    u_expanded: None,
                },
                StudentResultInput {
                    symbol: "bad".into(),
                    value: f64::NAN,
                    u_expanded: None,
                },
            ],
            true,
        )
        .await
        .unwrap();

        let saved = student_results_for(&pool, &id).await.unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].symbol, "Q");
        assert!((saved[0].value - 11.0).abs() < 1e-12);
        assert_eq!(saved[0].u_expanded, Some(0.5));
        assert_eq!(saved[1].symbol, "R");
        assert_eq!(saved[1].u_expanded, None);

        let detail = submission_detail(&pool, &id).await.unwrap().unwrap();
        assert_eq!(detail.student_results.len(), 2);

        save_student_results(
            &pool,
            &id,
            &[StudentResultInput {
                symbol: "Q".into(),
                value: 12.0,
                u_expanded: Some(0.7),
            }],
            true,
        )
        .await
        .unwrap();
        let replaced = student_results_for(&pool, &id).await.unwrap();
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].symbol, "Q");
        assert!((replaced[0].value - 12.0).abs() < 1e-12);

        save_student_results(
            &pool,
            &id,
            &[
                StudentResultInput {
                    symbol: "Q".into(),
                    value: 1.0,
                    u_expanded: None,
                },
                StudentResultInput {
                    symbol: "Q".into(),
                    value: 2.0,
                    u_expanded: Some(0.1),
                },
            ],
            true,
        )
        .await
        .unwrap();
        let deduped = student_results_for(&pool, &id).await.unwrap();
        assert_eq!(deduped.len(), 1);
        assert!((deduped[0].value - 2.0).abs() < 1e-12);
        assert_eq!(deduped[0].u_expanded, Some(0.1));
    }

    #[tokio::test]
    async fn student_results_cascade_on_submission_delete() {
        let (pool, dir) = seeded().await;
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&pool)
            .await
            .unwrap();
        let student = find_user(&pool, STUDENT).await;
        let id = make_submission(&pool, dir.path(), &student.id).await;
        save_student_results(
            &pool,
            &id,
            &[StudentResultInput {
                symbol: "Q".into(),
                value: 1.0,
                u_expanded: None,
            }],
            true,
        )
        .await
        .unwrap();
        assert_eq!(student_results_for(&pool, &id).await.unwrap().len(), 1);

        sqlx::query("DELETE FROM submissions WHERE id = ?1")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(student_results_for(&pool, &id).await.unwrap().is_empty());
    }

    #[test]
    fn references_use_the_app_result_or_its_average() {
        use crate::practices::{Determinations, PracticeDefinition};
        let reference = |result_id: &str, group: Option<&str>, n: Option<i64>, value, u, k| {
            crate::db::Reference {
                id: result_id.into(),
                result_id: result_id.into(),
                group_id: group.map(Into::into),
                subgroup_number: n,
                value,
                u_expanded: u,
                k,
            }
        };
        let refs: HashMap<String, crate::db::Reference> = [
            reference("rg", Some("g"), Some(1), 10.0, Some(0.2), 2.0),
            reference("rh", None, None, 4.0, None, 2.0),
            reference("rz", Some("g"), None, 0.0, None, 2.0),
        ]
        .into_iter()
        .map(|r| (r.result_id.clone(), r))
        .collect();
        let result =
            |id: &str, symbol: &str, formula: &str, tails: &str| crate::db::PracticeResult {
                id: id.into(),
                symbol: symbol.into(),
                formula: formula.into(),
                has_uncertainty: true,
                tails: tails.into(),
                ..Default::default()
            };
        let t = crate::db::PracticeQuantity {
            symbol: "T".into(),
            per_determination: true,
            ..Default::default()
        };
        let mut definition = PracticeDefinition {
            quantities: vec![t],
            results: vec![
                result("rg", "g", "2*T", "dos"),
                result("rh", "h", "3", "mayor"),
                result("rz", "z", "1", "dos"),
            ],
            determinations: Some(Determinations {
                count: 2,
                label: "Medida".into(),
                average: true,
                display: Default::default(),
            }),
            ..Default::default()
        };
        let analysis = serde_json::json!({
            "k": 2.0,
            "derived": [
                { "symbol": "g", "value": 1.0, "u": 1.0, "u_expanded": 2.0, "has_uncertainty": true, "nu": null },
                { "symbol": "h", "value": 4.3, "u": 0.1, "u_expanded": 0.3, "has_uncertainty": true, "nu": null },
                { "symbol": "g_medio", "value": 10.3, "u": 0.1, "u_expanded": 0.25, "has_uncertainty": true, "nu": null },
                { "symbol": "z", "value": 0.5, "u": 0.1, "u_expanded": 0.2, "has_uncertainty": false }
            ]
        });
        let student = |symbol: &str, value, u| StudentResult {
            symbol: symbol.into(),
            value,
            u_expanded: u,
        };
        let students = [
            student("g", 1.0, None),
            student("g_medio", 9.5, Some(0.5)),
            student("z", 1.0, None),
        ];
        let out = references_for(&definition, &analysis, &students, &refs);
        let g = &out["g"];
        assert_eq!((g.level, g.value, g.k), ("subgrupo", 10.0, 2.0));
        assert!(g.averaged && !out["h"].averaged && g.has_uncertainty);
        let app = g.app.as_ref().unwrap();
        assert_eq!((app.value, app.u_expanded), (10.3, Some(0.25)));
        assert!((app.deviation_pct.unwrap() - 3.0).abs() < 1e-9);
        let c = app.compatibility.as_ref().unwrap();
        assert!((c.statistic - 0.3 / 0.02_f64.sqrt()).abs() < 1e-9 && !c.compatible);
        let s = g.student.as_ref().unwrap();
        assert!((s.deviation_pct.unwrap() + 5.0).abs() < 1e-9);
        let u_student: f64 = 0.5 / 2.5;
        let c = s.compatibility.as_ref().unwrap();
        assert!((c.statistic + 0.5 / u_student.hypot(0.1)).abs() < 1e-9);

        let h = &out["h"];
        assert_eq!((h.level, h.u_expanded), ("curso", None));
        assert!(h.student.is_none());
        let c = h.app.as_ref().unwrap().compatibility.as_ref().unwrap();
        assert!((c.statistic - 3.0).abs() < 1e-9 && c.tails == "mayor" && !c.compatible);

        let z = &out["z"];
        assert_eq!(z.level, "grupo");
        let app = z.app.as_ref().unwrap();
        assert!(app.deviation_pct.is_none() && app.compatibility.is_none());
        assert_eq!((app.u_expanded, app.has_uncertainty), (None, false));
        assert!(z.student.as_ref().unwrap().compatibility.is_none());

        definition.determinations.as_mut().unwrap().average = false;
        let out = references_for(&definition, &analysis, &students, &refs);
        assert!(out["g"].app.is_none() && out["g"].student.is_none() && !out["g"].averaged);
        assert_eq!(out["g"].value, 10.0);
        assert!(out["h"].app.is_some());
    }

    #[test]
    fn references_without_a_known_uncertainty_have_no_verdict() {
        use crate::practices::{PracticeDefinition, PracticePart, PracticeSection};
        let refs: HashMap<String, crate::db::Reference> = ["rw", "rh", "re", "rm"]
            .into_iter()
            .map(|id| {
                let r = crate::db::Reference {
                    id: id.into(),
                    result_id: id.into(),
                    group_id: None,
                    subgroup_number: None,
                    value: 4.0,
                    u_expanded: Some(0.2),
                    k: 2.0,
                };
                (id.to_string(), r)
            })
            .collect();
        let result = |id: &str, symbol: &str, has_uncertainty| crate::db::PracticeResult {
            id: id.into(),
            symbol: symbol.into(),
            formula: "1".into(),
            has_uncertainty,
            ..Default::default()
        };
        let definition = PracticeDefinition {
            results: vec![
                result("rw", "w", true),
                result("rh", "h", true),
                result("re", "e", false),
                result("rm", "m", true),
            ],
            parts: vec![PracticePart {
                id: "p1".into(),
                ..Default::default()
            }],
            sections: vec![PracticeSection {
                part_id: Some("p1".into()),
                results: vec!["m".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let analysis = serde_json::json!({
            "k": 2.0,
            "derived": [
                { "symbol": "w", "value": 4.4, "u": null, "u_expanded": null, "has_uncertainty": true },
                { "symbol": "h", "value": 4.3, "u": 0.1, "u_expanded": 0.2, "has_uncertainty": true, "nu": null },
                { "symbol": "e", "value": 4.0, "u": 0.0, "u_expanded": 0.0, "has_uncertainty": false }
            ],
            "parts": [{ "part_id": "p1", "analysis": { "k": 3.0, "derived": [
                { "symbol": "m", "value": null, "u": 0.1, "u_expanded": 0.5, "has_uncertainty": true, "nu": 3.0 }
            ] } }]
        });
        let student = |symbol: &str, value, u| StudentResult {
            symbol: symbol.into(),
            value,
            u_expanded: u,
        };
        let students = [
            student("h", 4.3, None),
            student("e", 4.3, None),
            student("m", 4.3, Some(0.6)),
        ];
        let out = references_for(&definition, &analysis, &students, &refs);
        let w = out["w"].app.as_ref().unwrap();
        assert!((w.deviation_pct.unwrap() - 10.0).abs() < 1e-9 && w.compatibility.is_none());
        let h = out["h"].student.as_ref().unwrap();
        assert!((h.deviation_pct.unwrap() - 7.5).abs() < 1e-9 && h.compatibility.is_none());
        assert!(out["h"].app.as_ref().unwrap().compatibility.is_some());
        assert!(out["h"].app.as_ref().unwrap().has_uncertainty);
        let e = out["e"].student.as_ref().unwrap().compatibility.as_ref();
        assert!((e.unwrap().statistic - 3.0).abs() < 1e-9);
        assert!(out["m"].app.is_none());
        let m = out["m"].student.as_ref().unwrap().compatibility.as_ref();
        assert!((m.unwrap().statistic - 0.3 / 0.2_f64.hypot(0.1)).abs() < 1e-9);
        assert!(m.unwrap().nu.is_infinite());
    }

    #[test]
    fn references_use_the_part_of_the_result_and_its_nu() {
        use crate::practices::{PracticeDefinition, PracticePart, PracticeSection};
        let refs: HashMap<String, crate::db::Reference> = ["rr"]
            .into_iter()
            .map(|id| {
                let r = crate::db::Reference {
                    id: id.into(),
                    result_id: id.into(),
                    group_id: None,
                    subgroup_number: None,
                    value: 4.0,
                    u_expanded: None,
                    k: 2.0,
                };
                (id.to_string(), r)
            })
            .collect();
        let part = |id: &str| PracticePart {
            id: id.into(),
            ..Default::default()
        };
        let definition = PracticeDefinition {
            results: vec![crate::db::PracticeResult {
                id: "rr".into(),
                symbol: "r".into(),
                formula: "1".into(),
                has_uncertainty: true,
                ..Default::default()
            }],
            parts: vec![part("p1"), part("p2")],
            sections: vec![PracticeSection {
                part_id: Some("p2".into()),
                results: vec!["r".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let analysis = serde_json::json!({
            "k": 2.0,
            "derived": [],
            "parts": [
                { "part_id": "p1", "analysis": { "k": 2.0, "derived": [
                    { "symbol": "r", "value": 9.0, "u": 0.1, "u_expanded": 0.2, "has_uncertainty": true, "nu": null }
                ] } },
                { "part_id": "p2", "analysis": { "k": 2.776, "derived": [
                    { "symbol": "r", "value": 4.25, "u": 0.1, "u_expanded": 0.2776, "has_uncertainty": true, "nu": 4.0 }
                ] } }
            ]
        });
        let students = [StudentResult {
            symbol: "r".into(),
            value: 4.25,
            u_expanded: Some(0.2776),
        }];
        let out = references_for(&definition, &analysis, &students, &refs);
        let app = out["r"].app.as_ref().unwrap();
        assert_eq!((app.value, app.u_expanded), (4.25, Some(0.2776)));
        let app = app.compatibility.as_ref().unwrap();
        let student = out["r"].student.as_ref().unwrap();
        let student = student.compatibility.as_ref().unwrap();
        assert!((app.statistic - 2.5).abs() < 1e-9 && app.compatible && app.nu == 4.0);
        assert_eq!(student, app);
    }

    #[test]
    fn student_references_without_an_app_factor_in_t_mode_have_no_verdict() {
        use crate::practices::{Expansion, PracticeDefinition};
        let refs: HashMap<String, crate::db::Reference> = [(
            "rr".to_string(),
            crate::db::Reference {
                id: "rr".into(),
                result_id: "rr".into(),
                group_id: None,
                subgroup_number: None,
                value: 4.0,
                u_expanded: Some(0.2),
                k: 2.0,
            },
        )]
        .into_iter()
        .collect();
        let mut definition = PracticeDefinition {
            results: vec![crate::db::PracticeResult {
                id: "rr".into(),
                symbol: "r".into(),
                formula: "1".into(),
                has_uncertainty: true,
                ..Default::default()
            }],
            expansion: Some(Expansion {
                mode: "t".into(),
                k: None,
                confidence: Some(95.0),
            }),
            ..Default::default()
        };
        let students = [StudentResult {
            symbol: "r".into(),
            value: 4.4,
            u_expanded: Some(0.2),
        }];
        let analysis = serde_json::json!({ "k": 2.0, "confidence": 95.0, "derived": [] });
        let out = references_for(&definition, &analysis, &students, &refs);
        let student = out["r"].student.as_ref().unwrap();
        assert!((student.deviation_pct.unwrap() - 10.0).abs() < 1e-9);
        assert!(student.compatibility.is_none());
        definition.expansion = None;
        let analysis = serde_json::json!({ "k": 2.0, "derived": [] });
        let out = references_for(&definition, &analysis, &students, &refs);
        assert!(out["r"].student.as_ref().unwrap().compatibility.is_some());
    }

    #[test]
    fn shared_references_use_only_the_shared_section() {
        use crate::practices::{PracticeDefinition, PracticePart};
        let refs: HashMap<String, crate::db::Reference> = ["rs", "rt"]
            .into_iter()
            .map(|id| {
                let r = crate::db::Reference {
                    id: id.into(),
                    result_id: id.into(),
                    group_id: None,
                    subgroup_number: None,
                    value: 4.0,
                    u_expanded: None,
                    k: 2.0,
                };
                (id.to_string(), r)
            })
            .collect();
        let result = |id: &str, symbol: &str| crate::db::PracticeResult {
            id: id.into(),
            symbol: symbol.into(),
            formula: "1".into(),
            has_uncertainty: true,
            ..Default::default()
        };
        let part = |id: &str| PracticePart {
            id: id.into(),
            ..Default::default()
        };
        let definition = PracticeDefinition {
            results: vec![result("rs", "s"), result("rt", "t")],
            parts: vec![part("p1"), part("p2")],
            ..Default::default()
        };
        assert_eq!(definition.result_part("s"), None);
        let derived = |symbol: &str, value: f64, k: f64| serde_json::json!({ "symbol": symbol, "value": value, "u": 0.1, "u_expanded": 0.1 * k, "has_uncertainty": true, "nu": null });
        let analysis = serde_json::json!({
            "k": 2.5,
            "derived": [derived("s", 4.2, 2.5)],
            "parts": [
                { "part_id": "p1", "analysis": { "k": 2.0, "derived": [derived("s", 9.0, 2.0), derived("t", 9.0, 2.0)] } },
                { "part_id": "p2", "analysis": { "k": 3.0, "derived": [derived("s", 8.0, 3.0), derived("t", 8.0, 3.0)] } }
            ]
        });
        let students = [StudentResult {
            symbol: "t".into(),
            value: 4.5,
            u_expanded: Some(0.5),
        }];
        let out = references_for(&definition, &analysis, &students, &refs);
        let s = out["s"].app.as_ref().unwrap();
        assert_eq!((s.value, s.u_expanded), (4.2, Some(0.1 * 2.5)));
        assert!(out["t"].app.is_none());
        let t = out["t"].student.as_ref().unwrap().compatibility.as_ref();
        assert!((t.unwrap().statistic - 2.5).abs() < 1e-9);
    }

    #[test]
    fn a_result_of_a_part_uses_only_its_part() {
        use crate::practices::{Expansion, PracticeDefinition, PracticePart, PracticeSection};
        let refs: HashMap<String, crate::db::Reference> = [(
            "rr".to_string(),
            crate::db::Reference {
                id: "rr".into(),
                result_id: "rr".into(),
                group_id: None,
                subgroup_number: None,
                value: 4.0,
                u_expanded: None,
                k: 2.0,
            },
        )]
        .into_iter()
        .collect();
        let part = |id: &str, k: f64| PracticePart {
            id: id.into(),
            expansion: Some(Expansion {
                mode: "k".into(),
                k: Some(k),
                confidence: None,
            }),
            ..Default::default()
        };
        let definition = PracticeDefinition {
            results: vec![crate::db::PracticeResult {
                id: "rr".into(),
                symbol: "r".into(),
                formula: "1".into(),
                has_uncertainty: true,
                ..Default::default()
            }],
            parts: vec![part("p1", 2.0), part("p2", 4.0)],
            sections: vec![PracticeSection {
                part_id: Some("p2".into()),
                results: vec!["r".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let r = serde_json::json!({ "symbol": "r", "value": 4.0, "u": 0.1, "u_expanded": 0.2, "has_uncertainty": true, "nu": null });
        let students = [StudentResult {
            symbol: "r".into(),
            value: 4.5,
            u_expanded: Some(0.6),
        }];
        let statistic = |analysis: serde_json::Value| {
            let out = references_for(&definition, &analysis, &students, &refs);
            assert!(out["r"].app.is_none());
            out["r"]
                .student
                .as_ref()
                .unwrap()
                .compatibility
                .as_ref()
                .unwrap()
                .statistic
        };
        let computed_elsewhere = statistic(serde_json::json!({
            "k": 2.0,
            "derived": [r],
            "parts": [
                { "part_id": "p1", "analysis": { "k": 2.0, "derived": [r] } },
                { "part_id": "p2", "analysis": { "k": 3.0, "derived": [] } }
            ]
        }));
        assert!((computed_elsewhere - 2.5).abs() < 1e-9);
        let part_missing = statistic(serde_json::json!({
            "k": 2.0,
            "derived": [r],
            "parts": [{ "part_id": "p1", "analysis": { "k": 2.0, "derived": [r] } }]
        }));
        assert!((part_missing - 0.5 / 0.15).abs() < 1e-9);
    }
}
