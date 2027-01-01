use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::users::{AuthUser, Role};

#[derive(Debug, Serialize, FromRow)]
pub struct LabGroup {
    pub id: String,
    pub course_id: String,
    pub name: String,
    pub subgroup_count: i64,
    pub group_type: String,
    pub weekday: Option<i64>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GroupSummary {
    pub id: String,
    pub name: String,
    pub subgroup_count: i64,
    pub group_type: String,
    pub weekday: Option<i64>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub members: Vec<AuthUser>,
    pub due_dates: std::collections::HashMap<String, chrono::NaiveDate>,
    pub subgroup_names: std::collections::HashMap<i64, String>,
    pub member_subgroups: std::collections::HashMap<String, i64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateGroup {
    pub name: String,
    pub subgroup_count: Option<i64>,
    pub group_type: Option<String>,
    pub weekday: Option<i64>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateGroup {
    pub name: String,
    pub subgroup_count: i64,
    pub group_type: String,
    pub weekday: Option<i64>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

/// ```
/// use quantify::courses::validate_group_schedule;
/// assert!(validate_group_schedule(Some(2), Some("08:00"), Some("11:00")).is_ok());
/// assert!(validate_group_schedule(None, None, None).is_ok());
/// assert!(validate_group_schedule(Some(8), None, None).is_err());
/// assert!(validate_group_schedule(None, Some("11:00"), Some("08:00")).is_err());
/// assert!(validate_group_schedule(None, Some("25:00"), None).is_err());
/// assert!(validate_group_schedule(None, Some("8:0"), None).is_err());
/// assert!(validate_group_schedule(None, Some("08:00"), Some("08: 00")).is_err());
/// assert!(validate_group_schedule(None, None, Some("11:00")).is_err());
/// ```
pub fn validate_group_schedule(
    weekday: Option<i64>,
    start_time: Option<&str>,
    end_time: Option<&str>,
) -> Result<(), &'static str> {
    if weekday.is_some_and(|day| !(1..=7).contains(&day)) {
        return Err("El día del grupo tiene que ser de lunes a domingo.");
    }
    if end_time.is_some() && start_time.is_none() {
        return Err("Para indicar la hora de fin, indicá también la de inicio.");
    }
    let parse = |value: Option<&str>| {
        value
            .map(|text| {
                chrono::NaiveTime::parse_from_str(text, "%H:%M")
                    .ok()
                    .filter(|time| time.format("%H:%M").to_string() == text)
                    .ok_or("La hora tiene que tener el formato HH:MM, por ejemplo 08:00.")
            })
            .transpose()
    };
    if let (Some(start), Some(end)) = (parse(start_time)?, parse(end_time)?) {
        if start >= end {
            return Err("La hora de inicio tiene que ser anterior a la de fin.");
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct AddGroupMember {
    pub user_id: String,
}

#[derive(Debug, Deserialize)]
pub struct EnrollCourseMember {
    pub user_id: String,
    #[serde(default)]
    pub accepted: super::AcceptedTeachers,
}

pub async fn create_group(
    pool: &SqlitePool,
    course_id: &str,
    input: CreateGroup,
) -> anyhow::Result<LabGroup> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let group = insert_group(&mut tx, course_id, input).await?;
    tx.commit().await?;
    Ok(group)
}

pub(crate) async fn insert_group(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    input: CreateGroup,
) -> anyhow::Result<LabGroup> {
    let id = Uuid::new_v4().to_string();
    let subgroup_count = input.subgroup_count.unwrap_or(4).clamp(1, 24);
    let group_type = normalize_group_type(input.group_type.as_deref());
    sqlx::query(
        r#"
        INSERT INTO lab_groups (id, course_id, name, subgroup_count, group_type, created_at, weekday, start_time, end_time)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        "#,
    )
    .bind(&id)
    .bind(course_id)
    .bind(input.name.trim())
    .bind(subgroup_count)
    .bind(group_type)
    .bind(Utc::now())
    .bind(input.weekday)
    .bind(input.start_time)
    .bind(input.end_time)
    .execute(&mut *conn)
    .await?;

    Ok(sqlx::query_as::<_, LabGroup>(
        "SELECT id, course_id, name, subgroup_count, group_type, weekday, start_time, end_time FROM lab_groups WHERE id = ?1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?)
}

fn normalize_group_type(value: Option<&str>) -> &'static str {
    match value.unwrap_or("regular").trim() {
        "recuperacion" => "recuperacion",
        _ => "regular",
    }
}

pub async fn update_group(
    pool: &SqlitePool,
    group_id: &str,
    input: UpdateGroup,
) -> anyhow::Result<Option<LabGroup>> {
    let subgroup_count = input.subgroup_count.clamp(1, 24);
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_group_course_open(&mut tx, group_id).await?;
    let course: Option<(String, i64)> =
        sqlx::query_as("SELECT course_id, subgroup_count FROM lab_groups WHERE id = ?1")
            .bind(group_id)
            .fetch_optional(&mut *tx)
            .await?;

    let Some((course_id, previous_count)) = course else {
        return Ok(None);
    };
    let renaming_general: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lab_groups WHERE id = ?1 AND name = 'General' AND name <> ?2)",
    )
    .bind(group_id)
    .bind(input.name.trim())
    .fetch_one(&mut *tx)
    .await?;
    if renaming_general {
        anyhow::bail!("el grupo General no se puede renombrar");
    }

    let result = sqlx::query(
        r#"
        UPDATE lab_groups
        SET name = ?2,
            subgroup_count = ?3,
            group_type = ?4,
            weekday = ?5,
            start_time = ?6,
            end_time = ?7
        WHERE id = ?1
        "#,
    )
    .bind(group_id)
    .bind(input.name.trim())
    .bind(subgroup_count)
    .bind(normalize_group_type(Some(&input.group_type)))
    .bind(input.weekday)
    .bind(&input.start_time)
    .bind(&input.end_time)
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
        return Ok(None);
    }
    super::ensure_dues_after_sessions(&mut tx, Some(group_id), None).await?;
    let blocking: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT subgroup_number FROM submissions \
         WHERE group_id = ?1 AND subgroup_number > ?2 AND subgroup_number <= ?3 \
         ORDER BY subgroup_number",
    )
    .bind(group_id)
    .bind(subgroup_count)
    .bind(previous_count)
    .fetch_all(&mut *tx)
    .await?;
    if !blocking.is_empty() {
        let list = blocking
            .iter()
            .map(|(n,)| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::bail!(
            "No se puede bajar a {subgroup_count} subgrupos: hay informes en los subgrupos {list}. Movelos primero desde cada entrega."
        );
    }
    for sql in [
        "UPDATE group_members SET subgroup_number = NULL WHERE group_id = ?1 AND subgroup_number > ?2",
        "DELETE FROM practice_subgroup_assignments WHERE group_id = ?1 AND subgroup_number > ?2",
        "DELETE FROM subgroup_names WHERE group_id = ?1 AND number > ?2",
        "DELETE FROM reference_values WHERE group_id = ?1 AND subgroup_number > ?2",
    ] {
        sqlx::query(sql)
            .bind(group_id)
            .bind(subgroup_count)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    Ok(Some(
        sqlx::query_as::<_, LabGroup>(
            "SELECT id, course_id, name, subgroup_count, group_type, weekday, start_time, end_time FROM lab_groups WHERE id = ?1 AND course_id = ?2",
        )
        .bind(group_id)
        .bind(course_id)
        .fetch_one(pool)
        .await?,
    ))
}

macro_rules! own_reports_sql {
    ($course:literal, $user:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM submissions s \
             LEFT JOIN lab_groups g ON g.id = s.group_id \
             LEFT JOIN report_members rm ON rm.submission_id = s.id AND rm.user_id = ",
            $user,
            " WHERE COALESCE(s.course_id, g.course_id) = ",
            $course,
            " AND (s.submitted_by_user_id = ",
            $user,
            " OR rm.status <> 'pending'))"
        )
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EnrollmentBlock {
    Admin,
    ManagesInstitute,
    CourseStaff,
    OwnReports,
}

impl std::fmt::Display for EnrollmentBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Admin => "Una cuenta admin no se puede inscribir como estudiante.",
            Self::ManagesInstitute => {
                "Esa persona administra el instituto: la inscribe un admin u otra persona que lo administre."
            }
            Self::CourseStaff => {
                "Esa persona es docente de este curso: para inscribirla, primero quitala del personal."
            }
            Self::OwnReports => {
                "Esa persona tiene entregas propias en este curso: no se puede inscribir mientras existan."
            }
        })
    }
}

impl std::error::Error for EnrollmentBlock {}

#[derive(FromRow)]
pub(super) struct Candidate {
    pub display_name: String,
    pub role: Role,
    pub enrolled: bool,
    pub manages_institute: bool,
    course_staff: bool,
    own_reports: bool,
}

impl Candidate {
    pub fn block(&self, only_plain: bool) -> Option<EnrollmentBlock> {
        match self.role {
            Role::Admin => Some(EnrollmentBlock::Admin),
            Role::Docente if self.enrolled => None,
            Role::Docente if self.manages_institute && only_plain => {
                Some(EnrollmentBlock::ManagesInstitute)
            }
            Role::Docente if self.course_staff => Some(EnrollmentBlock::CourseStaff),
            Role::Docente if self.own_reports => Some(EnrollmentBlock::OwnReports),
            _ => None,
        }
    }
}

pub(super) async fn candidate(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<Option<Candidate>> {
    Ok(sqlx::query_as(concat!(
        "SELECT u.display_name, u.role, \
         EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2) AS enrolled, \
         EXISTS (SELECT 1 FROM institute_staff ist JOIN courses c ON c.institute_id = ist.institute_id \
                 WHERE c.id = ?1 AND ist.user_id = ?2 AND ist.manager = 1) AS manages_institute, \
         EXISTS (SELECT 1 FROM course_staff WHERE course_id = ?1 AND user_id = ?2) AS course_staff, \
         CASE WHEN u.role = 'docente' \
              AND NOT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2) \
              THEN ",
        own_reports_sql!("?1", "?2"),
        " ELSE 0 END AS own_reports FROM users u WHERE u.id = ?2"
    ))
    .bind(course_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?)
}

pub async fn enroll_course_member(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    accepted: &super::AcceptedTeachers,
) -> anyhow::Result<bool> {
    enroll(pool, course_id, user_id, accepted, false).await
}

pub async fn enroll_plain_course_member(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    accepted: &super::AcceptedTeachers,
) -> anyhow::Result<bool> {
    enroll(pool, course_id, user_id, accepted, true).await
}

async fn enroll(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    accepted: &super::AcceptedTeachers,
    only_plain: bool,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let Some(person) = candidate(&mut tx, course_id, user_id).await? else {
        return Ok(false);
    };
    if let Some(block) = person.block(only_plain) {
        return Err(block.into());
    }
    if person.role == Role::Docente
        && !person.enrolled
        && !super::accepts(accepted, user_id, person.manages_institute)
    {
        return Err(super::NotAccepted::Enrollment.into());
    }
    enroll_in_course(&mut tx, course_id, user_id).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn unenroll_course_member(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    unenroll(pool, course_id, user_id, false).await
}

pub async fn unenroll_plain_course_member(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    unenroll(pool, course_id, user_id, true).await
}

async fn unenroll(
    pool: &SqlitePool,
    course_id: &str,
    user_id: &str,
    only_plain: bool,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_members cm JOIN users u ON u.id = cm.user_id \
         WHERE cm.course_id = ?1 AND cm.user_id = ?2 AND u.role <> 'admin' \
         AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM course_staff cs \
              WHERE cs.course_id = ?1 AND cs.user_id = ?2 AND cs.manager = 1)))",
    )
    .bind(course_id)
    .bind(user_id)
    .bind(only_plain)
    .fetch_one(&mut *tx)
    .await?;
    if !enrolled {
        return Ok(false);
    }
    let (has_work,): (bool,) = sqlx::query_as(concat!(
        "SELECT ",
        own_reports_sql!("?1", "?2"),
        " OR EXISTS (SELECT 1 FROM grade_scores gs JOIN grade_components gc ON gc.id = gs.component_id \
                        JOIN grade_categories cat ON cat.id = gc.category_id \
                        WHERE cat.course_id = ?1 AND gs.student_id = ?2)"
    ))
    .bind(course_id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if has_work {
        anyhow::bail!("Tiene entregas o notas en el curso: no se puede dar de baja.");
    }
    sqlx::query("DELETE FROM course_members WHERE course_id = ?1 AND user_id = ?2")
        .bind(course_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let groups: Vec<String> = sqlx::query_scalar(
        "SELECT g.id FROM lab_groups g JOIN group_members gm ON gm.group_id = g.id \
         WHERE g.course_id = ?1 AND gm.user_id = ?2",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    for group in groups {
        leave_group(&mut tx, &group, user_id, false).await?;
    }
    for sql in [
        "DELETE FROM report_members WHERE user_id = ?2 AND status = 'pending' \
         AND submission_id IN (SELECT s.id FROM submissions s \
                               LEFT JOIN lab_groups g ON g.id = s.group_id \
                               WHERE COALESCE(s.course_id, g.course_id) = ?1)",
        "DELETE FROM practice_subgroup_assignments WHERE course_id = ?1 AND user_id = ?2",
        "DELETE FROM attendance_overrides WHERE course_id = ?1 AND user_id = ?2",
        "DELETE FROM course_staff WHERE course_id = ?1 AND user_id = ?2",
        "UPDATE users SET default_group_id = NULL WHERE id = ?2 \
         AND default_group_id IN (SELECT id FROM lab_groups WHERE course_id = ?1)",
    ] {
        sqlx::query(sql)
            .bind(course_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

pub(crate) async fn is_unenrolled_student(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM courses WHERE id = ?1) \
         AND NOT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2) \
         AND NOT ",
        super::course_staff_sql!("?1", "?2")
    ))
    .bind(course_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

pub(crate) async fn enroll_in_course(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT user_id FROM course_members WHERE course_id = ?1 AND user_id = ?2")
            .bind(course_id)
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?;

    if existing.is_none() {
        sqlx::query(
            r#"
            INSERT INTO course_members (course_id, user_id, created_at)
            VALUES (?1, ?2, ?3)
            "#,
        )
        .bind(course_id)
        .bind(user_id)
        .bind(Utc::now())
        .execute(&mut *conn)
        .await?;
    }

    settle_general(conn, course_id, user_id).await
}

async fn settle_general(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    let (enrolled, in_other): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM course_members WHERE course_id = ?1 AND user_id = ?2), \
         EXISTS (SELECT 1 FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
                 WHERE g.course_id = ?1 AND gm.user_id = ?2 AND g.name <> 'General')",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    if !enrolled {
        return Ok(());
    }
    if in_other {
        let general: Option<String> = sqlx::query_scalar(
            "SELECT id FROM lab_groups WHERE course_id = ?1 AND name = 'General'",
        )
        .bind(course_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(general) = general {
            leave_group(conn, &general, user_id, true).await?;
        }
    } else {
        let general = ensure_default_group(&mut *conn, course_id).await?;
        insert_member(conn, &general, user_id).await?;
    }
    Ok(())
}

async fn insert_member(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO group_members (group_id, user_id, created_at) VALUES (?1, ?2, ?3) \
         ON CONFLICT(group_id, user_id) DO NOTHING",
    )
    .bind(group_id)
    .bind(user_id)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn course_of(conn: &mut sqlx::SqliteConnection, group_id: &str) -> anyhow::Result<String> {
    Ok(
        sqlx::query_scalar("SELECT course_id FROM lab_groups WHERE id = ?1")
            .bind(group_id)
            .fetch_one(&mut *conn)
            .await?,
    )
}

pub(crate) async fn join_group(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<()> {
    insert_member(conn, group_id, user_id).await?;
    let course_id = course_of(conn, group_id).await?;
    settle_general(conn, &course_id, user_id).await
}

async fn leave_group(
    conn: &mut sqlx::SqliteConnection,
    group_id: &str,
    user_id: &str,
    keep_report_pins: bool,
) -> anyhow::Result<bool> {
    let removed = sqlx::query("DELETE FROM group_members WHERE group_id = ?1 AND user_id = ?2")
        .bind(group_id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?
        .rows_affected()
        > 0;
    for sql in [
        "DELETE FROM practice_subgroup_assignments WHERE group_id = ?1 AND user_id = ?2 \
         AND (?3 = 0 OR report_id IS NULL OR report_id IN \
              (SELECT submission_id FROM report_members WHERE user_id = ?2 AND status = 'pending'))",
        "UPDATE users SET default_group_id = NULL WHERE default_group_id = ?1 AND id = ?2",
        "DELETE FROM report_members WHERE user_id = ?2 AND status = 'pending' \
         AND submission_id IN (SELECT id FROM submissions WHERE group_id = ?1)",
    ] {
        sqlx::query(sql)
            .bind(group_id)
            .bind(user_id)
            .bind(keep_report_pins)
            .execute(&mut *conn)
            .await?;
    }
    Ok(removed)
}

pub(crate) async fn ensure_default_group(
    conn: &mut sqlx::SqliteConnection,
    course_id: &str,
) -> anyhow::Result<String> {
    let existing = sqlx::query_as::<_, LabGroup>(
        r#"
        SELECT id, course_id, name, subgroup_count, group_type, weekday, start_time, end_time
        FROM lab_groups
        WHERE course_id = ?1 AND name = 'General'
        LIMIT 1
        "#,
    )
    .bind(course_id)
    .fetch_optional(&mut *conn)
    .await?;

    if let Some(group) = existing {
        return Ok(group.id);
    }

    let created = insert_group(
        &mut *conn,
        course_id,
        CreateGroup {
            name: "General".into(),
            subgroup_count: Some(4),
            group_type: Some("regular".into()),
            ..Default::default()
        },
    )
    .await?;
    Ok(created.id)
}

pub async fn add_group_member(
    pool: &SqlitePool,
    group_id: &str,
    input: AddGroupMember,
) -> anyhow::Result<Option<()>> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_group_course_open(&mut tx, group_id).await?;
    let user = sqlx::query_as::<_, (String,)>(
        r#"
        SELECT u.id
        FROM users u
        JOIN lab_groups g ON g.id = ?2
        JOIN course_members cm ON cm.course_id = g.course_id AND cm.user_id = u.id
        WHERE u.id = ?1 AND u.role <> 'admin'
        "#,
    )
    .bind(input.user_id)
    .bind(group_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((user_id,)) = user else {
        return Ok(None);
    };

    let grouped_into_general: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lab_groups t \
         JOIN group_members gm ON gm.user_id = ?2 \
         JOIN lab_groups g ON g.id = gm.group_id AND g.course_id = t.course_id \
         WHERE t.id = ?1 AND t.name = 'General' AND g.name <> 'General')",
    )
    .bind(group_id)
    .bind(&user_id)
    .fetch_one(&mut *tx)
    .await?;
    if grouped_into_general {
        anyhow::bail!(
            "ya está en otro grupo del curso: General es solo para quienes no tienen grupo"
        );
    }
    join_group(&mut tx, group_id, &user_id).await?;
    tx.commit().await?;
    Ok(Some(()))
}

pub async fn remove_group_member(
    pool: &SqlitePool,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_group_course_open(&mut tx, group_id).await?;
    let general: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM lab_groups WHERE id = ?1 AND name = 'General')",
    )
    .bind(group_id)
    .fetch_one(&mut *tx)
    .await?;
    if general {
        anyhow::bail!(
            "General es el grupo de quienes no tienen otro: para sacarlo de ahí, sumalo a otro grupo"
        );
    }
    let removed = leave_group(&mut tx, group_id, user_id, false).await?;
    if removed {
        let course_id = course_of(&mut tx, group_id).await?;
        settle_general(&mut tx, &course_id, user_id).await?;
    }
    tx.commit().await?;
    Ok(removed)
}

pub async fn groups_for_course(
    pool: &SqlitePool,
    course_id: &str,
) -> anyhow::Result<Vec<GroupSummary>> {
    let groups = sqlx::query_as::<_, LabGroup>(
        "SELECT id, course_id, name, subgroup_count, group_type, weekday, start_time, end_time FROM lab_groups WHERE course_id = ?1 ORDER BY name",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    let names: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT sn.group_id, sn.number, sn.name FROM subgroup_names sn \
         JOIN lab_groups g ON g.id = sn.group_id WHERE g.course_id = ?1",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    let mut names_by_group: std::collections::HashMap<
        String,
        std::collections::HashMap<i64, String>,
    > = std::collections::HashMap::new();
    for (group_id, number, name) in names {
        names_by_group
            .entry(group_id)
            .or_default()
            .insert(number, name);
    }
    let course_dates = super::course_practice_dates(&mut *pool.acquire().await?, course_id).await?;

    let mut summaries = Vec::with_capacity(groups.len());
    for group in groups {
        #[derive(FromRow)]
        struct MemberRow {
            #[sqlx(flatten)]
            user: AuthUser,
            subgroup_number: Option<i64>,
        }
        let rows = sqlx::query_as::<_, MemberRow>(
            r#"
            SELECT u.id, u.username, u.email, u.display_name, u.role, gm.subgroup_number
            FROM group_members gm
            JOIN users u ON u.id = gm.user_id
            WHERE gm.group_id = ?1 AND u.role <> 'admin'
            ORDER BY u.display_name
            "#,
        )
        .bind(&group.id)
        .fetch_all(pool)
        .await?;
        let member_subgroups = rows
            .iter()
            .filter_map(|row| Some((row.user.id.clone(), row.subgroup_number?)))
            .collect();
        let members = rows.into_iter().map(|row| row.user).collect();
        let subgroup_names = names_by_group.remove(&group.id).unwrap_or_default();
        let due_dates = course_dates
            .iter()
            .filter(|row| row.group_id == group.id)
            .filter_map(|row| Some((row.dates.practice_id.clone(), row.dates.due_date?)))
            .collect();

        summaries.push(GroupSummary {
            id: group.id,
            name: group.name,
            subgroup_count: group.subgroup_count,
            group_type: group.group_type,
            weekday: group.weekday,
            start_time: group.start_time,
            end_time: group.end_time,
            due_dates,
            members,
            subgroup_names,
            member_subgroups,
        });
    }

    Ok(summaries)
}
