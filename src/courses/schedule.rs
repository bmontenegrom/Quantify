use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Utc};
use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};

/// ```
/// use chrono::NaiveDate;
/// use quantify::courses::effective_dates;
/// let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
/// assert_eq!(effective_dates(Some(day(2)), Some(3), None, None), (Some(day(4)), Some(day(11))));
/// assert_eq!(effective_dates(Some(day(2)), Some(3), Some(day(6)), None), (Some(day(6)), Some(day(13))));
/// assert_eq!(effective_dates(Some(day(2)), Some(3), None, Some(day(20))), (Some(day(4)), Some(day(20))));
/// assert_eq!(effective_dates(None, Some(3), None, None), (None, None));
/// assert_eq!(effective_dates(Some(day(2)), None, None, None), (None, None));
/// ```
pub fn effective_dates(
    week_start: Option<NaiveDate>,
    weekday: Option<u32>,
    session_override: Option<NaiveDate>,
    due_override: Option<NaiveDate>,
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let session = session_override.or_else(|| {
        let (week, day) = (week_start?, weekday.filter(|d| (1..=7).contains(d))?);
        Some(week + Duration::days(i64::from(day) - 1))
    });
    let due = due_override.or_else(|| Some(session? + Duration::days(7)));
    (session, due)
}

/// ```
/// use chrono::NaiveDate;
/// use quantify::courses::monday_of;
/// let day = |d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
/// assert_eq!(monday_of(day(2)), day(2));
/// assert_eq!(monday_of(day(8)), day(2));
/// ```
pub fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// ```
/// use chrono::{NaiveDate, TimeZone, Utc};
/// use quantify::courses::today_uy;
/// let now = Utc.with_ymd_and_hms(2026, 3, 10, 2, 59, 59).unwrap();
/// assert_eq!(today_uy(now), NaiveDate::from_ymd_opt(2026, 3, 9).unwrap());
/// ```
pub fn today_uy(now: DateTime<Utc>) -> NaiveDate {
    let uy = FixedOffset::west_opt(3 * 3600).expect("UTC-3 es un desfase válido");
    now.with_timezone(&uy).date_naive()
}

/// ```
/// use chrono::{NaiveDate, TimeZone, Utc};
/// use quantify::courses::due_deadline;
/// let due = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
/// assert_eq!(due_deadline(due), Utc.with_ymd_and_hms(2026, 3, 11, 2, 59, 59).unwrap());
/// ```
pub fn due_deadline(due: NaiveDate) -> DateTime<Utc> {
    let uy = FixedOffset::west_opt(3 * 3600).expect("UTC-3 es un desfase válido");
    due.and_hms_opt(23, 59, 59)
        .expect("23:59:59 es una hora válida")
        .and_local_timezone(uy)
        .single()
        .expect("UTC-3 fijo no tiene horas ambiguas")
        .with_timezone(&Utc)
}

pub fn late_submission_message(due: NaiveDate) -> String {
    format!(
        "El plazo de entrega de esta práctica venció el {}.",
        due.format("%d/%m/%Y")
    )
}

/// ```
/// use quantify::courses::parse_iso_date;
/// assert!(parse_iso_date("2026-03-09").is_ok());
/// assert!(parse_iso_date("2026-3-9").is_err());
/// assert!(parse_iso_date("2026-02-30").is_err());
/// assert!(parse_iso_date("09/03/2026").is_err());
/// assert!(parse_iso_date("0002-03-09").is_err());
/// assert!(parse_iso_date("2101-03-09").is_err());
/// assert!(parse_iso_date("2000-01-01").is_ok());
/// ```
pub fn parse_iso_date(text: &str) -> Result<NaiveDate, &'static str> {
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .filter(|date| date.format("%Y-%m-%d").to_string() == text)
        .ok_or("La fecha no es válida: usá el formato AAAA-MM-DD, por ejemplo 2026-03-09.")?;
    if !(2000..=2100).contains(&date.year()) {
        return Err("La fecha no es válida: el año tiene que estar entre 2000 y 2100.");
    }
    Ok(date)
}

