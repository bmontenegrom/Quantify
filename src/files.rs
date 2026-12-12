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
/// let value = quantify::files::content_disposition("Guía \"1\"\r\n.pdf");
/// assert_eq!(value, "attachment; filename=\"Gu_a _1___.pdf\"; filename*=UTF-8''Gu%C3%ADa%20%221%22%0D%0A.pdf");
/// ```
pub fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| match c {
            ' ' => ' ',
            '"' | '\\' => '_',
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

pub async fn insert(pool: &SqlitePool, file: &StoredFile, uploaded_by: &str) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO files (id, owner_kind, owner_id, original_name, ext, size, uploaded_by, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&file.id)
    .bind(&file.owner_kind)
    .bind(&file.owner_id)
    .bind(&file.original_name)
    .bind(&file.ext)
    .bind(file.size)
    .bind(uploaded_by)
    .bind(file.created_at)
    .execute(pool)
    .await?;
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

pub async fn delete_owned(
    pool: &SqlitePool,
    upload_dir: &Path,
    owner_kind: &str,
    owner_id: &str,
) -> anyhow::Result<()> {
    let ids: Vec<String> = sqlx::query_scalar(
        "DELETE FROM files WHERE owner_kind = ?1 AND owner_id = ?2 RETURNING id",
    )
    .bind(owner_kind)
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    for id in ids {
        remove_from_disk(upload_dir, &id).await;
    }
    Ok(())
}

async fn remove_from_disk(upload_dir: &Path, id: &str) {
    if let Err(err) = tokio::fs::remove_file(path(upload_dir, id)).await {
        if err.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(error = ?err, file = id, "no se pudo borrar el archivo");
        }
    }
}
