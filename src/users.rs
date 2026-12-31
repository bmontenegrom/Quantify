use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use uuid::Uuid;

use crate::courses::course_staff_sql;
use crate::db::{hash_password, verify_password, VerifyResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Estudiante,
    Docente,
    Admin,
}

impl Role {
    /// Si el rol es personal docente (docente o admin).
    ///
    /// ```
    /// use quantify::users::Role;
    /// assert!(Role::Docente.is_staff());
    /// assert!(!Role::Estudiante.is_staff());
    /// ```
    pub fn is_staff(self) -> bool {
        matches!(self, Role::Docente | Role::Admin)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Estudiante => "estudiante",
            Role::Docente => "docente",
            Role::Admin => "admin",
        }
    }
}

impl std::str::FromStr for Role {
    type Err = ();

    /// Interpreta el rol tal como se guarda en la base.
    ///
    /// ```
    /// use quantify::users::Role;
    /// assert_eq!("docente".parse(), Ok(Role::Docente));
    /// assert!("rey".parse::<Role>().is_err());
    /// ```
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "estudiante" => Ok(Role::Estudiante),
            "docente" => Ok(Role::Docente),
            "admin" => Ok(Role::Admin),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct AuthUser {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub display_name: String,
    pub role: Role,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
}

impl AuthUser {
    /// La misma persona vista como estudiante de los cursos que cursa; un admin nunca lo es.
    ///
    /// ```
    /// use quantify::users::{AuthUser, Role};
    /// let user = |role| AuthUser {
    ///     id: "u".into(), username: "u".into(), email: None,
    ///     display_name: "U".into(), role, document: None,
    /// };
    /// assert_eq!(user(Role::Docente).as_student().role, Role::Estudiante);
    /// assert_eq!(user(Role::Admin).as_student().role, Role::Admin);
    /// ```
    pub fn as_student(&self) -> Self {
        let role = match self.role {
            Role::Docente => Role::Estudiante,
            role => role,
        };
        AuthUser {
            role,
            ..self.clone()
        }
    }
}

#[derive(Debug, Serialize, FromRow)]
pub struct MeUser {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub display_name: String,
    pub role: Role,
    pub must_change_password: bool,
    pub default_group_id: Option<String>,
    pub default_subgroup_number: Option<i64>,
    pub teaches: bool,
    pub takes: bool,
    #[sqlx(skip)]
    pub subgroups: std::collections::HashMap<String, i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProfileInput {
    pub display_name: String,
    pub email: String,
    #[serde(default)]
    pub default_group_id: Option<String>,
    #[serde(default)]
    pub default_subgroup_number: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CreateUser {
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct ResetPassword {
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUser {
    pub email: String,
    pub display_name: String,
    pub role: String,
    #[serde(default)]
    pub document: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ChangePassword {
    pub current_password: String,
    pub new_password: String,
}

/// La cédula con solo sus dígitos, si tiene entre 6 y 9 y fuera de ellos solo puntos, guiones o espacios.
///
/// ```
/// assert_eq!(quantify::users::normalize_document("1.234.567-8").as_deref(), Some("12345678"));
/// assert_eq!(quantify::users::normalize_document("12345678X"), None);
/// ```
pub fn normalize_document(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if !raw
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | ' '))
    {
        return None;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    (6..=9).contains(&digits.len()).then_some(digits)
}

/// El nombre en minúsculas con mayúscula al inicio de cada palabra.
///
/// ```
/// assert_eq!(quantify::users::title_case("PÉREZ  GONZÁLEZ, MARÍA"), "Pérez González, María");
/// ```
pub fn title_case(name: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphabetic();
    }
    out
}

pub async fn complete_first_login(
    pool: &SqlitePool,
    user_id: &str,
    session_token: &str,
    email: &str,
    new_password: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    let result = sqlx::query(
        "UPDATE users SET username = ?2, email = ?2, password_hash = ?3, must_change_password = 0 \
         WHERE id = ?1 AND must_change_password = 1",
    )
    .bind(user_id)
    .bind(email.trim().to_lowercase())
    .bind(hash_password(new_password))
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM sessions WHERE user_id = ?1 AND token <> ?2")
        .bind(user_id)
        .bind(session_token)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn manages_any_course(pool: &SqlitePool, user: &AuthUser) -> anyhow::Result<bool> {
    if user.role == crate::users::Role::Admin {
        return Ok(true);
    }
    if user.role != crate::users::Role::Docente {
        return Ok(false);
    }
    let (manages,): (bool,) = sqlx::query_as(concat!(
        "SELECT EXISTS (SELECT 1 FROM institute_staff WHERE user_id = ?1 AND manager = 1) \
         OR EXISTS (SELECT 1 FROM course_staff cs WHERE cs.user_id = ?1 AND cs.manager = 1 AND ",
        course_staff_sql!("cs.course_id", "?1"),
        ")"
    ))
    .bind(&user.id)
    .fetch_one(pool)
    .await?;
    Ok(manages)
}

pub async fn users(pool: &SqlitePool) -> anyhow::Result<Vec<AuthUser>> {
    Ok(sqlx::query_as::<_, AuthUser>(
        "SELECT id, username, email, display_name, role, document FROM users ORDER BY role, display_name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn assignable_teachers(
    pool: &SqlitePool,
    user: &AuthUser,
) -> anyhow::Result<Vec<AuthUser>> {
    if !manages_any_course(pool, user).await? {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as::<_, AuthUser>(
        "SELECT id, username, email, display_name, role FROM users WHERE role = 'docente' ORDER BY display_name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn students_for_staff(
    pool: &SqlitePool,
    staff: &AuthUser,
) -> anyhow::Result<Vec<AuthUser>> {
    if staff.role == crate::users::Role::Admin {
        return students(pool).await;
    }
    Ok(sqlx::query_as::<_, AuthUser>(concat!(
        r#"
        SELECT u.id, u.username, u.email, u.display_name, u.role
        FROM users u
        WHERE u.role = 'estudiante'
          AND (
            NOT EXISTS (SELECT 1 FROM course_members cm WHERE cm.user_id = u.id)
            OR EXISTS (
                SELECT 1 FROM course_members cm
                WHERE cm.user_id = u.id AND "#,
        course_staff_sql!("cm.course_id", "?1"),
        r#"
            )
          )
        ORDER BY u.display_name
        "#,
    ))
    .bind(&staff.id)
    .fetch_all(pool)
    .await?)
}

pub async fn student_directory(
    pool: &SqlitePool,
    staff: &AuthUser,
    every_student: bool,
) -> anyhow::Result<Vec<AuthUser>> {
    let mut people = sqlx::query_as::<_, AuthUser>(concat!(
        r#"
        SELECT u.id, u.username, u.email, u.display_name, u.role, u.document
        FROM users u
        WHERE (u.role = 'estudiante' AND ?2)
           OR (u.role <> 'admin' AND EXISTS (
                SELECT 1 FROM course_members cm
                WHERE cm.user_id = u.id AND "#,
        course_staff_sql!("cm.course_id", "?1"),
        r#"
           ))
        ORDER BY u.display_name
        "#,
    ))
    .bind(&staff.id)
    .bind(every_student)
    .fetch_all(pool)
    .await?;
    if staff.role != Role::Admin {
        people.iter_mut().for_each(|person| person.document = None);
    }
    Ok(people)
}

pub async fn students(pool: &SqlitePool) -> anyhow::Result<Vec<AuthUser>> {
    Ok(sqlx::query_as::<_, AuthUser>(
        "SELECT id, username, email, display_name, role, document FROM users WHERE role = 'estudiante' ORDER BY display_name",
    )
    .fetch_all(pool)
    .await?)
}

pub async fn create_user(pool: &SqlitePool, input: CreateUser) -> anyhow::Result<AuthUser> {
    let id = Uuid::new_v4().to_string();
    let email = input.email.trim().to_lowercase();
    sqlx::query(
        r#"
        INSERT INTO users (id, username, email, display_name, role, password_hash, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#,
    )
    .bind(&id)
    .bind(&email)
    .bind(&email)
    .bind(input.display_name.trim())
    .bind(input.role.trim())
    .bind(hash_password(&input.password))
    .bind(Utc::now())
    .execute(pool)
    .await?;

    Ok(sqlx::query_as::<_, AuthUser>(
        "SELECT id, username, email, display_name, role FROM users WHERE id = ?1",
    )
    .bind(id)
    .fetch_one(pool)
    .await?)
}

pub async fn reset_password(
    pool: &SqlitePool,
    user_id: &str,
    input: ResetPassword,
    keep_session: &str,
) -> anyhow::Result<bool> {
    let mut tx = crate::db::begin_write(pool).await?;
    let result = sqlx::query("UPDATE users SET password_hash = ?2 WHERE id = ?1")
        .bind(user_id)
        .bind(hash_password(&input.password))
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ?1 AND token <> ?2")
        .bind(user_id)
        .bind(keep_session)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result.rows_affected() > 0)
}

pub async fn update_own_profile(
    conn: &mut SqliteConnection,
    user_id: &str,
    email: &str,
    display_name: &str,
) -> anyhow::Result<bool> {
    let email = email.trim().to_lowercase();
    let result =
        sqlx::query("UPDATE users SET username = ?2, email = ?2, display_name = ?3 WHERE id = ?1")
            .bind(user_id)
            .bind(&email)
            .bind(display_name.trim())
            .execute(&mut *conn)
            .await?;
    Ok(result.rows_affected() > 0)
}

pub async fn update_user(
    conn: &mut SqliteConnection,
    user_id: &str,
    input: UpdateUser,
) -> anyhow::Result<Option<AuthUser>> {
    let email = input.email.trim().to_lowercase();
    let display_name = input.display_name.trim().to_string();
    let role = input.role.trim().to_string();

    let result = sqlx::query(
        r#"
        UPDATE users
        SET username = CASE WHEN ?2 = '' THEN id ELSE ?2 END,
            email = NULLIF(?2, ''),
            display_name = ?3,
            role = ?4,
            document = CASE WHEN ?5 THEN NULLIF(?6, '') ELSE document END
        WHERE id = ?1
        "#,
    )
    .bind(user_id)
    .bind(&email)
    .bind(&display_name)
    .bind(&role)
    .bind(input.document.is_some())
    .bind(input.document.as_deref().unwrap_or_default())
    .execute(&mut *conn)
    .await?;

    if result.rows_affected() == 0 {
        return Ok(None);
    }
    if role != Role::Docente.as_str() {
        for sql in [
            "DELETE FROM course_staff WHERE user_id = ?1",
            "DELETE FROM institute_staff WHERE user_id = ?1",
        ] {
            sqlx::query(sql).bind(user_id).execute(&mut *conn).await?;
        }
    }

    Ok(Some(
        sqlx::query_as::<_, AuthUser>(
            "SELECT id, username, email, display_name, role, document FROM users WHERE id = ?1",
        )
        .bind(user_id)
        .fetch_one(&mut *conn)
        .await?,
    ))
}

pub async fn is_last_admin(conn: &mut SqliteConnection, user_id: &str) -> anyhow::Result<bool> {
    let (last,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND role = 'admin') \
         AND (SELECT COUNT(*) FROM users WHERE role = 'admin') = 1",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(last)
}

pub async fn user_role(pool: &SqlitePool, user_id: &str) -> anyhow::Result<Option<Role>> {
    let role: Option<(Role,)> = sqlx::query_as("SELECT role FROM users WHERE id = ?1")
        .bind(user_id)
        .fetch_optional(pool)
        .await?;
    Ok(role.map(|(role,)| role))
}

pub async fn change_password(
    pool: &SqlitePool,
    user_id: &str,
    input: ChangePassword,
) -> anyhow::Result<bool> {
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?1")
            .bind(user_id)
            .fetch_optional(pool)
            .await?;

    let Some(stored_hash) = stored else {
        return Ok(false);
    };

    if matches!(
        verify_password(&input.current_password, &stored_hash),
        VerifyResult::Invalid
    ) {
        return Ok(false);
    }

    sqlx::query("UPDATE users SET password_hash = ?2 WHERE id = ?1")
        .bind(user_id)
        .bind(hash_password(&input.new_password))
        .execute(pool)
        .await?;

    sqlx::query("DELETE FROM sessions WHERE user_id = ?1")
        .bind(user_id)
        .execute(pool)
        .await?;

    Ok(true)
}

pub async fn me_user(pool: &SqlitePool, user_id: &str) -> anyhow::Result<Option<MeUser>> {
    let Some(mut me) = me_row(pool, user_id).await? else {
        return Ok(None);
    };
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT group_id, subgroup_number FROM group_members \
         WHERE user_id = ?1 AND subgroup_number IS NOT NULL",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    me.subgroups = rows.into_iter().collect();
    Ok(Some(me))
}

async fn me_row(pool: &SqlitePool, user_id: &str) -> anyhow::Result<Option<MeUser>> {
    Ok(sqlx::query_as::<_, MeUser>(concat!(
        r#"
        SELECT u.id, u.username, u.email, u.display_name, u.role,
               u.must_change_password, u.default_group_id,
               gm.subgroup_number AS default_subgroup_number,
               u.role = 'estudiante' OR (u.role = 'docente'
                   AND EXISTS (SELECT 1 FROM course_members cm WHERE cm.user_id = u.id)) AS takes,
               u.role = 'admin' OR (u.role = 'docente' AND (
                   NOT EXISTS (SELECT 1 FROM course_members cm
                       JOIN courses c ON c.id = cm.course_id AND c.active = 1
                       WHERE cm.user_id = u.id)
                   OR EXISTS (SELECT 1 FROM institute_staff i WHERE i.user_id = u.id AND i.manager = 1)
                   OR EXISTS (SELECT 1 FROM courses c WHERE "#,
        course_staff_sql!("c.id", "u.id"),
        r#"))) AS teaches
        FROM users u
        LEFT JOIN group_members gm
            ON gm.user_id = u.id AND gm.group_id = u.default_group_id
        WHERE u.id = ?1
        "#,
    ))
    .bind(user_id)
    .fetch_optional(pool)
    .await?)
}

pub async fn set_user_default_group(
    conn: &mut SqliteConnection,
    user_id: &str,
    group_id: &str,
) -> anyhow::Result<Option<()>> {
    let updated = sqlx::query(
        r#"
        UPDATE users SET default_group_id = ?1
        WHERE id = ?2
          AND EXISTS (SELECT 1 FROM group_members WHERE group_id = ?1 AND user_id = ?2)
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok((updated > 0).then_some(()))
}

pub async fn clear_user_default_group(
    conn: &mut SqliteConnection,
    user_id: &str,
) -> anyhow::Result<()> {
    sqlx::query("UPDATE users SET default_group_id = NULL WHERE id = ?1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn set_user_default_subgroup(
    conn: &mut SqliteConnection,
    user_id: &str,
    group_id: &str,
    subgroup_number: Option<i64>,
) -> anyhow::Result<SubgroupChoice> {
    let current: Option<(Option<i64>,)> = sqlx::query_as(
        "SELECT subgroup_number FROM group_members WHERE group_id = ?1 AND user_id = ?2",
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    match current {
        None => return Ok(SubgroupChoice::Unavailable),
        Some((Some(chosen),)) if subgroup_number.is_some_and(|n| n != chosen) => {
            return Ok(SubgroupChoice::Locked(chosen))
        }
        Some((Some(_),)) => return Ok(SubgroupChoice::Saved),
        Some((None,)) if subgroup_number.is_none() => return Ok(SubgroupChoice::Saved),
        Some((None,)) => {}
    }
    crate::courses::ensure_group_open_for_student(conn, group_id).await?;
    let updated = sqlx::query(
        r#"
        UPDATE group_members SET subgroup_number = ?3
        WHERE group_id = ?1 AND user_id = ?2 AND subgroup_number IS NULL
          AND ?3 BETWEEN 1 AND (SELECT subgroup_count FROM lab_groups WHERE id = ?1)
        "#,
    )
    .bind(group_id)
    .bind(user_id)
    .bind(subgroup_number)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if updated == 0 {
        return Ok(SubgroupChoice::Unavailable);
    }
    crate::courses::drop_own_picks(conn, group_id, user_id).await?;
    Ok(SubgroupChoice::Saved)
}

#[derive(Debug, PartialEq)]
pub enum SubgroupChoice {
    Saved,
    Unavailable,
    Locked(i64),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{migrate, seed_academic, seed_users};
    use crate::sessions::{login, user_by_session, LoginRequest};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::str::FromStr;
    use tempfile::TempDir;

    const TEACHER: &str = "docente@quantify.local";
    const STUDENT: &str = "estudiante@quantify.local";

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
    async fn create_user_lowercases_email() {
        let (pool, _dir) = pool().await;
        let u = create_user(
            &pool,
            CreateUser {
                email: "  UPPER@TEST.LOCAL  ".into(),
                display_name: "Upper Test".into(),
                role: "estudiante".into(),
                password: "pw".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(u.email.as_deref(), Some("upper@test.local"));
        assert_eq!(u.username, "upper@test.local");
    }

    #[tokio::test]
    async fn reset_password_changes_login() {
        let (pool, _dir) = seeded().await;
        let user = find_user(&pool, TEACHER).await;
        let ok = reset_password(
            &pool,
            &user.id,
            ResetPassword {
                password: "nuevaclave".into(),
            },
            "",
        )
        .await
        .unwrap();
        assert!(ok);
        let session = login(
            &pool,
            LoginRequest {
                email: Some(TEACHER.into()),
                username: None,
                password: "nuevaclave".into(),
            },
        )
        .await
        .unwrap();
        assert!(session.is_some());

        let missing = reset_password(
            &pool,
            "id-inexistente",
            ResetPassword {
                password: "x12345678".into(),
            },
            "",
        )
        .await
        .unwrap();
        assert!(
            !missing,
            "reset sobre un usuario inexistente debe devolver false"
        );
    }

    #[tokio::test]
    async fn update_user_changes_fields_and_handles_missing() {
        let (pool, _dir) = seeded().await;
        let user = find_user(&pool, TEACHER).await;
        let updated = update_user(
            &mut pool.acquire().await.unwrap(),
            &user.id,
            UpdateUser {
                email: "nuevo@test.local".into(),
                display_name: "Nuevo Nombre".into(),
                role: "estudiante".into(),
                document: None,
            },
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(updated.email.as_deref(), Some("nuevo@test.local"));
        assert_eq!(updated.display_name, "Nuevo Nombre");
        assert_eq!(updated.role, Role::Estudiante);

        let not_found = update_user(
            &mut pool.acquire().await.unwrap(),
            "id-inexistente",
            UpdateUser {
                email: "x@x.com".into(),
                display_name: "X".into(),
                role: "estudiante".into(),
                document: None,
            },
        )
        .await
        .unwrap();
        assert!(not_found.is_none());
    }

    #[tokio::test]
    async fn is_last_admin_only_for_the_only_admin() {
        let (pool, _dir) = seeded().await;
        let admin = find_user(&pool, "admin@quantify.local").await;
        let teacher = find_user(&pool, TEACHER).await;
        assert!(is_last_admin(&mut pool.acquire().await.unwrap(), &admin.id)
            .await
            .unwrap());
        assert!(
            !is_last_admin(&mut pool.acquire().await.unwrap(), &teacher.id)
                .await
                .unwrap()
        );

        sqlx::query("UPDATE users SET role = 'admin' WHERE id = ?1")
            .bind(&teacher.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(
            !is_last_admin(&mut pool.acquire().await.unwrap(), &admin.id)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn change_password_validates_current_and_clears_sessions() {
        let (pool, _dir) = seeded().await;
        let user = find_user(&pool, TEACHER).await;

        let (token, _) = login(
            &pool,
            LoginRequest {
                email: Some(TEACHER.into()),
                username: None,
                password: "docente123".into(),
            },
        )
        .await
        .unwrap()
        .unwrap();

        let wrong = change_password(
            &pool,
            &user.id,
            ChangePassword {
                current_password: "incorrecta".into(),
                new_password: "nueva".into(),
            },
        )
        .await
        .unwrap();
        assert!(!wrong);
        assert!(
            user_by_session(&pool, &token).await.unwrap().is_some(),
            "sesión debe seguir activa tras intento fallido"
        );

        let ok = change_password(
            &pool,
            &user.id,
            ChangePassword {
                current_password: "docente123".into(),
                new_password: "clave_nueva".into(),
            },
        )
        .await
        .unwrap();
        assert!(ok);
        assert!(
            user_by_session(&pool, &token).await.unwrap().is_none(),
            "sesión debe invalidarse tras cambio de contraseña"
        );
    }

    #[tokio::test]
    async fn students_lists_only_estudiantes() {
        let (pool, _dir) = seeded().await;
        let all = users(&pool).await.unwrap();
        let studs = students(&pool).await.unwrap();
        let expected: Vec<_> = all
            .iter()
            .filter(|u| u.role == crate::users::Role::Estudiante)
            .map(|u| u.id.clone())
            .collect();
        let got: Vec<_> = studs.iter().map(|u| u.id.clone()).collect();
        assert_eq!(
            got, expected,
            "students() debe devolver exactamente los usuarios con rol 'estudiante'"
        );
        assert!(studs
            .iter()
            .all(|u| u.role == crate::users::Role::Estudiante));
        assert!(
            all.len() > studs.len(),
            "debe haber al menos un usuario no-estudiante en el seed"
        );
        assert_eq!(studs.len(), 1);
        assert_eq!(studs[0].email.as_deref(), Some(STUDENT));
    }
}