#[derive(Debug, FromRow)]
struct DatesRow {
    group_id: String,
    group_name: String,
    practice_id: String,
    title: String,
    week_start: Option<NaiveDate>,
    weekday: Option<i64>,
    session_date: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    enabled: bool,
}

#[derive(Debug, Serialize)]
pub struct PracticeDates {
    pub practice_id: String,
    pub title: String,
    pub session_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub session_overridden: bool,
    pub due_overridden: bool,
    pub enabled: bool,
}

pub struct GroupPracticeDates {
    pub group_id: String,
    pub group_name: String,
    pub dates: PracticeDates,
}

async fn dates_in(
    conn: &mut SqliteConnection,
    group_id: Option<&str>,
    course_id: Option<&str>,
) -> anyhow::Result<Vec<GroupPracticeDates>> {
    let rows = sqlx::query_as::<_, DatesRow>(
        r#"
        SELECT g.id AS group_id, g.name AS group_name, p.id AS practice_id, p.name AS title,
               cp.week_start, g.weekday, d.session_date, d.due_date, cp.enabled
        FROM lab_groups g
        JOIN course_practices cp ON cp.course_id = g.course_id
        JOIN practices p ON p.id = cp.practice_id AND p.status <> 'borrador'
        LEFT JOIN group_practice_dates d ON d.group_id = g.id AND d.practice_id = p.id
        WHERE (?1 IS NULL OR g.id = ?1) AND (?2 IS NULL OR g.course_id = ?2)
        ORDER BY g.name, cp.enabled DESC, p.name
        "#,
    )
    .bind(group_id)
    .bind(course_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let weekday = row.weekday.and_then(|d| u32::try_from(d).ok());
            let (session_date, due_date) =
                effective_dates(row.week_start, weekday, row.session_date, row.due_date);
            GroupPracticeDates {
                group_id: row.group_id,
                group_name: row.group_name,
                dates: PracticeDates {
                    practice_id: row.practice_id,
                    title: row.title,
                    session_date,
                    due_date,
                    session_overridden: row.session_date.is_some(),
                    due_overridden: row.due_date.is_some(),
                    enabled: row.enabled,
                },
            }
        })
        .collect())
}

pub async fn group_practice_dates(
    conn: &mut SqliteConnection,
    group_id: &str,
) -> anyhow::Result<Vec<PracticeDates>> {
    Ok(dates_in(conn, Some(group_id), None)
        .await?
        .into_iter()
        .map(|row| row.dates)
        .collect())
}

pub async fn course_practice_dates(
    conn: &mut SqliteConnection,
    course_id: &str,
) -> anyhow::Result<Vec<GroupPracticeDates>> {
    dates_in(conn, None, Some(course_id)).await
}

type OverrideRow = (
    String,
    Option<NaiveDate>,
    Option<i64>,
    Option<NaiveDate>,
    NaiveDate,
);

pub(crate) async fn ensure_dues_after_sessions(
    conn: &mut SqliteConnection,
    group_id: Option<&str>,
    course_practice: Option<(&str, &str)>,
) -> anyhow::Result<()> {
    let (course_id, practice_id) = course_practice.unzip();
    let rows: Vec<OverrideRow> = sqlx::query_as(
        "SELECT g.name, cp.week_start, g.weekday, d.session_date, d.due_date \
             FROM group_practice_dates d \
             JOIN lab_groups g ON g.id = d.group_id \
             JOIN course_practices cp ON cp.course_id = g.course_id \
                  AND cp.practice_id = d.practice_id \
             WHERE d.due_date IS NOT NULL \
               AND (?1 IS NULL OR d.group_id = ?1) \
               AND (?2 IS NULL OR g.course_id = ?2) \
               AND (?3 IS NULL OR d.practice_id = ?3) \
             ORDER BY g.name",
    )
    .bind(group_id)
    .bind(course_id)
    .bind(practice_id)
    .fetch_all(&mut *conn)
    .await?;
    let broken = rows.into_iter().find(|(_, week, weekday, session, due)| {
        let weekday = weekday.and_then(|d| u32::try_from(d).ok());
        effective_dates(*week, weekday, *session, Some(*due)).0 > Some(*due)
    });
    if let Some((group_name, ..)) = broken {
        anyhow::bail!(
            "Con este cambio, la fecha de entrega del grupo {group_name} quedaría antes de su clase. \
             Ajustá primero las fechas de ese grupo."
        );
    }
    Ok(())
}

