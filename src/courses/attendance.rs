use chrono::{NaiveDate, Utc};
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::{HashMap, HashSet};

/// ```
/// use quantify::courses::attendance_state;
/// assert_eq!(attendance_state(true, None, false), Some(true));
/// assert_eq!(attendance_state(false, None, true), Some(false));
/// assert_eq!(attendance_state(false, None, false), None);
/// assert_eq!(attendance_state(true, Some(false), true), Some(false));
/// assert_eq!(attendance_state(false, Some(true), false), Some(true));
/// ```
pub fn attendance_state(computed: bool, corrected: Option<bool>, closed: bool) -> Option<bool> {
    match corrected {
        Some(present) => Some(present),
        None if computed => Some(true),
        None if closed => Some(false),
        None => None,
    }
}

/// ```
/// use chrono::NaiveDate;
/// use quantify::courses::closing_due;
/// let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
/// assert_eq!(closing_due([None, Some(day(4)), Some(day(11))]), Some(day(11)));
/// assert_eq!(closing_due([None, None]), None);
/// ```
pub fn closing_due(dues: impl IntoIterator<Item = Option<NaiveDate>>) -> Option<NaiveDate> {
    dues.into_iter().flatten().max()
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AttendancePractice {
    pub practice_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttendanceCell {
    pub practice_id: String,
    pub present: Option<bool>,
    pub computed: bool,
    pub corrected: bool,
    pub closed: bool,
}

pub struct CourseAttendance {
    pub practices: Vec<AttendancePractice>,
    attended: HashSet<(String, String)>,
    overrides: HashMap<(String, String), bool>,
    closing: HashMap<(String, String), NaiveDate>,
    today: NaiveDate,
}

impl CourseAttendance {
    pub fn cell(&self, user_id: &str, practice_id: &str) -> AttendanceCell {
        let key = (user_id.to_string(), practice_id.to_string());
        let computed = self.attended.contains(&key);
        let corrected = self.overrides.get(&key).copied();
        let closed = self.closing.get(&key).is_some_and(|due| self.today > *due);
        AttendanceCell {
            practice_id: practice_id.to_string(),
            present: attendance_state(computed, corrected, closed),
            computed,
            corrected: corrected.is_some(),
            closed,
        }
    }

    pub fn cells(&self, user_id: &str) -> Vec<AttendanceCell> {
        self.practices
            .iter()
            .map(|p| self.cell(user_id, &p.practice_id))
            .collect()
    }
}

pub async fn course_attendance(
    conn: &mut SqliteConnection,
    course_id: &str,
    user_id: Option<&str>,
) -> anyhow::Result<CourseAttendance> {
    let practices: Vec<AttendancePractice> = sqlx::query_as(
        "SELECT p.id AS practice_id, p.name FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND cp.enabled = 1 AND p.status <> 'borrador' \
         ORDER BY p.name",
    )
    .bind(course_id)
    .fetch_all(&mut *conn)
    .await?;
    let attended: Vec<(String, String)> = sqlx::query_as(
        "SELECT rm.user_id, s.practice_id FROM report_members rm \
         JOIN submissions s ON s.id = rm.submission_id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE COALESCE(s.course_id, g.course_id) = ?1 AND rm.status = 'accepted' \
         AND (?2 IS NULL OR rm.user_id = ?2) \
         UNION \
         SELECT gs.student_id, gc.practice_id FROM grade_scores gs \
         JOIN grade_components gc ON gc.id = gs.component_id \
         JOIN grade_categories cat ON cat.id = gc.category_id \
         WHERE cat.course_id = ?1 AND cat.kind = 'pregunta' AND gc.practice_id IS NOT NULL \
         AND gs.raw_points IS NOT NULL AND (?2 IS NULL OR gs.student_id = ?2)",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let overrides: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT user_id, practice_id, present FROM attendance_overrides \
         WHERE course_id = ?1 AND (?2 IS NULL OR user_id = ?2)",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let memberships: Vec<(String, String)> = sqlx::query_as(
        "SELECT gm.user_id, gm.group_id FROM group_members gm \
         JOIN lab_groups g ON g.id = gm.group_id \
         WHERE g.course_id = ?1 AND (?2 IS NULL OR gm.user_id = ?2)",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut dues: HashMap<(String, String), Option<NaiveDate>> = HashMap::new();
    for row in super::course_practice_dates(conn, course_id).await? {
        dues.insert((row.group_id, row.dates.practice_id), row.dates.due_date);
    }
    let mut closing = HashMap::new();
    for (user, group) in &memberships {
        for practice in &practices {
            let due = dues
                .get(&(group.clone(), practice.practice_id.clone()))
                .copied()
                .flatten();
            let key = (user.clone(), practice.practice_id.clone());
            if let Some(due) = closing_due([closing.get(&key).copied(), due]) {
                closing.insert(key, due);
            }
        }
    }
    Ok(CourseAttendance {
        practices,
        attended: attended.into_iter().collect(),
        overrides: overrides
            .into_iter()
            .map(|(user, practice, present)| ((user, practice), present))
            .collect(),
        closing,
        today: super::today_uy(Utc::now()),
    })
}

pub async fn set_attendance(
    pool: &SqlitePool,
    staff_id: &str,
    course_id: &str,
    practice_id: &str,
    user_id: &str,
    present: Option<bool>,
) -> anyhow::Result<AttendanceCell> {
    let mut tx = crate::db::begin_write(pool).await?;
    let enabled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_practices cp \
         JOIN practices p ON p.id = cp.practice_id \
         WHERE cp.course_id = ?1 AND cp.practice_id = ?2 AND cp.enabled = 1 \
         AND p.status <> 'borrador')",
    )
    .bind(course_id)
    .bind(practice_id)
    .fetch_one(&mut *tx)
    .await?;
    if !enabled {
        anyhow::bail!("La práctica no está habilitada en el curso.");
    }
    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM course_members cm JOIN users u ON u.id = cm.user_id \
         WHERE cm.course_id = ?1 AND cm.user_id = ?2 AND u.role = 'estudiante')",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !enrolled {
        anyhow::bail!("Ese alumno no está inscripto en el curso.");
    }
    match present {
        Some(present) => {
            sqlx::query(
                "INSERT INTO attendance_overrides \
                 (course_id, practice_id, user_id, present, updated_by, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                 ON CONFLICT(course_id, practice_id, user_id) DO UPDATE SET \
                 present = excluded.present, updated_by = excluded.updated_by, \
                 updated_at = excluded.updated_at",
            )
            .bind(course_id)
            .bind(practice_id)
            .bind(user_id)
            .bind(present)
            .bind(staff_id)
            .bind(Utc::now())
            .execute(&mut *tx)
            .await?;
        }
        None => {
            sqlx::query(
                "DELETE FROM attendance_overrides \
                 WHERE course_id = ?1 AND practice_id = ?2 AND user_id = ?3",
            )
            .bind(course_id)
            .bind(practice_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    let cell = course_attendance(&mut tx, course_id, Some(user_id))
        .await?
        .cell(user_id, practice_id);
    tx.commit().await?;
    Ok(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_correction_wins_then_the_record_then_the_closing() {
        for (computed, corrected, closed, expected) in [
            (true, None, true, Some(true)),
            (true, None, false, Some(true)),
            (false, None, true, Some(false)),
            (false, None, false, None),
            (true, Some(false), false, Some(false)),
            (false, Some(true), true, Some(true)),
            (false, Some(false), false, Some(false)),
        ] {
            assert_eq!(attendance_state(computed, corrected, closed), expected);
        }
    }
}
