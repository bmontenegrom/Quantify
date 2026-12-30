use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::db::Practice;
use crate::users::{AuthUser, Role};

macro_rules! course_staff_sql {
    ($course:literal, $user:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM users role_u WHERE role_u.id = ",
            $user,
            " AND (role_u.role = 'admin' OR (role_u.role = 'docente' \
             AND NOT EXISTS (SELECT 1 FROM course_members role_cm \
             WHERE role_cm.user_id = role_u.id AND role_cm.course_id = ",
            $course,
            ") AND (EXISTS (SELECT 1 FROM course_staff role_cs \
             WHERE role_cs.user_id = role_u.id AND role_cs.course_id = ",
            $course,
            ") OR EXISTS (SELECT 1 FROM institute_staff role_is \
             JOIN courses role_c ON role_c.institute_id = role_is.institute_id \
             WHERE role_is.user_id = role_u.id AND role_is.manager = 1 AND role_c.id = ",
            $course,
            ")))))"
        )
    };
}
pub(crate) use course_staff_sql;

macro_rules! course_student_sql {
    ($course:literal, $user:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM users role_su WHERE role_su.id = ",
            $user,
            " AND role_su.role <> 'admin' AND (role_su.role <> 'docente' \
             OR EXISTS (SELECT 1 FROM course_members role_sm \
             WHERE role_sm.user_id = role_su.id AND role_sm.course_id = ",
            $course,
            ")))"
        )
    };
}
pub(crate) use course_student_sql;

mod attendance;
mod duplicate;
mod export;
mod group;
mod import;
mod institute;
mod references;
mod schedule;
mod subgroup;

pub use attendance::*;
pub use duplicate::*;
pub use export::*;
pub use group::*;
pub use import::*;
pub use institute::*;
pub use references::*;
pub use schedule::*;
pub use subgroup::*;

#[derive(Debug, Serialize, FromRow)]
pub struct Course {
    pub id: String,
    pub name: String,
    pub term: String,
    pub active: bool,
    pub submission_edit_hours: f64,
    pub acceptance_window_hours: f64,
    pub institute_id: Option<String>,
    pub u_sig_figs: String,
    pub notation: String,
    pub results_published: bool,
}

