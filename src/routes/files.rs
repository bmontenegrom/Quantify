use super::{
    current_user, ensure_submission_access, practice_admin::ensure_student_can_see,
    require_practice_editor, submission_access, Health, SharedState, NO_SUBMISSION_ACCESS,
};
use crate::{
    db,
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
const SUBMISSION: &str = "submission";
const NOT_MEMBER: &str = "Solo los integrantes de la entrega pueden modificar sus adjuntos.";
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

async fn read_upload(mut multipart: Multipart) -> Result<(String, String, Vec<u8>), AppError> {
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
        return Ok((name, ext, bytes));
    }
    Err(AppError::bad_request("falta el archivo"))
}

async fn new_file(
    owner_kind: &str,
    owner_id: String,
    multipart: Multipart,
) -> Result<(StoredFile, Vec<u8>), AppError> {
    let (original_name, ext, bytes) = read_upload(multipart).await?;
    let file = StoredFile {
        id: uuid::Uuid::new_v4().to_string(),
        owner_kind: owner_kind.into(),
        owner_id,
        original_name,
        ext,
        size: bytes.len() as i64,
        created_at: chrono::Utc::now(),
    };
    Ok((file, bytes))
}

pub(super) async fn upload_practice_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    multipart: Multipart,
) -> Result<Json<StoredFile>, AppError> {
    let user = require_practice_editor(&state, &headers, &id).await?;
    let (file, bytes) = new_file(OWNER, id, multipart).await?;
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

pub(super) async fn list_submission_files(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<StoredFile>>, AppError> {
    let user = current_user(&state, &headers).await?;
    ensure_submission_access(&state, &user, &id).await?;
    Ok(Json(files::list(&state.pool, SUBMISSION, &id).await?))
}

fn attach_error(refusal: db::AttachRefusal) -> AppError {
    match refusal {
        db::AttachRefusal::NotFound => AppError::not_found("entrega no encontrada"),
        db::AttachRefusal::NotMember => AppError::forbidden(NOT_MEMBER),
        db::AttachRefusal::Refused(message) => AppError::bad_request(message),
    }
}

async fn require_submission_member(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = current_user(state, headers).await?;
    match submission_access(state, &user, id).await {
        Ok(Some(db::Role::Estudiante)) => Ok(user),
        Err(err) if err.status() != StatusCode::NOT_FOUND => Err(err),
        _ if user.role.is_staff() => Err(AppError::forbidden(NOT_MEMBER)),
        _ => Err(AppError::forbidden(NO_SUBMISSION_ACCESS)),
    }
}

pub(super) async fn upload_submission_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    multipart: Multipart,
) -> Result<Json<StoredFile>, AppError> {
    let user = require_submission_member(&state, &headers, &id).await?;
    let (file, bytes) = new_file(SUBMISSION, id, multipart).await?;
    let pool = state.pool.clone();
    let dir = state.upload_dir.clone();
    let (file, stored) = files::detached(async move {
        let stored = db::store_submission_file(&pool, &dir, &file, &bytes, &user.id).await;
        (file, stored)
    })
    .await?;
    stored?.map_err(attach_error)?;
    Ok(Json(file))
}

pub(super) async fn delete_submission_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((id, file_id)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    let user = require_submission_member(&state, &headers, &id).await?;
    let (pool, dir) = (state.pool.clone(), state.upload_dir.clone());
    let deleted = files::detached(async move {
        db::delete_submission_file(&pool, &dir, &id, &file_id, &user.id).await
    })
    .await??
    .map_err(attach_error)?;
    if !deleted {
        return Err(AppError::not_found("archivo no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn download_file(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    let user = current_user(&state, &headers).await?;
    let not_found = || AppError::not_found("archivo no encontrado");
    let file = files::get(&state.pool, &id).await?.ok_or_else(not_found)?;
    match file.owner_kind.as_str() {
        OWNER => {
            ensure_student_can_see(&state, &user, &file.owner_id, &STUDENT_STATUSES).await?;
        }
        SUBMISSION => match submission_access(&state, &user, &file.owner_id).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(not_found()),
            Err(err) if err.status() == StatusCode::NOT_FOUND => return Err(not_found()),
            Err(err) => return Err(err),
        },
        _ => return Err(not_found()),
    }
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