type ScheduleRow = (
    Option<NaiveDate>,
    Option<i64>,
    Option<NaiveDate>,
    Option<NaiveDate>,
);

pub async fn due_in(
    conn: &mut SqliteConnection,
    group_id: &str,
    practice_id: &str,
) -> anyhow::Result<Option<NaiveDate>> {
    let row: Option<ScheduleRow> = sqlx::query_as(
        "SELECT cp.week_start, g.weekday, d.session_date, d.due_date \
             FROM lab_groups g \
             LEFT JOIN course_practices cp ON cp.course_id = g.course_id AND cp.practice_id = ?2 \
             LEFT JOIN group_practice_dates d ON d.group_id = g.id AND d.practice_id = ?2 \
             WHERE g.id = ?1",
    )
    .bind(group_id)
    .bind(practice_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.and_then(|(week, weekday, session, due)| {
        let weekday = weekday.and_then(|d| u32::try_from(d).ok());
        effective_dates(week, weekday, session, due).1
    }))
}

pub async fn late_in(
    conn: &mut SqliteConnection,
    user_id: Option<&str>,
    group_id: &str,
    practice_id: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<NaiveDate>> {
    if let Some(user_id) = user_id {
        let as_staff: Option<bool> = sqlx::query_scalar(concat!(
            "SELECT ",
            course_staff_sql!("g.course_id", "?2"),
            " FROM lab_groups g WHERE g.id = ?1"
        ))
        .bind(group_id)
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
        if as_staff == Some(true) {
            return Ok(None);
        }
    }
    Ok(due_in(conn, group_id, practice_id)
        .await?
        .filter(|due| today_uy(now) > *due))
}

pub async fn submission_late_in(
    conn: &mut SqliteConnection,
    user_id: Option<&str>,
    submission_id: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<Option<NaiveDate>> {
    let row: Option<(Option<String>, String)> =
        sqlx::query_as("SELECT group_id, practice_id FROM submissions WHERE id = ?1")
            .bind(submission_id)
            .fetch_optional(&mut *conn)
            .await?;
    match row {
        Some((Some(group_id), practice_id)) => {
            late_in(conn, user_id, &group_id, &practice_id, now).await
        }
        _ => Ok(None),
    }
}

pub async fn ensure_on_time_in(
    conn: &mut SqliteConnection,
    user_id: Option<&str>,
    group_id: &str,
    practice_id: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    match late_in(conn, user_id, group_id, practice_id, now).await? {
        Some(due) => anyhow::bail!(late_submission_message(due)),
        None => Ok(()),
    }
}

pub async fn ensure_submission_on_time_in(
    conn: &mut SqliteConnection,
    user_id: Option<&str>,
    submission_id: &str,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    match submission_late_in(conn, user_id, submission_id, now).await? {
        Some(due) => anyhow::bail!(late_submission_message(due)),
        None => Ok(()),
    }
}

pub async fn set_practice_week(
    pool: &SqlitePool,
    course_id: &str,
    practice_id: &str,
    week: Option<NaiveDate>,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let result = sqlx::query(
        "UPDATE course_practices SET week_start = ?3 \
         WHERE course_id = ?1 AND practice_id = ?2",
    )
    .bind(course_id)
    .bind(practice_id)
    .bind(week.map(monday_of))
    .execute(&mut *tx)
    .await?;
    ensure_dues_after_sessions(&mut tx, None, Some((course_id, practice_id))).await?;
    tx.commit().await?;
    Ok(result.rows_affected() > 0)
}

pub const DUE_BEFORE_SESSION: &str =
    "La fecha de entrega no puede ser anterior a la fecha de clase.";

pub struct DatesChange {
    pub session_date: Option<Option<NaiveDate>>,
    pub due_date: Option<Option<NaiveDate>>,
}

pub async fn set_group_practice_dates(
    pool: &SqlitePool,
    user_id: &str,
    group_id: &str,
    practice_id: &str,
    change: DatesChange,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_group_course_open(&mut tx, group_id).await?;
    let linked: Option<(Option<NaiveDate>, Option<i64>)> = sqlx::query_as(
        "SELECT cp.week_start, g.weekday FROM lab_groups g \
         JOIN course_practices cp ON cp.course_id = g.course_id \
         WHERE g.id = ?1 AND cp.practice_id = ?2",
    )
    .bind(group_id)
    .bind(practice_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((week_start, weekday)) = linked else {
        return Ok(false);
    };
    let current: Option<(Option<NaiveDate>, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT session_date, due_date FROM group_practice_dates \
         WHERE group_id = ?1 AND practice_id = ?2",
    )
    .bind(group_id)
    .bind(practice_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (session, due) = current.unwrap_or_default();
    let session = change.session_date.unwrap_or(session);
    let due = change.due_date.unwrap_or(due);
    let weekday = weekday.and_then(|d| u32::try_from(d).ok());
    if let (Some(class), Some(due)) = effective_dates(week_start, weekday, session, due) {
        if due < class {
            anyhow::bail!(DUE_BEFORE_SESSION);
        }
    }
    if session.is_none() && due.is_none() {
        sqlx::query("DELETE FROM group_practice_dates WHERE group_id = ?1 AND practice_id = ?2")
            .bind(group_id)
            .bind(practice_id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            r#"
            INSERT INTO group_practice_dates
                (group_id, practice_id, session_date, due_date, updated_by, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            ON CONFLICT(group_id, practice_id) DO UPDATE SET
                session_date = excluded.session_date,
                due_date = excluded.due_date,
                updated_by = excluded.updated_by,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(group_id)
        .bind(practice_id)
        .bind(session)
        .bind(due)
        .bind(user_id)
        .bind(Utc::now())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn today_uy_uses_utc_minus_three() {
        let last_second = Utc.with_ymd_and_hms(2026, 3, 11, 2, 59, 59).unwrap();
        assert_eq!(today_uy(last_second), day(3, 10));
        let next_day = Utc.with_ymd_and_hms(2026, 3, 11, 3, 0, 0).unwrap();
        assert_eq!(today_uy(next_day), day(3, 11));
        let late_evening = Utc.with_ymd_and_hms(2026, 3, 10, 23, 59, 0).unwrap();
        assert_eq!(today_uy(late_evening), day(3, 10));
    }

    #[test]
    fn effective_dates_follow_overrides() {
        let week = Some(day(3, 2));
        assert_eq!(
            effective_dates(week, Some(7), None, None),
            (Some(day(3, 8)), Some(day(3, 15)))
        );
        assert_eq!(
            effective_dates(None, None, Some(day(3, 5)), None),
            (Some(day(3, 5)), Some(day(3, 12)))
        );
        assert_eq!(
            effective_dates(None, None, None, Some(day(3, 20))),
            (None, Some(day(3, 20)))
        );
        assert_eq!(effective_dates(week, Some(0), None, None), (None, None));
    }

    #[test]
    fn monday_of_handles_sunday_and_month_change() {
        assert_eq!(
            monday_of(day(3, 1)),
            NaiveDate::from_ymd_opt(2026, 2, 23).unwrap()
        );
        assert_eq!(monday_of(day(3, 4)), day(3, 2));
    }

    #[test]
    fn late_message_uses_day_month_year() {
        assert_eq!(
            late_submission_message(day(3, 9)),
            "El plazo de entrega de esta práctica venció el 09/03/2026."
        );
    }
}
