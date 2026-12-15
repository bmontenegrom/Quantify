use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, SqlitePool};
use std::path::{Path, PathBuf};

pub const MAX_FILE_SIZE: usize = 10 * 1024 * 1024;

const EXTENSIONS: [&str; 13] = [
    "pdf", "png", "jpg", "jpeg", "gif", "doc", "docx", "odt", "xls", "xlsx", "ods", "csv", "txt",
];

#[derive(Debug, Serialize, FromRow)]
pub struct StoredFile {
    pub id: String,
    #[serde(skip)]
    pub owner_kind: String,
    #[serde(skip)]
    pub owner_id: String,
    pub original_name: String,
    pub ext: String,
    pub size: i64,
    pub created_at: DateTime<Utc>,
}

const COLS: &str = "id, owner_kind, owner_id, original_name, ext, size, created_at";

pub(crate) fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or_default().trim()
}

/// Extensión permitida en minúsculas, sin los componentes de ruta del nombre.
///
/// ```
/// use quantify::files::allowed_extension;
/// assert_eq!(allowed_extension("../Guía.PDF").as_deref(), Some("pdf"));
/// assert_eq!(allowed_extension("C:\\x\\datos.csv").as_deref(), Some("csv"));
/// assert_eq!(allowed_extension("script.exe"), None);
/// assert_eq!(allowed_extension("pdf"), None);
/// assert_eq!(allowed_extension("dir.pdf/x"), None);
/// ```
pub fn allowed_extension(name: &str) -> Option<String> {
    let (stem, ext) = base_name(name).rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!stem.is_empty() && EXTENSIONS.contains(&ext.as_str())).then_some(ext)
}

/// Valor de `Content-Disposition` con un nombre ASCII seguro y `filename*` en UTF-8.
///
/// ```
/// let value = quantify::files::content_disposition("Guía \"1\"\r\n%.pdf");
/// assert_eq!(value, "attachment; filename=\"Gu_a _1____.pdf\"; filename*=UTF-8''Gu%C3%ADa%20%221%22%0D%0A%25.pdf");
/// ```
pub fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| match c {
            ' ' => ' ',
            '"' | '\\' | '%' => '_',
            c if c.is_ascii_graphic() => c,
            _ => '_',
        })
        .collect();
    let encoded: String =
        name.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (b as char).to_string(),
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|'
                | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

pub(crate) async fn detached<T: Send + 'static>(
    task: impl std::future::Future<Output = T> + Send + 'static,
) -> anyhow::Result<T> {
    Ok(tokio::spawn(task).await?)
}

pub(crate) fn path(upload_dir: &Path, id: &str) -> PathBuf {
    upload_dir.join("files").join(id)
}

pub async fn list(
    pool: &SqlitePool,
    owner_kind: &str,
    owner_id: &str,
) -> anyhow::Result<Vec<StoredFile>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM files WHERE owner_kind = ?1 AND owner_id = ?2 \
         ORDER BY created_at, original_name"
    )))
    .bind(owner_kind)
    .bind(owner_id)
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &SqlitePool, id: &str) -> anyhow::Result<Option<StoredFile>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLS} FROM files WHERE id = ?1"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await?)
}

pub async fn insert(
    conn: impl sqlx::SqliteExecutor<'_>,
    file: &StoredFile,
    uploaded_by: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query(
        "INSERT INTO files (id, owner_kind, owner_id, original_name, ext, size, uploaded_by, created_at) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8 \
         WHERE (?2 = 'practice' AND EXISTS (SELECT 1 FROM practices WHERE id = ?3)) \
            OR (?2 = 'submission' AND EXISTS (SELECT 1 FROM submissions WHERE id = ?3))",
    )
    .bind(&file.id)
    .bind(&file.owner_kind)
    .bind(&file.owner_id)
    .bind(&file.original_name)
    .bind(&file.ext)
    .bind(file.size)
    .bind(uploaded_by)
    .bind(file.created_at)
    .execute(conn)
    .await?
    .rows_affected()
        > 0)
}

pub async fn store(
    conn: impl sqlx::SqliteExecutor<'_>,
    upload_dir: &Path,
    file: &StoredFile,
    bytes: &[u8],
    uploaded_by: &str,
) -> anyhow::Result<bool> {
    write(upload_dir, &file.id, bytes).await?;
    let inserted = insert(conn, file, uploaded_by).await;
    if !matches!(inserted, Ok(true)) {
        remove_from_disk(upload_dir, &file.id).await;
    }
    inserted
}

pub async fn write(upload_dir: &Path, id: &str, bytes: &[u8]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(upload_dir.join("files")).await?;
    let written = tokio::fs::write(path(upload_dir, id), bytes).await;
    if written.is_err() {
        remove_from_disk(upload_dir, id).await;
    }
    Ok(written?)
}

pub async fn copy_owned(
    pool: &SqlitePool,
    upload_dir: &Path,
    from: &str,
    to: &str,
    uploaded_by: &str,
) -> anyhow::Result<()> {
    for source in list(pool, "practice", from).await? {
        let copy = StoredFile {
            id: uuid::Uuid::new_v4().to_string(),
            owner_id: to.into(),
            created_at: Utc::now(),
            ..source
        };
        match tokio::fs::read(path(upload_dir, &source.id)).await {
            Ok(bytes) => {
                if let Err(err) = store(pool, upload_dir, &copy, &bytes, uploaded_by).await {
                    tracing::warn!(error = ?err, file = source.id, "no se pudo copiar el archivo");
                }
            }
            Err(err) => {
                tracing::warn!(error = ?err, file = source.id, "no se pudo copiar el archivo");
            }
        }
    }
    Ok(())
}

pub async fn delete(pool: &SqlitePool, upload_dir: &Path, id: &str) -> anyhow::Result<bool> {
    let deleted = sqlx::query("DELETE FROM files WHERE id = ?1")
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected()
        > 0;
    if deleted {
        remove_from_disk(upload_dir, id).await;
    }
    Ok(deleted)
}

pub async fn remove_from_disk(upload_dir: &Path, id: &str) {
    if let Err(err) = tokio::fs::remove_file(path(upload_dir, id)).await {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(error = ?err, file = id, "no se pudo borrar el archivo");
        }
    }
}
