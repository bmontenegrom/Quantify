use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use std::{
    collections::{HashMap, HashSet},
    env,
    path::PathBuf,
    sync::Mutex,
};
use uuid::Uuid;

pub use crate::courses::*;
pub use crate::sessions::*;
pub use crate::submissions::*;
pub use crate::users::*;

mod password;
mod schema;

#[allow(unused_imports)]
pub(crate) use password::{
    digest_password, hash_password, verify_password, VerifyResult, MIN_PASSWORD_LEN,
};
pub(crate) use schema::assign_default_institute;
pub use schema::migrate;
pub(crate) use schema::DISPLAY_SYMBOL_TABLES;

pub const MAX_LOGIN_ATTEMPTS: u8 = 5;
pub const MAX_LOGIN_ATTEMPTS_PER_IP: u8 = 30;
pub const LOGIN_BLOCK_MINUTES: i64 = 15;

#[derive(Debug, Default)]
pub struct AttemptInfo {
    pub count: u8,
    pub blocked_until: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub window_start: Option<DateTime<Utc>>,
}

impl AttemptInfo {
    /// Indica si el email está bloqueado en el instante `now`. Si el bloqueo ya
    ///
    /// ```
    /// use chrono::{Duration, Utc};
    /// use quantify::db::AttemptInfo;
    /// let now = Utc::now();
    /// let mut info = AttemptInfo::default();
    /// // Sin bloqueo: nunca está bloqueado.
    /// assert!(!info.is_blocked(now));
    /// // Bloqueo vigente.
    /// info.blocked_until = Some(now + Duration::minutes(15));
    /// info.count = 5;
    /// assert!(info.is_blocked(now));
    /// // Bloqueo expirado: se resetea y deja de estar bloqueado.
    /// assert!(!info.is_blocked(now + Duration::minutes(16)));
    /// assert_eq!(info.count, 0);
    /// ```
    pub fn is_blocked(&mut self, now: DateTime<Utc>) -> bool {
        match self.blocked_until {
            Some(until) if until > now => true,
            Some(_) => {
                self.blocked_until = None;
                self.count = 0;
                false
            }
            None => false,
        }
    }

    /// Registra un intento fallido en `now`; al alcanzar [`MAX_LOGIN_ATTEMPTS`] activa
    ///
    /// ```
    /// use chrono::Utc;
    /// use quantify::db::{AttemptInfo, MAX_LOGIN_ATTEMPTS};
    /// let now = Utc::now();
    /// let mut info = AttemptInfo::default();
    /// for _ in 0..MAX_LOGIN_ATTEMPTS - 1 {
    ///     info.register_failure(now);
    ///     assert!(info.blocked_until.is_none());
    /// }
    /// info.register_failure(now);
    /// assert!(info.blocked_until.is_some());
    /// ```
    pub fn register_failure(&mut self, now: DateTime<Utc>) {
        self.register_failure_up_to(now, MAX_LOGIN_ATTEMPTS);
    }

    /// Registra un intento fallido y bloquea al llegar a `max`.
    ///
    /// ```
    /// let now = chrono::Utc::now();
    /// let mut info = quantify::db::AttemptInfo::default();
    /// info.register_failure_up_to(now, 1);
    /// assert!(info.blocked_until.is_some());
    /// ```
    pub fn register_failure_up_to(&mut self, now: DateTime<Utc>, max: u8) {
        let window = chrono::Duration::minutes(LOGIN_BLOCK_MINUTES);
        if self.window_start.is_none_or(|start| now - start >= window) {
            self.window_start = Some(now);
            self.count = 0;
        }
        self.count = self.count.saturating_add(1);
        self.last_seen = Some(now);
        if self.count >= max {
            self.blocked_until = Some(now + chrono::Duration::minutes(LOGIN_BLOCK_MINUTES));
        }
    }

    /// Devuelve un intento contado por adelantado que terminó bien.
    ///
    /// ```
    /// let now = chrono::Utc::now();
    /// let mut info = quantify::db::AttemptInfo::default();
    /// info.register_failure_up_to(now, 1);
    /// info.release(1);
    /// assert_eq!((info.count, info.blocked_until), (0, None));
    /// ```
    pub fn release(&mut self, max: u8) {
        self.count = self.count.saturating_sub(1);
        if self.count < max {
            self.blocked_until = None;
        }
    }
}

/// Elimina del mapa de rate-limiting las entradas inactivas: sin bloqueo vigente y
///
/// ```
/// use std::collections::HashMap;
/// use chrono::{Duration, Utc};
/// use quantify::db::{purge_expired_attempts, AttemptInfo};
/// let now = Utc::now();
/// let mut map = HashMap::new();
/// // Entrada vieja e inactiva → se purga.
/// map.insert("viejo@x".to_string(), AttemptInfo {
///     count: 1,
///     blocked_until: None,
///     last_seen: Some(now - Duration::minutes(20)),
///     ..Default::default()
/// });
/// // Entrada con bloqueo vigente → se conserva.
/// map.insert("bloqueado@x".to_string(), AttemptInfo {
///     count: 5,
///     blocked_until: Some(now + Duration::minutes(10)),
///     last_seen: Some(now - Duration::minutes(1)),
///     ..Default::default()
/// });
/// purge_expired_attempts(&mut map, now);
/// assert!(!map.contains_key("viejo@x"));
/// assert!(map.contains_key("bloqueado@x"));
/// ```
pub fn purge_expired_attempts(map: &mut HashMap<String, AttemptInfo>, now: DateTime<Utc>) {
    let window = chrono::Duration::minutes(LOGIN_BLOCK_MINUTES);
    map.retain(|_, info| {
        let blocked = info.blocked_until.map(|until| until > now).unwrap_or(false);
        let recent = info
            .last_seen
            .map(|seen| now - seen < window)
            .unwrap_or(false);
        blocked || recent
    });
}

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub upload_dir: PathBuf,
    pub secret_key: String,
    pub secure_cookies: bool,
    pub trust_proxy: bool,
    pub login_attempts: std::sync::Arc<Mutex<HashMap<String, AttemptInfo>>>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct Practice {
    pub id: String,
    pub name: String,
    pub description: String,
    pub analysis_kind: Option<String>,
    pub status: String,
    pub institute_id: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub taken: bool,
}