#[derive(Debug, Serialize)]
pub struct CourseSummary {
    pub id: String,
    pub name: String,
    pub term: String,
    pub active: bool,
    pub submission_edit_hours: f64,
    pub acceptance_window_hours: f64,
    pub institute_id: Option<String>,
    pub u_sig_figs: String,
    pub notation: String,
    pub results_published: bool,
    pub members: Vec<AuthUser>,
    pub staff: Vec<StaffMember>,
    pub can_manage: bool,
    pub groups: Vec<GroupSummary>,
    pub practices: Vec<Practice>,
    pub practice_weeks: std::collections::HashMap<String, chrono::NaiveDate>,
    pub subgroup_assignments: Vec<PracticeSubgroupAssignment>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct StaffMember {
    pub id: String,
    pub email: Option<String>,
    pub display_name: String,
    pub manager: bool,
}

#[derive(Debug, Serialize)]
pub struct AcademicContext {
    pub can_manage: bool,
    pub institutes: Vec<InstituteSummary>,
    pub courses: Vec<CourseSummary>,
    pub practices: Vec<Practice>,
    pub students: Vec<AuthUser>,
    pub users: Vec<AuthUser>,
    pub teachers: Vec<AuthUser>,
}

#[derive(Debug, Deserialize)]
pub struct CreateCourse {
    pub name: String,
    pub term: String,
    #[serde(default)]
    pub institute_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCourse {
    pub name: String,
    pub term: String,
    #[serde(default)]
    pub submission_edit_hours: Option<f64>,
    #[serde(default)]
    pub active: Option<bool>,
    #[serde(default)]
    pub u_sig_figs: Option<String>,
    #[serde(default)]
    pub notation: Option<String>,
    #[serde(default)]
    pub results_published: Option<bool>,
}

pub const U_SIG_FIGS: [&str; 3] = ["auto", "1", "2"];
pub const NOTATIONS: [&str; 3] = ["auto", "decimal", "cientifica"];

#[derive(Debug, Deserialize)]
pub struct SetCoursePractice {
    pub practice_id: String,
}

pub async fn academic_context(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<AcademicContext> {
    let courses = match user.role {
        Role::Admin => all_course_summaries(pool).await?,
        Role::Docente => staff_course_summaries(pool, &user.id).await?,
        Role::Estudiante => student_course_summaries(pool, &user.id).await?,
    };

    let mut courses = courses;
    for course in &mut courses {
        course.can_manage = is_course_manager(pool, user, &course.id).await?;
    }
    let can_manage = crate::users::manages_any_course(pool, user).await?;

    Ok(AcademicContext {
        can_manage,
        institutes: institute_summaries(pool, user).await?,
        courses,
        practices: crate::db::practices_for_user(pool, user).await?,
        students: if user.role == Role::Admin {
            crate::users::students(pool).await?
        } else if can_manage {
            let mut students = crate::users::students(pool).await?;
            students.iter_mut().for_each(|s| s.document = None);
            students
        } else if user.role.is_staff() {
            crate::users::students_for_staff(pool, user, false).await?
        } else {
            Vec::new()
        },
        users: if user.role == crate::users::Role::Admin {
            crate::users::users(pool).await?
        } else if can_manage {
            crate::users::students_for_staff(pool, user, true).await?
        } else {
            Vec::new()
        },
        teachers: crate::users::assignable_teachers(pool, user).await?,
    })
}

pub async fn create_course(pool: &SqlitePool, input: CreateCourse) -> anyhow::Result<Course> {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        r#"
        INSERT INTO courses (id, name, term, active, created_at, institute_id)
        VALUES (?1, ?2, ?3, 1, ?4,
            COALESCE(?5, (SELECT id FROM institutes ORDER BY created_at, id LIMIT 1)))
        "#,
    )
    .bind(&id)
    .bind(input.name.trim())
    .bind(input.term.trim())
    .bind(Utc::now())
    .bind(&input.institute_id)
    .execute(pool)
    .await?;

    course_by_id(pool, &id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("el curso no existe"))
}

pub async fn course_by_id<'e>(
    executor: impl sqlx::SqliteExecutor<'e>,
    id: &str,
) -> anyhow::Result<Option<Course>> {
    Ok(sqlx::query_as::<_, Course>(
        "SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id, u_sig_figs, notation, results_published FROM courses WHERE id = ?1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await?)
}

pub async fn update_course(
    pool: &SqlitePool,
    course_id: &str,
    input: UpdateCourse,
) -> anyhow::Result<Option<Course>> {
    let edit_hours = input.submission_edit_hours.map(|h| h.clamp(0.0, 72.0));
    let result = sqlx::query(
        r#"
        UPDATE courses
        SET name = ?2,
            term = ?3,
            submission_edit_hours = COALESCE(?4, submission_edit_hours),
            active = COALESCE(?5, active),
            u_sig_figs = COALESCE(?6, u_sig_figs),
            notation = COALESCE(?7, notation),
            results_published = COALESCE(?8, results_published)
        WHERE id = ?1
        "#,
    )
    .bind(course_id)
    .bind(input.name.trim())
    .bind(input.term.trim())
    .bind(edit_hours)
    .bind(input.active)
    .bind(&input.u_sig_figs)
    .bind(&input.notation)
    .bind(input.results_published)
    .execute(pool)
    .await?;

    if result.rows_affected() == 0 {
        return Ok(None);
    }

    course_by_id(pool, course_id).await
}

pub async fn add_course_member(
    pool: &SqlitePool,
    course_id: &str,
    input: EnrollCourseMember,
) -> anyhow::Result<Option<()>> {
    let user = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM users WHERE id = ?1 AND role = 'estudiante'",
    )
    .bind(input.user_id)
    .fetch_optional(pool)
    .await?;

    let Some((user_id,)) = user else {
        return Ok(None);
    };

    enroll_course_member(pool, course_id, &user_id).await?;
    Ok(Some(()))
}

pub(crate) const ARCHIVED_COURSE: &str = "El curso está archivado: reactivalo para hacer cambios.";

pub(crate) async fn course_archived(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
) -> anyhow::Result<bool> {
    let active: Option<bool> = sqlx::query_scalar("SELECT active FROM courses WHERE id = ?1")
        .bind(course_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(active == Some(false))
}

pub(crate) async fn ensure_course_open(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
) -> anyhow::Result<()> {
    if course_archived(conn, course_id).await? {
        anyhow::bail!(ARCHIVED_COURSE);
    }
    Ok(())
}

pub(crate) const ARCHIVED_COURSE_STUDENT: &str =
    "El curso está archivado: ya no se pueden hacer cambios.";

async fn group_course_archived(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
) -> anyhow::Result<bool> {
    let active: Option<bool> = sqlx::query_scalar(
        "SELECT c.active FROM lab_groups g JOIN courses c ON c.id = g.course_id WHERE g.id = ?1",
    )
    .bind(group_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(active == Some(false))
}

pub(crate) async fn ensure_group_course_open(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
) -> anyhow::Result<()> {
    if group_course_archived(conn, group_id).await? {
        anyhow::bail!(ARCHIVED_COURSE);
    }
    Ok(())
}

pub(crate) async fn ensure_group_open_for_student(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
) -> anyhow::Result<()> {
    if group_course_archived(conn, group_id).await? {
        anyhow::bail!(ARCHIVED_COURSE_STUDENT);
    }
    Ok(())
}

pub async fn enable_course_practice(
    pool: &SqlitePool,
    course_id: &str,
    input: SetCoursePractice,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_course_open(&mut tx, course_id).await?;
    let published: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM practices WHERE id = ?1 AND status = 'publicada'")
            .bind(&input.practice_id)
            .fetch_optional(&mut *tx)
            .await?;
    if published.is_none() {
        return Ok(false);
    }
    sqlx::query(
        r#"
        INSERT INTO course_practices (course_id, practice_id, created_at)
        VALUES (?1, ?2, ?3)
        ON CONFLICT(course_id, practice_id) DO UPDATE SET enabled = TRUE
        "#,
    )
    .bind(course_id)
    .bind(input.practice_id)
    .bind(Utc::now())
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn disable_course_practice(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    ensure_course_open(&mut tx, course_id).await?;
    let result = sqlx::query(
        "UPDATE course_practices SET enabled = FALSE \
         WHERE course_id = ?1 AND practice_id = ?2 AND enabled = TRUE",
    )
    .bind(course_id)
    .bind(practice_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(result.rows_affected() > 0)
}

pub async fn user_sees_course(
    pool: &SqlitePool,
    user: &AuthUser,
    course_id: &str,
) -> anyhow::Result<bool> {
    Ok(is_course_staff(pool, user, course_id).await?
        || is_course_member(pool, course_id, &user.id).await?)
}

pub async fn is_course_member(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2)",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?)
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmitAccess {
    Allowed,
    Denied,
    Late(chrono::NaiveDate),
}

pub async fn submit_access(
    pool: &SqlitePool,
    user: &AuthUser,
    course_id: &str,
    group_id: &str,
    practice_id: &str,
    now: chrono::DateTime<Utc>,
) -> anyhow::Result<SubmitAccess> {
    let allowed = submit_allowed(pool, user, course_id, group_id, practice_id).await?;
    if !allowed {
        return Ok(SubmitAccess::Denied);
    }
    Ok(
        match late_in(
            &mut *pool.acquire().await?,
            Some(&user.id),
            group_id,
            practice_id,
            now,
        )
        .await?
        {
            Some(due) => SubmitAccess::Late(due),
            None => SubmitAccess::Allowed,
        },
    )
}

async fn submit_allowed(
    pool: &SqlitePool,
    user: &AuthUser,
    course_id: &str,
    group_id: &str,
    practice_id: &str,
) -> anyhow::Result<bool> {
    if is_course_staff(pool, user, course_id).await? {
        let offered: Option<(i64,)> = sqlx::query_as(
            r#"
            SELECT 1
            FROM lab_groups g
            JOIN courses c ON c.id = g.course_id AND c.active = 1
            JOIN course_practices cp ON cp.course_id = g.course_id
            WHERE g.id = ?1 AND g.course_id = ?2 AND cp.practice_id = ?3 AND cp.enabled = TRUE
            "#,
        )
        .bind(group_id)
        .bind(course_id)
        .bind(practice_id)
        .fetch_optional(pool)
        .await?;
        return Ok(offered.is_some());
    }

    let allowed: Option<(i64,)> = sqlx::query_as(
        r#"
        SELECT 1
        FROM course_members cm
        JOIN courses c ON c.id = cm.course_id AND c.active = 1
        JOIN lab_groups g ON g.course_id = cm.course_id
        JOIN course_practices cp ON cp.course_id = g.course_id
        JOIN practices p ON p.id = cp.practice_id AND p.status = 'publicada'
        JOIN group_members gm ON gm.group_id = g.id
        WHERE cm.user_id = ?1
          AND g.id = ?2
          AND g.course_id = ?3
          AND gm.user_id = ?1
          AND cp.practice_id = ?4
          AND cp.enabled = TRUE
        "#,
    )
    .bind(&user.id)
    .bind(group_id)
    .bind(course_id)
    .bind(practice_id)
    .fetch_optional(pool)
    .await?;

    Ok(allowed.is_some())
}

pub async fn is_course_staff(
    pool: &SqlitePool,
    user: &AuthUser,
    course_id: &str,
) -> anyhow::Result<bool> {
    Ok(
        sqlx::query_scalar(concat!("SELECT ", course_staff_sql!("?1", "?2")))
            .bind(course_id)
            .bind(&user.id)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn manages_course_institute(
    conn: &mut SqliteConnection,
    user: &AuthUser,
    course_id: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM courses c WHERE c.id = ?1 AND (?3 = 'admin' \
         OR EXISTS (SELECT 1 FROM institute_staff s WHERE s.institute_id = c.institute_id \
         AND s.user_id = ?2 AND s.manager = 1)) AND ",
        course_staff_sql!("c.id", "?2"),
        ")"
    ))
    .bind(course_id)
    .bind(&user.id)
    .bind(user.role)
    .fetch_one(&mut *conn)
    .await?)
}

pub async fn is_course_manager(
    pool: &SqlitePool,
    user: &AuthUser,
    course_id: &str,
) -> anyhow::Result<bool> {
    if user.role == Role::Admin {
        return Ok(true);
    }
    Ok(is_course_staff(pool, user, course_id).await?
        && (staff_manager_flag(pool, course_id, &user.id).await? == Some(true)
            || manages_course_institute(&mut *pool.acquire().await?, user, course_id).await?))
}

async fn course_id_of(
    pool: &SqlitePool,
    sql: &'static str,
    id: &str,
) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(sql).bind(id).fetch_optional(pool).await?;
    Ok(row.and_then(|(course,)| course))
}

pub async fn course_exists(pool: &SqlitePool, course_id: &str) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM courses WHERE id = ?1")
        .bind(course_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.is_some())
}

pub async fn course_of_group(pool: &SqlitePool, group_id: &str) -> anyhow::Result<Option<String>> {
    course_id_of(
        pool,
        "SELECT course_id FROM lab_groups WHERE id = ?1",
        group_id,
    )
    .await
}

pub async fn course_of_submission(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Option<String>> {
    Ok(submission_course_row(pool, submission_id).await?.flatten())
}

pub async fn submission_course_row(
    pool: &SqlitePool,
    submission_id: &str,
) -> anyhow::Result<Option<Option<String>>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT COALESCE(s.course_id, g.course_id) FROM submissions s \
         LEFT JOIN lab_groups g ON g.id = s.group_id WHERE s.id = ?1",
    )
    .bind(submission_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(course,)| course))
}

pub async fn course_of_instrument(
    pool: &SqlitePool,
    instrument_id: &str,
) -> anyhow::Result<Option<String>> {
    course_id_of(
        pool,
        "SELECT course_id FROM instruments WHERE id = ?1",
        instrument_id,
    )
    .await
}

pub async fn course_of_grade_component(
    pool: &SqlitePool,
    component_id: &str,
) -> anyhow::Result<Option<String>> {
    course_id_of(
        pool,
        "SELECT cat.course_id FROM grade_components gc \
         JOIN grade_categories cat ON cat.id = gc.category_id WHERE gc.id = ?1",
        component_id,
    )
    .await
}

pub async fn course_of_grade_category(
    pool: &SqlitePool,
    category_id: &str,
) -> anyhow::Result<Option<String>> {
    course_id_of(
        pool,
        "SELECT course_id FROM grade_categories WHERE id = ?1",
        category_id,
    )
    .await
}

pub async fn staff_manager_flag(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<Option<bool>> {
    let row: Option<(bool,)> =
        sqlx::query_as("SELECT manager FROM course_staff WHERE course_id = ?1 AND user_id = ?2")
            .bind(course_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(manager,)| manager))
}

pub async fn add_course_staff(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    manager: bool,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        INSERT INTO course_staff (course_id, user_id, manager, created_at)
        SELECT ?1, id, ?3, ?4 FROM users WHERE id = ?2 AND role = 'docente'
          AND EXISTS (
            SELECT 1 FROM institute_staff s JOIN courses c ON c.institute_id = s.institute_id
            WHERE c.id = ?1 AND s.user_id = ?2
          )
          AND NOT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2)
        ON CONFLICT(course_id, user_id) DO UPDATE SET manager = excluded.manager
        "#,
    )
    .bind(course_id)
    .bind(user_id)
    .bind(manager)
    .bind(Utc::now())
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn add_plain_course_staff(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        r#"
        INSERT INTO course_staff (course_id, user_id, manager, created_at)
        SELECT ?1, id, 0, ?3 FROM users WHERE id = ?2 AND role = 'docente'
          AND EXISTS (
            SELECT 1 FROM institute_staff s JOIN courses c ON c.institute_id = s.institute_id
            WHERE c.id = ?1 AND s.user_id = ?2
          )
          AND NOT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2)
        ON CONFLICT(course_id, user_id) DO UPDATE SET manager = manager
        "#,
    )
    .bind(course_id)
    .bind(user_id)
    .bind(Utc::now())
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn remove_course_staff(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    only_plain: bool,
) -> anyhow::Result<bool> {
    let result = sqlx::query(
        "DELETE FROM course_staff WHERE course_id = ?1 AND user_id = ?2 AND (?3 = 0 OR manager = 0)",
    )
    .bind(course_id)
    .bind(user_id)
    .bind(only_plain)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

async fn staff_course_summaries(
    pool: &SqlitePool,
    user_id: &str,
) -> anyhow::Result<Vec<CourseSummary>> {
    let courses = sqlx::query_as::<_, Course>(concat!(
        r#"
        SELECT c.id, c.name, c.term, c.active, c.submission_edit_hours, c.acceptance_window_hours, c.institute_id, c.u_sig_figs, c.notation, c.results_published
        FROM courses c
        WHERE "#,
        course_staff_sql!("c.id", "?1"),
        " ORDER BY c.term DESC, c.name"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    course_summaries(pool, courses).await
}

async fn staff_for_course(pool: &SqlitePool, course_id: &str) -> anyhow::Result<Vec<StaffMember>> {
    Ok(sqlx::query_as::<_, StaffMember>(concat!(
        r#"
        SELECT u.id, u.email, u.display_name, cs.manager
        FROM users u
        JOIN course_staff cs ON cs.user_id = u.id
        WHERE cs.course_id = ?1 AND "#,
        course_staff_sql!("?1", "u.id"),
        " ORDER BY u.display_name"
    ))
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

async fn all_course_summaries(pool: &SqlitePool) -> anyhow::Result<Vec<CourseSummary>> {
    let courses = sqlx::query_as::<_, Course>(
        "SELECT id, name, term, active, submission_edit_hours, acceptance_window_hours, institute_id, u_sig_figs, notation, results_published FROM courses ORDER BY term DESC, name",
    )
    .fetch_all(pool)
    .await?;
    course_summaries(pool, courses).await
}

async fn student_course_summaries(
    pool: &SqlitePool,
    user_id: &str,
) -> anyhow::Result<Vec<CourseSummary>> {
    let courses = sqlx::query_as::<_, Course>(
        r#"
        SELECT DISTINCT c.id, c.name, c.term, c.active, c.submission_edit_hours, c.acceptance_window_hours, c.institute_id, c.u_sig_figs, c.notation, c.results_published
        FROM courses c
        JOIN course_members cm ON cm.course_id = c.id
        WHERE cm.user_id = ?1 AND c.active = 1
        ORDER BY c.term DESC, c.name
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    let assigned_groups: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT s.group_id FROM submissions s \
         JOIN report_members rm ON rm.submission_id = s.id \
         WHERE rm.user_id = ?1 AND rm.status <> 'expired' AND s.group_id IS NOT NULL \
         UNION SELECT group_id FROM practice_subgroup_assignments WHERE user_id = ?1",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    let mut summaries = course_summaries(pool, courses).await?;
    summaries.iter_mut().for_each(|summary| {
        hide_unpublished(summary);
        summary.staff.clear();
        summary.groups.retain(|group| {
            group.members.iter().any(|m| m.id == user_id) || assigned_groups.contains(&group.id)
        });
        for group in &mut summary.groups {
            group.member_subgroups.retain(|id, _| id == user_id);
        }
        let published: Vec<String> = summary.practices.iter().map(|p| p.id.clone()).collect();
        summary
            .subgroup_assignments
            .retain(|a| a.user_id == user_id && published.contains(&a.practice_id));
    });
    Ok(summaries)
}

pub(crate) fn hide_unpublished(summary: &mut CourseSummary) {
    summary.practices.retain(|p| p.status == "publicada");
    let practices = &summary.practices;
    summary
        .practice_weeks
        .retain(|id, _| practices.iter().any(|p| &p.id == id));
    for group in &mut summary.groups {
        group
            .due_dates
            .retain(|id, _| practices.iter().any(|p| &p.id == id));
    }
}

async fn course_summaries(
    pool: &SqlitePool,
    courses: Vec<Course>,
) -> anyhow::Result<Vec<CourseSummary>> {
    let mut summaries = Vec::with_capacity(courses.len());
    for course in courses {
        let members = course_members_for_course(pool, &course.id).await?;
        let staff = staff_for_course(pool, &course.id).await?;
        let groups = groups_for_course(pool, &course.id).await?;
        let practices = practices_for_course(pool, &course.id).await?;
        let subgroup_assignments = subgroup_assignments_for_course(pool, &course.id).await?;
        let practice_weeks = sqlx::query_as(
            "SELECT cp.practice_id, cp.week_start FROM course_practices cp \
             JOIN practices p ON p.id = cp.practice_id AND p.status <> 'borrador' \
             WHERE cp.course_id = ?1 AND cp.enabled = TRUE AND cp.week_start IS NOT NULL",
        )
        .bind(&course.id)
        .fetch_all(pool)
        .await?
        .into_iter()
        .collect();
        summaries.push(CourseSummary {
            id: course.id,
            name: course.name,
            term: course.term,
            active: course.active,
            submission_edit_hours: course.submission_edit_hours,
            acceptance_window_hours: course.acceptance_window_hours,
            institute_id: course.institute_id,
            u_sig_figs: course.u_sig_figs,
            notation: course.notation,
            results_published: course.results_published,
            members,
            staff,
            can_manage: false,
            groups,
            practices,
            practice_weeks,
            subgroup_assignments,
        });
    }
    Ok(summaries)
}

async fn course_members_for_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<AuthUser>> {
    Ok(sqlx::query_as::<_, AuthUser>(
        r#"
        SELECT u.id, u.username, u.email, u.display_name, u.role
        FROM course_members cm
        JOIN users u ON u.id = cm.user_id
        WHERE cm.course_id = ?1 AND u.role <> 'admin'
        ORDER BY u.display_name
        "#,
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

pub async fn practices_for_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<Practice>> {
    Ok(sqlx::query_as::<_, Practice>(
        r#"
        SELECT p.id, p.name, p.description, p.analysis_kind, p.status, p.institute_id
        FROM course_practices cp
        JOIN practices p ON p.id = cp.practice_id
        WHERE cp.course_id = ?1 AND cp.enabled = TRUE AND p.status <> 'borrador'
        ORDER BY p.name
        "#,
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrate, seed_academic, seed_users};
    use crate::users::{create_user, AuthUser, CreateUser};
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

    #[tokio::test]
    async fn academic_context_differs_by_role() {
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let student = find_user(&pool, STUDENT).await;

        let teacher_ctx = academic_context(&pool, &teacher).await.unwrap();
        assert!(!teacher_ctx.courses.is_empty());
        assert!(!teacher_ctx.students.is_empty());
        assert_eq!(teacher_ctx.users.len(), 1);
        assert_eq!(teacher_ctx.users[0].role, Role::Estudiante);
        assert!(teacher_ctx.can_manage);
        assert!(teacher_ctx.courses.iter().all(|c| c.can_manage));
        assert_eq!(teacher_ctx.teachers.len(), 1);

        let admin = find_user(&pool, "admin@quantify.local").await;
        let admin_ctx = academic_context(&pool, &admin).await.unwrap();
        assert_eq!(admin_ctx.users.len(), 3);
        assert_eq!(admin_ctx.teachers.len(), 1);
        assert_eq!(admin_ctx.teachers[0].role, Role::Docente);
        assert!(student_ctx_has_no_teachers(&pool, &student).await);

        let student_ctx = academic_context(&pool, &student).await.unwrap();
        assert!(!student_ctx.courses.is_empty());
        assert!(student_ctx.students.is_empty());
        assert!(student_ctx.users.is_empty());
    }

    async fn student_ctx_has_no_teachers(pool: &SqlitePool, student: &AuthUser) -> bool {
        academic_context(pool, student)
            .await
            .unwrap()
            .teachers
            .is_empty()
    }

    #[tokio::test]
    async fn only_members_and_teachers_see_a_course() {
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let student = find_user(&pool, STUDENT).await;
        let enrolled = "fisica-experimental-i-2026";
        assert!(user_sees_course(&pool, &student, enrolled).await.unwrap());
        assert!(!user_sees_course(&pool, &student, "otro").await.unwrap());
        assert!(user_sees_course(&pool, &teacher, enrolled).await.unwrap());
        assert!(!user_sees_course(&pool, &teacher, "otro").await.unwrap());
        let admin = find_user(&pool, "admin@quantify.local").await;
        assert!(user_sees_course(&pool, &admin, "otro").await.unwrap());
    }

    #[tokio::test]
    async fn create_and_update_course() {
        let (pool, _dir) = pool().await;
        let course = create_course(
            &pool,
            CreateCourse {
                name: "Curso".into(),
                term: "2026".into(),
                institute_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(course.name, "Curso");

        let updated = update_course(
            &pool,
            &course.id,
            UpdateCourse {
                name: "Curso B".into(),
                term: "2027".into(),
                submission_edit_hours: Some(6.0),
                active: Some(false),
                u_sig_figs: None,
                notation: None,
                results_published: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(updated.name, "Curso B");
        assert_eq!(updated.term, "2027");
        assert_eq!(updated.submission_edit_hours, 6.0);
        assert!(!updated.active);

        assert!(update_course(
            &pool,
            "x",
            UpdateCourse {
                name: "n".into(),
                term: "t".into(),
                submission_edit_hours: None,
                active: None,
                u_sig_figs: None,
                notation: None,
                results_published: None,
            }
        )
        .await
        .unwrap()
        .is_none());
    }

    #[tokio::test]
    async fn create_group_clamps_and_normalizes() {
        let (pool, _dir) = pool().await;
        let course = create_course(
            &pool,
            CreateCourse {
                name: "C".into(),
                term: "2026".into(),
                institute_id: None,
            },
        )
        .await
        .unwrap();
        let group = create_group(
            &pool,
            &course.id,
            CreateGroup {
                name: "G".into(),
                subgroup_count: Some(999),
                group_type: Some("raro".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(group.subgroup_count, 24);
        assert_eq!(group.group_type, "regular");

        let recup = create_group(
            &pool,
            &course.id,
            CreateGroup {
                name: "GR".into(),
                subgroup_count: None,
                group_type: Some("recuperacion".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(recup.subgroup_count, 4);
        assert_eq!(recup.group_type, "recuperacion");
    }

    #[tokio::test]
    async fn update_group_changes_and_handles_missing() {
        let (pool, _dir) = seeded().await;
        let updated = update_group(
            &pool,
            GROUP,
            UpdateGroup {
                name: "Grupo Uno".into(),
                subgroup_count: 6,
                group_type: "regular".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(updated.name, "Grupo Uno");
        assert_eq!(updated.subgroup_count, 6);

        let student = find_user(&pool, STUDENT).await;
        set_practice_subgroup_assignment(
            &pool,
            GROUP,
            &student.id,
            SetPracticeSubgroup {
                practice_id: "p1-estadistica".into(),
                subgroup_number: 5,
            },
        )
        .await
        .unwrap()
        .unwrap();
        sqlx::query(
            "UPDATE group_members SET subgroup_number = 5 WHERE group_id = ?1 AND user_id = ?2",
        )
        .bind(GROUP)
        .bind(&student.id)
        .execute(&pool)
        .await
        .unwrap();
        let lowered = update_group(
            &pool,
            GROUP,
            UpdateGroup {
                name: "Grupo Uno".into(),
                subgroup_count: 4,
                group_type: "regular".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(lowered.subgroup_count, 4);
        let (left,): (i64,) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM group_members WHERE subgroup_number > 4) \
             + (SELECT COUNT(*) FROM practice_subgroup_assignments WHERE subgroup_number > 4)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(left, 0);

        assert!(update_group(
            &pool,
            "x",
            UpdateGroup {
                name: "n".into(),
                subgroup_count: 2,
                group_type: "regular".into(),
                ..Default::default()
            }
        )
        .await
        .unwrap()
        .is_none());
    }

    #[tokio::test]
    async fn structural_writes_recheck_the_archive_inside_the_transaction() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        let archived = |err: anyhow::Error| assert_eq!(err.to_string(), ARCHIVED_COURSE);
        let group = CreateGroup {
            name: "Nuevo".into(),
            subgroup_count: None,
            group_type: None,
            ..Default::default()
        };
        archived(create_group(&pool, COURSE, group).await.unwrap_err());
        let update = UpdateGroup {
            name: "Otro".into(),
            subgroup_count: 4,
            group_type: "regular".into(),
            ..Default::default()
        };
        archived(update_group(&pool, GROUP, update).await.unwrap_err());
        archived(
            enroll_course_member(&pool, COURSE, &student.id)
                .await
                .unwrap_err(),
        );
        archived(
            unenroll_course_member(&pool, COURSE, &student.id)
                .await
                .unwrap_err(),
        );
        archived(
            remove_group_member(&pool, GROUP, &student.id)
                .await
                .unwrap_err(),
        );
        archived(
            disable_course_practice(&pool, COURSE, "p1-estadistica")
                .await
                .unwrap_err(),
        );
        let practice = SetCoursePractice {
            practice_id: "p1-estadistica".into(),
        };
        archived(
            enable_course_practice(&pool, COURSE, practice)
                .await
                .unwrap_err(),
        );
    }

    #[tokio::test]
    async fn enroll_course_member_is_idempotent_and_creates_general_group() {
        let (pool, _dir) = seeded().await;
        let new_student = create_user(
            &pool,
            CreateUser {
                email: "otro@fq.edu".into(),
                display_name: "Otro".into(),
                role: "estudiante".into(),
                password: "clave1234".into(),
            },
        )
        .await
        .unwrap();
        enroll_course_member(&pool, COURSE, &new_student.id)
            .await
            .unwrap();
        enroll_course_member(&pool, COURSE, &new_student.id)
            .await
            .unwrap();

        let groups = groups_for_course(&pool, COURSE).await.unwrap();
        assert!(groups.iter().any(|g| g.name == "General"));
    }

    #[tokio::test]
    async fn only_a_dropped_student_is_stopped_at_write_time() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let teacher = find_user(&pool, TEACHER).await;
        let mut conn = pool.acquire().await.unwrap();
        assert!(!is_unenrolled_student(&mut conn, COURSE, &student.id)
            .await
            .unwrap());
        assert!(!is_unenrolled_student(&mut conn, COURSE, &teacher.id)
            .await
            .unwrap());
        sqlx::query("DELETE FROM course_members WHERE course_id = ?1 AND user_id = ?2")
            .bind(COURSE)
            .bind(&student.id)
            .execute(&mut *conn)
            .await
            .unwrap();
        assert!(is_unenrolled_student(&mut conn, COURSE, &student.id)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn add_and_remove_group_member() {
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let student = find_user(&pool, STUDENT).await;

        assert!(add_group_member(
            &pool,
            GROUP,
            AddGroupMember {
                user_id: teacher.id.clone()
            }
        )
        .await
        .unwrap()
        .is_none());

        assert!(add_group_member(
            &pool,
            GROUP,
            AddGroupMember {
                user_id: student.id.clone()
            }
        )
        .await
        .unwrap()
        .is_some());

        assert!(remove_group_member(&pool, GROUP, &student.id)
            .await
            .unwrap());
        assert!(!remove_group_member(&pool, GROUP, &student.id)
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn set_practice_subgroup_validates_membership_and_range() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;

        let ok = set_practice_subgroup_assignment(
            &pool,
            GROUP,
            &student.id,
            SetPracticeSubgroup {
                practice_id: "p1-estadistica".into(),
                subgroup_number: 2,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(ok.subgroup_number, 2);
        sqlx::query(
            "INSERT INTO practice_subgroup_assignments \
             (course_id, practice_id, group_id, user_id, subgroup_number, created_at, updated_at) \
             SELECT ?1, 'p1-estadistica', ?2, id, 3, 'x', 'x' FROM users WHERE id != ?3 LIMIT 1",
        )
        .bind(COURSE)
        .bind(GROUP)
        .bind(&student.id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT OR IGNORE INTO group_members (group_id, user_id, created_at) \
             SELECT ?1, id, 'x' FROM users WHERE id != ?2",
        )
        .bind(GROUP)
        .bind(&student.id)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE group_members SET subgroup_number = 1 WHERE group_id = ?1")
            .bind(GROUP)
            .execute(&pool)
            .await
            .unwrap();
        let view = student_course_summaries(&pool, &student.id).await.unwrap();
        let course = view.iter().find(|c| c.id == COURSE).unwrap();
        let group = course.groups.iter().find(|g| g.id == GROUP).unwrap();
        assert_eq!(
            group.member_subgroups.keys().collect::<Vec<_>>(),
            [&student.id]
        );
        assert!(course
            .subgroup_assignments
            .iter()
            .all(|a| a.user_id == student.id));
        assert_eq!(course.subgroup_assignments.len(), 1);

        assert!(set_practice_subgroup_assignment(
            &pool,
            GROUP,
            &student.id,
            SetPracticeSubgroup {
                practice_id: "p1-estadistica".into(),
                subgroup_number: 99
            },
        )
        .await
        .unwrap()
        .is_none());
        assert!(set_practice_subgroup_assignment(
            &pool,
            GROUP,
            &student.id,
            SetPracticeSubgroup {
                practice_id: "p1-estadistica".into(),
                subgroup_number: 3
            },
        )
        .await
        .unwrap()
        .is_none());
        let view = student_course_summaries(&pool, &student.id).await.unwrap();
        let course = view.iter().find(|c| c.id == COURSE).unwrap();
        assert_eq!(course.subgroup_assignments[0].subgroup_number, 2);

        assert!(remove_group_member(&pool, GROUP, &student.id)
            .await
            .unwrap());
        let (left,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM practice_subgroup_assignments WHERE user_id = ?1")
                .bind(&student.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn add_course_member_requires_student() {
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let new_student = create_user(
            &pool,
            CreateUser {
                email: "tercero@fq.edu".into(),
                display_name: "Tercero".into(),
                role: "estudiante".into(),
                password: "clave1234".into(),
            },
        )
        .await
        .unwrap();

        assert!(add_course_member(
            &pool,
            COURSE,
            EnrollCourseMember {
                user_id: new_student.id
            }
        )
        .await
        .unwrap()
        .is_some());
        assert!(add_course_member(
            &pool,
            COURSE,
            EnrollCourseMember {
                user_id: teacher.id
            }
        )
        .await
        .unwrap()
        .is_none());
    }

    #[tokio::test]
    async fn enable_course_practice_is_idempotent() {
        let (pool, _dir) = seeded().await;
        let course = create_course(
            &pool,
            CreateCourse {
                name: "Vacio".into(),
                term: "2026".into(),
                institute_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            practices_for_course(&pool, &course.id).await.unwrap().len(),
            0
        );
        enable_course_practice(
            &pool,
            &course.id,
            SetCoursePractice {
                practice_id: "p1-estadistica".into(),
            },
        )
        .await
        .unwrap();
        enable_course_practice(
            &pool,
            &course.id,
            SetCoursePractice {
                practice_id: "p1-estadistica".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            practices_for_course(&pool, &course.id).await.unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn submit_access_rules() {
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let student = find_user(&pool, STUDENT).await;

        assert!(
            crate::courses::submit_access(
                &pool,
                &teacher,
                COURSE,
                GROUP,
                "p1-estadistica",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                == crate::courses::SubmitAccess::Allowed
        );
        assert!(
            crate::courses::submit_access(
                &pool,
                &student,
                COURSE,
                GROUP,
                "p1-estadistica",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                == crate::courses::SubmitAccess::Allowed
        );
        assert!(
            crate::courses::submit_access(
                &pool,
                &student,
                COURSE,
                GROUP,
                "p9-inexistente",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                != crate::courses::SubmitAccess::Allowed
        );

        sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
            .bind(COURSE)
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            crate::courses::submit_access(
                &pool,
                &student,
                COURSE,
                GROUP,
                "p1-estadistica",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                != crate::courses::SubmitAccess::Allowed
        );
        assert!(
            crate::courses::submit_access(
                &pool,
                &teacher,
                COURSE,
                GROUP,
                "p1-estadistica",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                != crate::courses::SubmitAccess::Allowed
        );
    }

    #[tokio::test]
    async fn students_submit_until_the_last_second_of_the_due_day() {
        use chrono::TimeZone;
        let (pool, _dir) = seeded().await;
        let teacher = find_user(&pool, TEACHER).await;
        let student = find_user(&pool, STUDENT).await;
        let access = |user: AuthUser, now| {
            let pool = pool.clone();
            async move {
                submit_access(&pool, &user, COURSE, GROUP, "p1-estadistica", now)
                    .await
                    .unwrap()
            }
        };
        let far = Utc.with_ymd_and_hms(2030, 1, 1, 12, 0, 0).unwrap();
        assert_eq!(access(student.clone(), far).await, SubmitAccess::Allowed);

        sqlx::query("UPDATE lab_groups SET weekday = 2 WHERE id = ?1")
            .bind(GROUP)
            .execute(&pool)
            .await
            .unwrap();
        assert!(set_practice_week(
            &pool,
            COURSE,
            "p1-estadistica",
            Some(chrono::NaiveDate::from_ymd_opt(2026, 3, 5).unwrap())
        )
        .await
        .unwrap());
        let due = chrono::NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        assert_eq!(
            due_in(&mut pool.acquire().await.unwrap(), GROUP, "p1-estadistica")
                .await
                .unwrap(),
            Some(due)
        );
        let last_second = Utc.with_ymd_and_hms(2026, 3, 11, 2, 59, 59).unwrap();
        assert_eq!(
            access(student.clone(), last_second).await,
            SubmitAccess::Allowed
        );
        let next_day = Utc.with_ymd_and_hms(2026, 3, 11, 3, 0, 0).unwrap();
        assert_eq!(
            access(student.clone(), next_day).await,
            SubmitAccess::Late(due)
        );
        assert_eq!(
            access(teacher.clone(), next_day).await,
            SubmitAccess::Allowed
        );
        let mut tx = crate::db::begin_write(&pool).await.unwrap();
        ensure_on_time_in(
            &mut tx,
            Some(&student.id),
            GROUP,
            "p1-estadistica",
            last_second,
        )
        .await
        .unwrap();
        ensure_on_time_in(
            &mut tx,
            Some(&teacher.id),
            GROUP,
            "p1-estadistica",
            next_day,
        )
        .await
        .unwrap();
        for user in [Some(student.id.as_str()), None] {
            let late = ensure_on_time_in(&mut tx, user, GROUP, "p1-estadistica", next_day)
                .await
                .unwrap_err();
            assert_eq!(
                late.to_string(),
                "El plazo de entrega de esta práctica venció el 10/03/2026."
            );
        }
        drop(tx);
        assert_eq!(
            submit_access(&pool, &student, COURSE, GROUP, "p9-inexistente", next_day)
                .await
                .unwrap(),
            SubmitAccess::Denied
        );
    }
}
