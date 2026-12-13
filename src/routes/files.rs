use super::{
    current_user, practice_admin::ensure_student_can_see, require_practice_editor, Health,
    SharedState,
};
use crate::{
    error::AppError,
    files::{self, StoredFile},
    practices,
};
use axum::{
    extract::{Multipart, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use std::path::PathBuf;

const OWNER: &str = "practice";
const STUDENT_STATUSES: [&str; 2] = ["publicada", "archivada"];

async fn require_practice(state: &SharedState, practice_id: &str) -> Result<(), AppError> {
    practices::practice(&state.pool, practice_id)
        .await?
        .map(|_| ())
        .ok_or_else(|| AppError::not_found("practica no encontrada"))
}

pub(super) async fn list_practice_files(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<StoredFile>>, AppError> {
    let user = current_user(&state, &headers).await?;
    ensure_student_can_see(&state, &user, &id, &STUDENT_STATUSES).await?;
    require_practice(&state, &id).await?;
    Ok(Json(files::list(&state.pool, OWNER, &id).await?))
}

struct PendingFile(Option<PathBuf>);

impl Drop for PendingFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn multipart_error(err: axum::extract::multipart::MultipartError) -> AppError {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        too_large()
    } else {
        AppError::bad_request("el formulario enviado no es valido")
    }
}

fn too_large() -> AppError {
    AppError::payload_too_large("el archivo supera los 10 MB")
}

pub(super) async fn upload_practice_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    mut multipart: Multipart,
) -> Result<Json<StoredFile>, AppError> {
    let user = require_practice_editor(&state, &headers, &id).await?;
    require_practice(&state, &id).await?;
    let mut upload = None;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = files::base_name(field.file_name().unwrap_or_default()).to_string();
        let ext = files::allowed_extension(&name).ok_or_else(|| {
            AppError::bad_request(
                "tipo de archivo no permitido (pdf, imágenes, documentos, planillas, csv o txt)",
            )
        })?;
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
            if bytes.len() + chunk.len() > files::MAX_FILE_SIZE {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        upload = Some((name, ext, bytes));
        break;
    }
    let (original_name, ext, bytes) =
        upload.ok_or_else(|| AppError::bad_request("falta el archivo"))?;
    let file = StoredFile {
        id: uuid::Uuid::new_v4().to_string(),
        owner_kind: OWNER.into(),
        owner_id: id,
        original_name,
        ext,
        size: bytes.len() as i64,
        created_at: chrono::Utc::now(),
    };
    let path = files::path(&state.upload_dir, &file.id);
    let mut pending = PendingFile(Some(path.clone()));
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(anyhow::Error::from)?;
    }
    tokio::fs::write(&path, &bytes)
        .await
        .map_err(anyhow::Error::from)?;
    if !files::insert(&state.pool, &file, &user.id).await? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    pending.0 = None;
    Ok(Json(file))
}

pub(super) async fn download_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let user = current_user(&state, &headers).await?;
    let not_found = || AppError::not_found("archivo no encontrado");
    let file = files::get(&state.pool, &id).await?.ok_or_else(not_found)?;
    ensure_student_can_see(&state, &user, &file.owner_id, &STUDENT_STATUSES).await?;
    let bytes = tokio::fs::read(files::path(&state.upload_dir, &file.id))
        .await
        .map_err(|_| not_found())?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                files::content_disposition(&file.original_name),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response())
}

pub(super) async fn delete_practice_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, file_id)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_practice_editor(&state, &headers, &id).await?;
    match files::get(&state.pool, &file_id).await? {
        Some(file) if file.owner_kind == OWNER && file.owner_id == id => {
            files::delete(&state.pool, &state.upload_dir, &file_id).await?;
            Ok(Json(Health { status: "ok" }))
        }
        _ => Err(AppError::not_found("archivo no encontrado")),
    }
}