pub(crate) const PRACTICE_COLS: &str = "id, name, description, analysis_kind, status, institute_id";

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(default)]
pub struct PracticeQuantity {
    pub id: String,
    pub practice_id: String,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    #[serde(default = "default_true")]
    pub repeated: bool,
    pub quantity: Option<String>,
    pub position: i64,
    pub is_given: bool,
    pub replicas_per_point: Option<i64>,
    #[serde(default = "default_true")]
    pub per_point: bool,
    #[serde(default = "default_true")]
    pub has_uncertainty: bool,
    pub optional: bool,
    #[sqlx(default)]
    pub default_value: Option<f64>,
    #[sqlx(default)]
    pub slot_count: Option<i64>,
    pub label_mode: String,
    pub input_widget: String,
    #[sqlx(default)]
    pub per_determination: bool,
    #[sqlx(default)]
    pub fixed: bool,
    #[sqlx(default)]
    pub default_u: Option<f64>,
    #[serde(default = "default_k")]
    pub given_k: f64,
}

fn default_k() -> f64 {
    crate::uncertainty::DEFAULT_K
}

impl Default for PracticeQuantity {
    /// Como el derive, con la U dada expandida con k = 2.
    ///
    /// ```
    /// let q = quantify::db::PracticeQuantity::default();
    /// assert!(q.given_k == 2.0 && !q.has_uncertainty);
    /// ```
    fn default() -> Self {
        Self {
            id: String::new(),
            practice_id: String::new(),
            symbol: String::new(),
            name: String::new(),
            unit: String::new(),
            repeated: false,
            quantity: None,
            position: 0,
            is_given: false,
            replicas_per_point: None,
            per_point: false,
            has_uncertainty: false,
            optional: false,
            default_value: None,
            slot_count: None,
            label_mode: String::new(),
            input_widget: String::new(),
            per_determination: false,
            fixed: false,
            default_u: None,
            given_k: default_k(),
        }
    }
}

