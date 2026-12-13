use super::{
    current_user, practice_admin::ensure_student_can_see, require_practice_editor, Health,
    SharedState,
};
use crate::{
    error::AppError,
    files::{self, StoredFile},
};
use axum::{
    extract::{Multipart, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};

const OWNER: &str = "practice";
const STUDENT_STATUSES: [&str; 2] = ["publicada", "archivada"];

pub(super) async fn list_practice_files(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<StoredFile>>, AppError> {
    let user = current_user(&state, &headers).await?;
    ensure_student_can_see(&state, &user, &id, &STUDENT_STATUSES).await?;
    if crate::practices::practice(&state.pool, &id)
        .await?
        .is_none()
    {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(files::list(&state.pool, OWNER, &id).await?))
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
    let mut upload = None;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_error)? {
        if field.name() != Some("file") {
            continue;
        }
        let name = files::base_name(field.file_name().unwrap_or_default()).to_string();
        if name.is_empty() {
            return Err(AppError::bad_request("falta el archivo"));
        }
        if name.chars().count() > 255 {
            return Err(AppError::bad_request(
                "el nombre del archivo supera los 255 caracteres",
            ));
        }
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
    let pool = state.pool.clone();
    let dir = state.upload_dir.clone();
    let (file, stored) = files::detached(async move {
        let stored = files::store(&pool, &dir, &file, &bytes, &user.id).await;
        (file, stored)
    })
    .await?;
    if !stored? {
        return Err(AppError::not_found("practica no encontrada"));
    }
    Ok(Json(file))
}

pub(super) async fn download_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let user = current_user(&state, &headers).await?;
    let not_found = || AppError::not_found("archivo no encontrado");
    let file = files::get(&state.pool, &id)
        .await?
        .filter(|file| file.owner_kind == OWNER)
        .ok_or_else(not_found)?;
    ensure_student_can_see(&state, &user, &file.owner_id, &STUDENT_STATUSES).await?;
    let bytes = tokio::fs::read(files::path(&state.upload_dir, &file.id))
        .await
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => not_found(),
            _ => AppError::from(anyhow::Error::from(err)),
        })?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                files::content_disposition(&file.original_name),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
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
    let not_found = || AppError::not_found("archivo no encontrado");
    match files::get(&state.pool, &file_id).await? {
        Some(file) if file.owner_kind == OWNER && file.owner_id == id => {
            let (pool, dir) = (state.pool.clone(), state.upload_dir.clone());
            if !files::detached(async move { files::delete(&pool, &dir, &file_id).await }).await?? {
                return Err(not_found());
            }
            Ok(Json(Health { status: "ok" }))
        }
        _ => Err(not_found()),
    }
}