impl PracticeQuantity {
    /// Una magnitud medida en cada punto de la serie (por punto y no dato).
    ///
    /// ```
    /// let q = quantify::db::PracticeQuantity { per_point: true, is_given: true, ..Default::default() };
    /// assert!(!q.measured_per_point());
    /// ```
    pub fn measured_per_point(&self) -> bool {
        self.per_point && !self.is_given
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
#[serde(default)]
pub struct PracticeResult {
    pub id: String,
    pub practice_id: String,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    pub position: i64,
    pub tolerance: Option<f64>,
    pub is_final: bool,
    #[serde(default = "default_true")]
    pub has_uncertainty: bool,
    pub compare_with: String,
    #[serde(default = "two_tails")]
    pub tails: String,
    pub tolerance_u: Option<f64>,
}

fn two_tails() -> String {
    "dos".into()
}

impl Default for PracticeResult {
    fn default() -> Self {
        Self {
            id: String::new(),
            practice_id: String::new(),
            symbol: String::new(),
            name: String::new(),
            unit: String::new(),
            formula: String::new(),
            position: 0,
            tolerance: None,
            is_final: false,
            has_uncertainty: false,
            compare_with: String::new(),
            tails: two_tails(),
            tolerance_u: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Instrument {
    pub id: String,
    pub course_id: String,
    pub name: String,
    pub kind: String,
    pub quantity: String,
    pub unit: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct InstrumentScale {
    pub id: String,
    pub instrument_id: String,
    pub label: String,
    pub full_scale: Option<f64>,
    pub step: f64,
    pub appreciation: Option<f64>,
    pub internal_res: Option<f64>,
    pub internal_res_u: Option<f64>,
    pub b_model: String,
    pub spec_pct_reading: Option<f64>,
    pub spec_step_coeff: Option<f64>,
    pub spec_fixed: Option<f64>,
    pub u_cal_pct: f64,
    pub u_cal_fixed: f64,
    pub unit: String,
    pub position: i64,
}

pub async fn begin_write(
    pool: &SqlitePool,
) -> sqlx::Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    #[allow(clippy::disallowed_methods)]
    pool.begin_with("BEGIN IMMEDIATE").await
}

pub async fn begin_read(
    pool: &SqlitePool,
) -> sqlx::Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
    #[allow(clippy::disallowed_methods)]
    pool.begin().await
}

pub async fn next_position(
    conn: &mut sqlx::SqliteConnection,
    table: &str,
    scope_col: &str,
    scope_val: &str,
) -> anyhow::Result<i64> {
    let query =
        format!("SELECT COALESCE(MAX(position), 0) + 1 FROM {table} WHERE {scope_col} = ?1");
    let position: (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(scope_val)
        .fetch_one(&mut *conn)
        .await?;
    Ok(position.0)
}

pub async fn run_startup_seeds(
    pool: &SqlitePool,
    demo_data: bool,
    admin_password: Option<String>,
) -> anyhow::Result<()> {
    let imported = crate::practices::seed_library(pool).await?;
    seed_course(pool, imported).await?;
    crate::instruments::seed_instruments(pool, TEST_COURSE_ID).await?;
    seed_initial_accounts(pool, demo_data, admin_password).await
}

async fn seed_initial_accounts(
    pool: &SqlitePool,
    demo_data: bool,
    admin_password: Option<String>,
) -> anyhow::Result<()> {
    let (has_users,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM users)")
        .fetch_one(pool)
        .await?;
    if has_users {
        if demo_data {
            tracing::info!("SEED_DEMO_DATA se ignora: la base ya tiene usuarios");
        }
        return Ok(());
    }
    let admin = admin_account(demo_data, admin_password)?;
    let demo = demo_data.then(demo_accounts);
    let mut tx = crate::db::begin_write(pool).await?;
    insert_accounts(&mut tx, &[admin]).await?;
    if let Some(accounts) = &demo {
        insert_accounts(&mut tx, accounts).await?;
        enroll_test_student(&mut tx).await?;
        add_test_teacher_to_course(&mut tx).await?;
        insert_test_submissions(&mut tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

type SeedAccount = (&'static str, &'static str, crate::users::Role, String);

pub fn env_password(variable: &str) -> Option<String> {
    env::var(variable)
        .ok()
        .filter(|password| !password.trim().is_empty())
}

fn development_password(variable: &str, development_default: &str) -> String {
    tracing::warn!(
        "{variable} no está definida: la cuenta inicial usa la contraseña de desarrollo"
    );
    development_default.to_string()
}

fn admin_account(demo_data: bool, password: Option<String>) -> anyhow::Result<SeedAccount> {
    let password = match password {
        Some(password) if password.len() < MIN_PASSWORD_LEN => {
            anyhow::bail!("SEED_ADMIN_PASSWORD debe tener al menos {MIN_PASSWORD_LEN} caracteres.")
        }
        Some(password) => password,
        None if demo_data => development_password("SEED_ADMIN_PASSWORD", "admin123"),
        None => anyhow::bail!(
            "Definí SEED_ADMIN_PASSWORD: es la contraseña del admin inicial y es obligatoria \
             en una base nueva."
        ),
    };
    Ok((
        "admin@quantify.local",
        "Administrador",
        crate::users::Role::Admin,
        hash_password(&password),
    ))
}

fn demo_account(
    email: &'static str,
    display_name: &'static str,
    role: crate::users::Role,
    variable: &str,
    development_default: &str,
) -> SeedAccount {
    let password = env_password(variable)
        .unwrap_or_else(|| development_password(variable, development_default));
    (email, display_name, role, hash_password(&password))
}

fn demo_accounts() -> [SeedAccount; 2] {
    [
        demo_account(
            "docente@quantify.local",
            "Docente de prueba",
            crate::users::Role::Docente,
            "SEED_TEACHER_PASSWORD",
            "docente123",
        ),
        demo_account(
            "estudiante@quantify.local",
            "Estudiante de prueba",
            crate::users::Role::Estudiante,
            "SEED_STUDENT_PASSWORD",
            "estudiante123",
        ),
    ]
}

async fn insert_accounts(
    conn: &mut sqlx::SqliteConnection,
    accounts: &[SeedAccount],
) -> anyhow::Result<()> {
    for (email, display_name, role, password_hash) in accounts {
        sqlx::query(
            r#"
            INSERT INTO users (id, username, email, display_name, role, password_hash, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT DO NOTHING
            "#,
        )
        .bind(Uuid::new_v4().to_string())
        .bind(*email)
        .bind(*email)
        .bind(*display_name)
        .bind(*role)
        .bind(password_hash)
        .bind(Utc::now())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[cfg(test)]
pub async fn seed_users(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut accounts = vec![admin_account(true, None)?];
    accounts.extend(demo_accounts());
    let mut conn = pool.acquire().await?;
    insert_accounts(&mut conn, &accounts).await
}

const TEST_COURSE_ID: &str = "fisica-experimental-i-2026";
const TEST_GROUP_ID: &str = "fisica-exp-i-grupo-1";

async fn seed_course(pool: &SqlitePool, enable_library: bool) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO courses (id, name, term, active, created_at)
        VALUES (?1, 'Fisica Experimental I', '2026', 1, ?2)
        ON CONFLICT(id) DO NOTHING
        "#,
    )
    .bind(TEST_COURSE_ID)
    .bind(Utc::now())
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO lab_groups (id, course_id, name, subgroup_count, group_type, created_at)
        VALUES (?1, ?2, 'Grupo 1', 4, 'regular', ?3)
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(TEST_GROUP_ID)
    .bind(TEST_COURSE_ID)
    .bind(Utc::now())
    .execute(pool)
    .await?;

    let library = if enable_library {
        crate::practices::LIBRARY
    } else {
        &[]
    };
    for (practice, _) in library {
        sqlx::query(
            r#"
            INSERT INTO course_practices (course_id, practice_id, created_at)
            SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM practices WHERE id = ?2)
            ON CONFLICT(course_id, practice_id) DO NOTHING
            "#,
        )
        .bind(TEST_COURSE_ID)
        .bind(practice)
        .bind(Utc::now())
        .execute(pool)
        .await?;
    }

    assign_default_institute(pool).await
}

#[cfg(test)]
pub async fn seed_academic(pool: &SqlitePool) -> anyhow::Result<()> {
    seed_course(pool, true).await?;
    let mut conn = pool.acquire().await?;
    enroll_test_student(&mut conn).await?;
    add_test_teacher_to_course(&mut conn).await
}

async fn add_test_teacher_to_course(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        INSERT INTO course_staff (course_id, user_id, manager, created_at)
        SELECT ?1, id, 1, ?2 FROM users WHERE email = 'docente@quantify.local'
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(TEST_COURSE_ID)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"
        INSERT INTO institute_staff (institute_id, user_id, manager, created_at)
        SELECT c.institute_id, u.id, 0, ?2 FROM courses c, users u
        WHERE c.id = ?1 AND u.email = 'docente@quantify.local'
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(TEST_COURSE_ID)
    .bind(Utc::now())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn test_student_id(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<Option<String>> {
    let student: Option<(String,)> =
        sqlx::query_as("SELECT id FROM users WHERE email = 'estudiante@quantify.local'")
            .fetch_optional(&mut *conn)
            .await?;
    Ok(student.map(|(id,)| id))
}

async fn test_group_id(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<Option<String>> {
    let group: Option<(String,)> = sqlx::query_as("SELECT id FROM lab_groups WHERE id = ?1")
        .bind(TEST_GROUP_ID)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(group.map(|(id,)| id))
}

async fn enroll_test_student(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<()> {
    let Some(student_id) = test_student_id(conn).await? else {
        return Ok(());
    };
    enroll_in_course(conn, TEST_COURSE_ID, &student_id).await?;
    let Some(group_id) = test_group_id(conn).await? else {
        return Ok(());
    };
    crate::courses::join_group(conn, &group_id, &student_id).await
}

#[cfg(test)]
pub async fn seed_submissions(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut conn = pool.acquire().await?;
    insert_test_submissions(&mut conn).await
}

async fn insert_test_submissions(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<()> {
    let (has_submissions,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM submissions)")
        .fetch_one(&mut *conn)
        .await?;
    if has_submissions {
        return Ok(());
    }
    let Some(student_id) = test_student_id(conn).await? else {
        return Ok(());
    };
    let Some(group_id) = test_group_id(conn).await? else {
        return Ok(());
    };
    let now = Utc::now();

    let submissions: &[(&str, &str, &str)] = &[
        ("p1-estadistica", "pendiente", ""),
        ("p3-relajacion", "pendiente", ""),
    ];

    for (practice_id, status, teacher_comment) in submissions {
        let analysis_json = serde_json::json!({
            "quantities": [],
            "derived": [],
            "warnings": ["Entrega de prueba generada por seed — no contiene mediciones reales."]
        })
        .to_string();

        let score: Option<f64> = if *status == "aprobada" {
            Some(8.5)
        } else {
            None
        };
        let reviewed_at = if *status != "pendiente" {
            Some(now)
        } else {
            None
        };
        let comment = if teacher_comment.is_empty() {
            None
        } else {
            Some(*teacher_comment)
        };

        let submission_id = Uuid::new_v4().to_string();
        sqlx::query(
            r#"
            INSERT INTO submissions (
                id, student_name, group_name, course, practice_id, file_name, csv_path,
                analysis_json, status, submitted_at, submitted_by_user_id, course_id, group_id,
                entry_mode, score, teacher_comment, reviewed_at, practice_version_id
            )
            SELECT
                ?1, u.display_name, g.name, c.name, ?5,
                '(formulario)', '', ?6, ?7, ?8, u.id, c.id, g.id,
                'form', ?9, ?10, ?11,
                (SELECT current_version_id FROM practices WHERE id = ?5)
            FROM users u, lab_groups g, courses c
            WHERE u.id = ?2 AND g.id = ?3 AND c.id = ?4
            "#,
        )
        .bind(&submission_id)
        .bind(&student_id)
        .bind(&group_id)
        .bind(TEST_COURSE_ID)
        .bind(practice_id)
        .bind(&analysis_json)
        .bind(status)
        .bind(now)
        .bind(score)
        .bind(comment)
        .bind(reviewed_at)
        .execute(&mut *conn)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at)
            VALUES (?1, ?2, 'owner', 'accepted', ?3, ?3)
            ON CONFLICT(submission_id, user_id) DO NOTHING
            "#,
        )
        .bind(&submission_id)
        .bind(&student_id)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }

    Ok(())
}

pub async fn practices(pool: &SqlitePool) -> anyhow::Result<Vec<Practice>> {
    let rows = sqlx::query_as::<_, Practice>(sqlx::AssertSqlSafe(format!(
        "SELECT {PRACTICE_COLS} FROM practices ORDER BY name"
    )))
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn practices_for_user(
    pool: &SqlitePool,
    user: &crate::users::AuthUser,
) -> anyhow::Result<Vec<Practice>> {
    let mut all = practices(pool).await?;
    if !user.role.is_staff() {
        let visible = student_practice_ids(pool, &user.id).await?;
        all.retain(|p| p.status == "publicada" && visible.contains(&p.id));
    } else if user.role != crate::users::Role::Admin {
        let visible = crate::courses::visible_institutes(pool, user).await?;
        all.retain(|p| {
            p.institute_id
                .as_ref()
                .is_some_and(|id| visible.contains(id))
        });
        let taken = taken_practice_ids(pool, &user.id).await?;
        for practice in &mut all {
            practice.taken = taken.contains(&practice.id);
        }
    }
    Ok(all)
}

macro_rules! taken_practice_ids_sql {
    () => {
        "SELECT cp.practice_id FROM course_practices cp \
         JOIN course_members cm ON cm.course_id = cp.course_id \
         JOIN courses c ON c.id = cp.course_id AND c.active = 1 \
         WHERE cm.user_id = ?1 AND cp.enabled = TRUE"
    };
}

macro_rules! student_practice_ids_sql {
    () => {
        concat!(
            taken_practice_ids_sql!(),
            " UNION SELECT s.practice_id FROM submissions s \
         JOIN report_members rm ON rm.submission_id = s.id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE rm.user_id = ?1 AND rm.status = 'accepted' AND ",
            crate::courses::course_student_sql!("COALESCE(s.course_id, g.course_id)", "?1")
        )
    };
}

pub async fn student_practice_ids(
    pool: &SqlitePool,
    user_id: &str,
) -> anyhow::Result<HashSet<String>> {
    let ids: Vec<String> = sqlx::query_scalar(student_practice_ids_sql!())
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().collect())
}

pub async fn taken_practice_ids(
    pool: &SqlitePool,
    user_id: &str,
) -> anyhow::Result<HashSet<String>> {
    let ids: Vec<String> = sqlx::query_scalar(taken_practice_ids_sql!())
        .bind(user_id)
        .fetch_all(pool)
        .await?;
    Ok(ids.into_iter().collect())
}

pub async fn student_sees_practice(
    pool: &SqlitePool,
    user_id: &str,
    practice_id: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(concat!(
        "SELECT EXISTS(SELECT 1 FROM (",
        student_practice_ids_sql!(),
        ") v WHERE v.practice_id = ?2)"
    ))
    .bind(user_id)
    .bind(practice_id)
    .fetch_one(pool)
    .await?)
}

pub(crate) fn clean_zero(value: f64) -> f64 {
    if value.abs() < 1e-9 {
        0.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::str::FromStr;
    use tempfile::TempDir;

    #[test]
    fn rate_limit_blocks_after_max_attempts() {
        let now = Utc::now();
        let mut info = AttemptInfo::default();
        for _ in 0..MAX_LOGIN_ATTEMPTS - 1 {
            info.register_failure(now);
            assert!(!info.is_blocked(now));
        }
        info.register_failure(now);
        assert!(info.is_blocked(now));
    }

    #[test]
    fn rate_limit_resets_after_block_expires() {
        let now = Utc::now();
        let mut info = AttemptInfo::default();
        for _ in 0..MAX_LOGIN_ATTEMPTS {
            info.register_failure(now);
        }
        assert!(info.is_blocked(now));
        let later = now + Duration::minutes(LOGIN_BLOCK_MINUTES + 1);
        assert!(!info.is_blocked(later));
        assert_eq!(info.count, 0);
        assert!(info.blocked_until.is_none());
        info.register_failure(later);
        assert!(!info.is_blocked(later));
    }

    #[test]
    fn purge_keeps_blocked_and_recent_drops_stale() {
        let now = Utc::now();
        let mut map = HashMap::new();
        map.insert(
            "stale@x".to_string(),
            AttemptInfo {
                count: 2,
                blocked_until: None,
                last_seen: Some(now - Duration::minutes(LOGIN_BLOCK_MINUTES + 5)),
                ..Default::default()
            },
        );
        map.insert(
            "recent@x".to_string(),
            AttemptInfo {
                count: 1,
                blocked_until: None,
                last_seen: Some(now - Duration::minutes(1)),
                ..Default::default()
            },
        );
        map.insert(
            "blocked@x".to_string(),
            AttemptInfo {
                count: MAX_LOGIN_ATTEMPTS,
                blocked_until: Some(now + Duration::minutes(5)),
                last_seen: Some(now - Duration::minutes(LOGIN_BLOCK_MINUTES + 5)),
                ..Default::default()
            },
        );
        purge_expired_attempts(&mut map, now);
        assert!(!map.contains_key("stale@x"));
        assert!(map.contains_key("recent@x"));
        assert!(map.contains_key("blocked@x"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_writers_that_read_first_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite:{}", dir.path().join("t.db").to_string_lossy());
        let opts = SqliteConnectOptions::from_str(&url)
            .unwrap()
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE t (id TEXT, v INTEGER)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO t VALUES ('x', 0), ('y', 0)")
            .execute(&pool)
            .await
            .unwrap();
        let both_read = std::sync::Arc::new(tokio::sync::Barrier::new(2));
        let write = |id: &'static str| {
            let pool = pool.clone();
            let both_read = both_read.clone();
            async move {
                let mut tx = begin_write(&pool).await?;
                sqlx::query("SELECT v FROM t WHERE id = ?1")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
                let wait = std::time::Duration::from_millis(300);
                let _ = tokio::time::timeout(wait, both_read.wait()).await;
                sqlx::query("UPDATE t SET v = v + 1 WHERE id = ?1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await
            }
        };
        let (x, y) = tokio::join!(write("x"), write("y"));
        x.unwrap();
        y.unwrap();
    }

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
        users(pool)
            .await
            .unwrap()
            .into_iter()
            .find(|u| u.email.as_deref() == Some(email))
            .unwrap()
    }

    const STUDENT: &str = "estudiante@quantify.local";
    const COURSE: &str = "fisica-experimental-i-2026";
    const GROUP: &str = "fisica-exp-i-grupo-1";

    #[test]
    fn failures_older_than_the_window_do_not_add_up() {
        let start = Utc::now();
        let mut info = AttemptInfo::default();
        for i in 0..MAX_LOGIN_ATTEMPTS_PER_IP {
            let at = start + Duration::minutes(i64::from(i) * LOGIN_BLOCK_MINUTES);
            info.register_failure_up_to(at, 2);
            assert!(info.blocked_until.is_none(), "falla {i}");
        }
        info.register_failure_up_to(start + Duration::minutes(LOGIN_BLOCK_MINUTES * 29 + 1), 2);
        assert!(info.blocked_until.is_some());
    }

    #[tokio::test]
    async fn migrate_is_idempotent() {
        let (pool, _dir) = pool().await;
        migrate(&pool).await.unwrap();
    }

    #[tokio::test]
    async fn migrate_makes_existing_teachers_managers_of_existing_courses() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite:{}", dir.path().join("old.db").to_string_lossy());
        let opts = SqliteConnectOptions::from_str(&url)
            .unwrap()
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        for sql in [
            "CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, \
             display_name TEXT NOT NULL, role TEXT NOT NULL CHECK(role IN ('estudiante', 'docente', 'admin')), \
             password_hash TEXT NOT NULL, created_at TEXT NOT NULL)",
            "CREATE TABLE courses (id TEXT PRIMARY KEY, name TEXT NOT NULL, term TEXT NOT NULL, \
             active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL)",
            "INSERT INTO users VALUES ('d', 'docente', 'Docente', 'docente', 'x', '2026-01-01'), \
             ('e', 'estudiante', 'Estudiante', 'estudiante', 'x', '2026-01-01')",
            "INSERT INTO courses VALUES ('c', 'Curso', '2026', 1, '2026-01-01')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        migrate(&pool).await.unwrap();
        migrate(&pool).await.unwrap();

        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM course_staff WHERE course_id = 'c' AND user_id = 'd' AND manager = 1").await,
            1
        );
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM course_staff").await, 1);
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM institutes").await, 1);
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM courses WHERE institute_id = 'instituto'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM institute_staff WHERE user_id = 'd' AND manager = 0"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM institute_staff").await,
            1
        );
    }

    #[tokio::test]
    async fn migrate_groups_old_grade_components_into_categories_keeping_scores() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite:{}", dir.path().join("old.db").to_string_lossy());
        let opts = SqliteConnectOptions::from_str(&url)
            .unwrap()
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        for sql in [
            "CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE, \
             display_name TEXT NOT NULL, role TEXT NOT NULL CHECK(role IN ('estudiante', 'docente', 'admin')), \
             password_hash TEXT NOT NULL, created_at TEXT NOT NULL)",
            "CREATE TABLE courses (id TEXT PRIMARY KEY, name TEXT NOT NULL, term TEXT NOT NULL, \
             active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL)",
            "CREATE TABLE grade_components (id TEXT PRIMARY KEY, \
             course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE, \
             kind TEXT NOT NULL CHECK(kind IN ('pregunta', 'informe', 'parcial')), name TEXT NOT NULL, \
             max_points REAL NOT NULL, weight_points REAL NOT NULL, \
             position INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL)",
            "CREATE TABLE grade_scores (\
             component_id TEXT NOT NULL REFERENCES grade_components(id) ON DELETE CASCADE, \
             student_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
             raw_points REAL NOT NULL, comment TEXT, updated_at TEXT NOT NULL, \
             PRIMARY KEY(component_id, student_id))",
            "INSERT INTO users VALUES ('e', 'estudiante', 'Estudiante', 'estudiante', 'x', '2026-01-01')",
            "INSERT INTO courses VALUES ('c', 'Curso', '2026', 1, '2026-01-01')",
            "INSERT INTO grade_components VALUES \
             ('i1', 'c', 'informe', 'Informe 1', 10, 20, 1, '2026-01-01'), \
             ('i2', 'c', 'informe', 'Informe 2', 10, 30, 2, '2026-01-01'), \
             ('p1', 'c', 'parcial', 'Parcial 1', 100, 50, 3, '2026-01-01')",
            "INSERT INTO grade_scores VALUES ('i1', 'e', 5, 'bien', '2026-01-01'), \
             ('p1', 'e', 80, NULL, '2026-01-01')",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        migrate(&pool).await.unwrap();
        migrate(&pool).await.unwrap();

        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM grade_categories WHERE course_id = 'c' AND equal_items = 0 \
                 AND total_points IS NULL AND ((kind = 'informe' AND name = 'Informe' AND position = 2) \
                 OR (kind = 'parcial' AND name = 'Parcial' AND position = 3))"
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM grade_components gc JOIN grade_categories cat ON cat.id = gc.category_id \
                 WHERE (gc.id, cat.kind, gc.max_points, gc.weight_points, gc.position) IN \
                 (VALUES ('i1', 'informe', 10, 20, 1), ('i2', 'informe', 10, 30, 2), ('p1', 'parcial', 100, 50, 3))"
            )
            .await,
            3
        );
        sqlx::query("INSERT INTO course_members VALUES ('c', 'e', '2026-01-01')")
            .execute(&pool)
            .await
            .unwrap();
        let admin = AuthUser {
            id: "a".into(),
            username: "admin".into(),
            email: None,
            display_name: "Admin".into(),
            role: Role::Admin,
            document: None,
        };
        let book = gradebook_for_user(&pool, &admin).await.unwrap();
        let summary = &book[0].students[0];
        let normalized: Vec<(String, Option<f64>, f64)> = summary
            .scores
            .iter()
            .map(|s| (s.component_id.clone(), s.raw_points, s.normalized_points))
            .collect();
        assert_eq!(
            normalized,
            vec![
                ("i1".into(), Some(5.0), 10.0),
                ("i2".into(), None, 0.0),
                ("p1".into(), Some(80.0), 40.0),
            ]
        );
        assert_eq!(summary.scores[0].comment.as_deref(), Some("bien"));
        assert_eq!(summary.total_possible, 100.0);
        sqlx::query("DELETE FROM grade_categories")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM grade_scores").await, 0);
    }

    #[tokio::test]
    async fn migrate_drops_general_for_students_with_a_group() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        let general = "SELECT COUNT(*) FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id                        WHERE g.name = 'General' AND gm.user_id = ?1";
        let in_general = |pool: SqlitePool, id: String| async move {
            sqlx::query_scalar::<_, i64>(general)
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap()
        };
        assert_eq!(in_general(pool.clone(), student.id.clone()).await, 0);
        let mut conn = pool.acquire().await.unwrap();
        let general_id = crate::courses::ensure_default_group(&mut conn, TEST_COURSE_ID)
            .await
            .unwrap();
        sqlx::query("INSERT INTO group_members (group_id, user_id, created_at) VALUES (?1, ?2, '2026-01-01')")
            .bind(&general_id)
            .bind(&student.id)
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO submissions (id, student_name, group_name, course, practice_id, file_name, \
             csv_path, analysis_json, submitted_at, group_id) \
             VALUES ('en-general', 'x', 'General', 'x', 'p1-estadistica', 'x', 'x', '{}', 'x', ?1)",
        )
        .bind(&general_id)
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
             VALUES ('en-general', ?1, 'member', 'pending', '2026-01-01')",
        )
        .bind(&student.id)
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO practice_subgroup_assignments (course_id, practice_id, group_id, user_id,              subgroup_number, report_id, created_at, updated_at)              VALUES (?1, 'p1-estadistica', ?2, ?3, 1, 'en-general', 'x', 'x')",
        )
        .bind(TEST_COURSE_ID)
        .bind(&general_id)
        .bind(&student.id)
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);
        assert_eq!(in_general(pool.clone(), student.id.clone()).await, 1);
        migrate(&pool).await.unwrap();
        assert_eq!(in_general(pool.clone(), student.id.clone()).await, 0);
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM report_members WHERE submission_id = 'en-general'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM practice_subgroup_assignments WHERE report_id = 'en-general'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM group_members WHERE group_id = 'fisica-exp-i-grupo-1'"
            )
            .await,
            1
        );
    }

    #[tokio::test]
    async fn migrate_renames_tables_to_subgroups() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
        for sql in [
            "ALTER TABLE lab_groups RENAME COLUMN subgroup_count TO table_count",
            "ALTER TABLE submissions RENAME COLUMN subgroup_number TO table_number",
            "ALTER TABLE practice_subgroup_assignments RENAME COLUMN subgroup_number TO table_number",
            "ALTER TABLE practice_subgroup_assignments RENAME TO practice_table_assignments",
            "ALTER TABLE group_members DROP COLUMN subgroup_number",
            "CREATE TABLE user_default_tables (user_id TEXT NOT NULL, group_id TEXT NOT NULL, \
             table_number INTEGER NOT NULL, updated_at TEXT NOT NULL, PRIMARY KEY(user_id, group_id))",
            "CREATE TABLE practice_subgroups (id TEXT PRIMARY KEY)",
            "CREATE TABLE practice_subgroup_members (subgroup_id TEXT NOT NULL)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO user_default_tables VALUES (?1, ?2, 3, '2026-01-01')")
            .bind(&student.id)
            .bind(GROUP)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO practice_table_assignments (course_id, practice_id, group_id, user_id, table_number, created_at, updated_at) VALUES (?1, 'p1-estadistica', ?2, ?3, 9, 'x', 'x')",
        )
        .bind(COURSE)
        .bind(GROUP)
        .bind(&student.id)
        .execute(&pool)
        .await
        .unwrap();

        migrate(&pool).await.unwrap();
        migrate(&pool).await.unwrap();
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM practice_subgroup_assignments").await,
            0
        );

        let me = me_user(&pool, &student.id).await.unwrap().unwrap();
        assert_eq!(me.default_subgroup_number, None);
        sqlx::query("UPDATE users SET default_group_id = ?1 WHERE id = ?2")
            .bind(GROUP)
            .bind(&student.id)
            .execute(&pool)
            .await
            .unwrap();
        let me = me_user(&pool, &student.id).await.unwrap().unwrap();
        assert_eq!(me.default_subgroup_number, Some(3));
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM lab_groups WHERE subgroup_count = 4"
            )
            .await,
            count(&pool, "SELECT COUNT(*) FROM lab_groups").await
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM sqlite_master WHERE name IN \
                ('user_default_tables', 'practice_table_assignments', 'practice_subgroups', 'practice_subgroup_members')")
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM submissions WHERE subgroup_number IS NULL"
            )
            .await,
            count(&pool, "SELECT COUNT(*) FROM submissions").await
        );
    }

    #[tokio::test]
    async fn migrate_merges_old_names_recreated_by_older_code() {
        let (pool, _dir) = seeded().await;
        for sql in [
            "ALTER TABLE lab_groups ADD COLUMN table_count INTEGER NOT NULL DEFAULT 4",
            "ALTER TABLE submissions ADD COLUMN table_number INTEGER",
            "CREATE TABLE practice_table_assignments (course_id TEXT NOT NULL, practice_id TEXT NOT NULL, \
             group_id TEXT NOT NULL, user_id TEXT NOT NULL, table_number INTEGER NOT NULL, \
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL, PRIMARY KEY(practice_id, group_id, user_id))",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        for (role, subgroup) in [("estudiante", 2), ("docente", 9)] {
            sqlx::query(
                "INSERT INTO practice_table_assignments VALUES (?1, 'p1-estadistica', ?2, \
                 (SELECT id FROM users WHERE role = ?3 LIMIT 1), ?4, 'x', 'x')",
            )
            .bind(COURSE)
            .bind(GROUP)
            .bind(role)
            .bind(subgroup)
            .execute(&pool)
            .await
            .unwrap();
        }
        for (id, subgroup, table) in [
            ("nueva", Some(2), None),
            ("vieja", None, Some(2)),
            ("otra", None, Some(3)),
        ] {
            sqlx::query(
                "INSERT INTO submissions (id, student_name, group_name, course, practice_id, file_name, \
                 csv_path, analysis_json, submitted_at, group_id, subgroup_number, table_number) \
                 VALUES (?1, 'x', 'x', 'x', 'p1-estadistica', 'x', 'x', '{}', 'x', ?2, ?3, ?4)",
            )
            .bind(id)
            .bind(GROUP)
            .bind(subgroup)
            .bind(table)
            .execute(&pool)
            .await
            .unwrap();
        }

        migrate(&pool).await.unwrap();

        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM submissions WHERE id = 'vieja' AND subgroup_number IS NULL"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM submissions WHERE id = 'otra' AND subgroup_number = 3"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM practice_subgroup_assignments WHERE subgroup_number = 2"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM practice_subgroup_assignments WHERE subgroup_number > 4"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM pragma_table_info('lab_groups') WHERE name = 'table_count'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('practice_table_assignments', 'user_default_tables')").await,
            0
        );
    }

    async fn count(pool: &SqlitePool, sql: &str) -> i64 {
        let (n,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool)
            .await
            .unwrap();
        n
    }

    #[tokio::test]
    async fn seed_users_creates_three_and_is_idempotent() {
        let (pool, _dir) = pool().await;
        seed_users(&pool).await.unwrap();
        seed_users(&pool).await.unwrap();
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 3);
    }

    #[tokio::test]
    async fn an_interrupted_first_start_retries_all_the_test_data() {
        let (pool, _dir) = pool().await;
        let accounts = "SELECT COUNT(*) FROM users";
        let submissions = "SELECT COUNT(*) FROM submissions";
        sqlx::query(
            "CREATE TRIGGER stop_seed BEFORE INSERT ON report_members \
             BEGIN SELECT RAISE(ABORT, 'interrumpido'); END",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert!(run_startup_seeds(&pool, true, None).await.is_err());
        assert_eq!(
            count(&pool, accounts).await,
            0,
            "no debían quedar cuentas a medias"
        );
        assert_eq!(
            count(&pool, submissions).await,
            0,
            "no debían quedar entregas a medias"
        );

        sqlx::query("DROP TRIGGER stop_seed")
            .execute(&pool)
            .await
            .unwrap();
        run_startup_seeds(&pool, true, None).await.unwrap();
        assert_eq!(count(&pool, accounts).await, 3);
        assert_eq!(count(&pool, submissions).await, 2);
    }

    #[tokio::test]
    async fn without_demo_data_a_new_base_only_has_the_admin() {
        let (pool, _dir) = pool().await;
        run_startup_seeds(&pool, false, Some("secreta123".into()))
            .await
            .unwrap();
        let users: Vec<(String, String)> = sqlx::query_as("SELECT email, password_hash FROM users")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].0, "admin@quantify.local");
        assert!(matches!(
            verify_password("secreta123", &users[0].1),
            VerifyResult::Valid
        ));
        for table in ["submissions", "course_members", "group_members"] {
            assert_eq!(
                count(&pool, &format!("SELECT COUNT(*) FROM {table}")).await,
                0,
                "{table} debía quedar vacía"
            );
        }
    }

    #[tokio::test]
    async fn without_demo_data_a_new_base_requires_the_admin_password() {
        let (pool, _dir) = pool().await;
        assert!(run_startup_seeds(&pool, false, None).await.is_err());
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 0);
    }

    #[tokio::test]
    async fn a_short_admin_password_is_rejected() {
        let (pool, _dir) = pool().await;
        assert!(run_startup_seeds(&pool, false, Some("corta".into()))
            .await
            .is_err());
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 0);
    }

    #[tokio::test]
    async fn renaming_the_seeded_group_does_not_break_startup() {
        let (pool, _dir) = pool().await;
        run_startup_seeds(&pool, true, None).await.unwrap();
        sqlx::query("UPDATE lab_groups SET name = 'Mesa A' WHERE name = 'Grupo 1'")
            .execute(&pool)
            .await
            .unwrap();
        for sql in [
            "DELETE FROM submissions",
            "DELETE FROM group_members",
            "DELETE FROM users",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        run_startup_seeds(&pool, true, None).await.unwrap();
        assert_eq!(count(&pool, "SELECT COUNT(*) FROM users").await, 3);
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM group_members m JOIN lab_groups g ON g.id = m.group_id WHERE g.name = 'Mesa A'"
            )
            .await,
            1,
            "el estudiante debía quedar en el grupo renombrado"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT COUNT(*) FROM submissions WHERE group_name = 'Mesa A'"
            )
            .await,
            2
        );
    }

    #[tokio::test]
    async fn restarting_does_not_enable_library_practices_again() {
        let (pool, _dir) = pool().await;
        run_startup_seeds(&pool, true, None).await.unwrap();
        let enabled = "SELECT COUNT(*) FROM course_practices";
        assert_eq!(
            count(&pool, enabled).await,
            crate::practices::LIBRARY.len() as i64
        );
        sqlx::query("DELETE FROM course_practices WHERE practice_id = 'filtros'")
            .execute(&pool)
            .await
            .unwrap();
        run_startup_seeds(&pool, true, None).await.unwrap();
        assert_eq!(
            count(&pool, enabled).await,
            crate::practices::LIBRARY.len() as i64 - 1,
            "reiniciar volvió a habilitar filtros"
        );
    }

    #[tokio::test]
    async fn restarting_does_not_bring_back_test_accounts_or_submissions() {
        let (pool, _dir) = pool().await;
        run_startup_seeds(&pool, true, None).await.unwrap();
        let submissions = "SELECT COUNT(*) FROM submissions";
        let teacher = "SELECT COUNT(*) FROM users WHERE email = 'docente@quantify.local'";
        let enrollments = "SELECT COUNT(*) FROM group_members m \
             JOIN users u ON u.id = m.user_id WHERE u.email = 'estudiante@quantify.local'";
        assert!(
            count(&pool, submissions).await > 0,
            "la base nueva trae entregas de prueba"
        );
        assert_eq!(count(&pool, teacher).await, 1);
        assert!(
            count(&pool, enrollments).await > 0,
            "la base nueva inscribe al estudiante"
        );

        for sql in [
            "DELETE FROM submissions",
            "DELETE FROM group_members",
            "DELETE FROM users WHERE email = 'docente@quantify.local'",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        migrate(&pool).await.unwrap();
        run_startup_seeds(&pool, true, None).await.unwrap();

        assert_eq!(
            count(&pool, submissions).await,
            0,
            "volvieron las entregas de prueba"
        );
        assert_eq!(count(&pool, teacher).await, 0, "volvió la cuenta de prueba");
        assert_eq!(
            count(&pool, enrollments).await,
            0,
            "volvió a inscribirse el estudiante"
        );
    }

    #[tokio::test]
    async fn a_new_base_loads_the_library() {
        let (pool, _dir) = pool().await;
        crate::practices::seed_library(&pool).await.unwrap();
        let ids: Vec<String> = practices(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert!(ids.contains(&"p1-estadistica".to_string()));
        assert!(ids.contains(&"p2-cc".to_string()));
        assert!(ids.contains(&"p3-relajacion".to_string()));
        assert_eq!(ids.len(), crate::practices::LIBRARY.len());
    }

    #[tokio::test]
    async fn the_library_does_not_clobber_edits() {
        let (pool, _dir) = pool().await;
        crate::practices::seed_library(&pool).await.unwrap();
        sqlx::query(
            "UPDATE practices SET analysis_kind = 'regresion_lineal', name = 'Pendulo (editado)' \
             WHERE id = 'p1-estadistica'",
        )
        .execute(&pool)
        .await
        .unwrap();
        crate::practices::seed_library(&pool).await.unwrap();
        let p = practices(&pool)
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.id == "p1-estadistica")
            .unwrap();
        assert_eq!(p.analysis_kind.as_deref(), Some("regresion_lineal"));
        assert_eq!(p.name, "Pendulo (editado)");
        assert_eq!(p.status, "publicada");
    }

    #[tokio::test]
    async fn seed_academic_enrolls_student_and_enables_practices() {
        let (pool, _dir) = seeded().await;
        let student = find_user(&pool, STUDENT).await;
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
                "p3-relajacion",
                chrono::Utc::now()
            )
            .await
            .unwrap()
                == crate::courses::SubmitAccess::Allowed
        );
        assert_eq!(practices_for_course(&pool, COURSE).await.unwrap().len(), 9);

        assert!(disable_course_practice(&pool, COURSE, "p1-estadistica")
            .await
            .unwrap());
        seed_academic(&pool).await.unwrap();
        assert_eq!(practices_for_course(&pool, COURSE).await.unwrap().len(), 8);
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
        enable_course_practice(
            &pool,
            COURSE,
            SetCoursePractice {
                practice_id: "p1-estadistica".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(practices_for_course(&pool, COURSE).await.unwrap().len(), 9);
    }

    #[test]
    fn clean_zero_collapses_tiny_values() {
        assert_eq!(clean_zero(1e-12), 0.0);
        assert_eq!(clean_zero(2.5), 2.5);
    }

    #[tokio::test]
    async fn instruments_schema_roundtrip() {
        let (pool, _dir) = seeded().await;
        let now = chrono::Utc::now();

        sqlx::query(
            "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind("inst-1")
        .bind(COURSE)
        .bind("Calibre")
        .bind("analogico")
        .bind("longitud")
        .bind("mm")
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO instrument_scales (id, instrument_id, label, full_scale, step, \
             appreciation, internal_res, internal_res_u, b_model, spec_pct_reading, \
             spec_step_coeff, spec_fixed, unit, position, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        )
        .bind("scale-1")
        .bind("inst-1")
        .bind("0-150 mm")
        .bind(Option::<f64>::None)
        .bind(0.05_f64)
        .bind(Some(0.05_f64))
        .bind(Option::<f64>::None)
        .bind(Option::<f64>::None)
        .bind("apreciacion")
        .bind(Option::<f64>::None)
        .bind(Option::<f64>::None)
        .bind(Option::<f64>::None)
        .bind("mm")
        .bind(0_i64)
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let inst = sqlx::query_as::<_, Instrument>(
            "SELECT id, course_id, name, kind, quantity, unit FROM instruments WHERE id = ?1",
        )
        .bind("inst-1")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(inst.kind, "analogico");
        assert_eq!(inst.quantity, "longitud");
        assert_eq!(inst.course_id, COURSE);

        let scale = crate::instruments::find_scale(&pool, "scale-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(scale.b_model, "apreciacion");
        assert_eq!(scale.step, 0.05);
        assert_eq!(scale.appreciation, Some(0.05));
        assert!(scale.full_scale.is_none());
        assert_eq!(scale.position, 0);
    }

    #[tokio::test]
    async fn instrument_scale_rejects_invalid_b_model() {
        let (pool, _dir) = seeded().await;
        let now = chrono::Utc::now();
        sqlx::query(
            "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind("inst-2")
        .bind(COURSE)
        .bind("X")
        .bind("digital")
        .bind("tiempo")
        .bind("s")
        .bind(now)
        .execute(&pool)
        .await
        .unwrap();

        let result = sqlx::query(
            "INSERT INTO instrument_scales (id, instrument_id, label, step, b_model, unit, position, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind("scale-2")
        .bind("inst-2")
        .bind("escala")
        .bind(0.1_f64)
        .bind("inventado")
        .bind("s")
        .bind(0_i64)
        .bind(now)
        .execute(&pool)
        .await;
        assert!(result.is_err());
    }
}
