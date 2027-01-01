use crate::{
    db::{self, AppState},
    error::AppError,
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use hmac::{Hmac, Mac};
use serde::Serialize;
use sha2::Sha256;
use std::sync::Arc;
use subtle::ConstantTimeEq;

type SharedState = Arc<AppState>;

mod auth;
mod courses;
mod files;
mod instruments;
mod practice_admin;
mod submissions;
use auth::*;
use courses::*;
use files::*;
use instruments::*;
use practice_admin::*;
use submissions::*;

/// Deriva el token CSRF de un token de sesión usando HMAC-SHA256 con `secret_key`.
///
/// ```
/// let token = quantify::routes::compute_csrf("mi-sesion", "clave-secreta");
/// // HMAC-SHA256 produce siempre 64 caracteres hexadecimales.
/// assert_eq!(token.len(), 64);
/// assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
/// // Mismos inputs → mismo token (determinista).
/// assert_eq!(token, quantify::routes::compute_csrf("mi-sesion", "clave-secreta"));
/// // Distinto secret → distinto token.
/// assert_ne!(token, quantify::routes::compute_csrf("mi-sesion", "otra-clave"));
/// ```
pub fn compute_csrf(session_token: &str, secret_key: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret_key.as_bytes())
        .expect("HMAC acepta claves de cualquier longitud");
    mac.update(session_token.as_bytes());
    format!("{:x}", mac.finalize().into_bytes())
}

pub async fn csrf_middleware(
    State(state): State<SharedState>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method();
    let path = request.uri().path();

    let needs_csrf = matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) && path != "/auth/login"
        && path != "/auth/logout";

    if !needs_csrf {
        return next.run(request).await;
    }

    let session_tok = request
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| {
            s.split(';')
                .filter_map(|c| c.trim().split_once('='))
                .find_map(|(k, v)| (k == "quantify_session").then(|| v.to_string()))
        });

    let csrf_header = request
        .headers()
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let valid = match (session_tok, csrf_header) {
        (Some(tok), Some(csrf)) => {
            let expected = compute_csrf(&tok, &state.secret_key);
            expected.as_bytes().ct_eq(csrf.as_bytes()).into()
        }
        _ => false,
    };

    if valid {
        next.run(request).await
    } else {
        (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "token CSRF inválido o ausente" })),
        )
            .into_response()
    }
}

pub fn api_router(state: SharedState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/profile", post(update_profile))
        .route("/auth/password", post(change_password))
        .route("/auth/first-login", post(first_login))
        .route("/users", get(users).post(create_user))
        .route("/users/{id}", post(update_user))
        .route("/users/{id}/password", post(reset_password))
        .route("/grades", get(grades))
        .route("/grades/categories", post(create_grade_category))
        .route(
            "/grades/categories/{id}",
            axum::routing::put(update_grade_category).delete(delete_grade_category),
        )
        .route("/grades/components", post(create_grade_component))
        .route(
            "/grades/components/{id}",
            axum::routing::put(update_grade_component).delete(delete_grade_component),
        )
        .route("/grades/scores", post(upsert_grade_score))
        .route(
            "/grades/courses/{course_id}/scale",
            axum::routing::put(replace_grade_scale),
        )
        .route(
            "/grades/courses/{course_id}/items",
            axum::routing::put(save_scheme_items),
        )
        .route(
            "/grades/courses/{course_id}/outcomes",
            axum::routing::put(replace_course_outcomes),
        )
        .route("/academic/context", get(academic_context))
        .route("/academic/courses", post(create_course))
        .route("/academic/institutes", post(create_institute))
        .route("/academic/institutes/{id}", post(rename_institute))
        .route("/academic/institutes/{id}/staff", post(add_institute_staff))
        .route(
            "/academic/institutes/{id}/staff/remove",
            post(remove_institute_staff),
        )
        .route("/academic/courses/{id}", post(update_course))
        .route("/academic/courses/{id}/duplicate", post(duplicate_course))
        .route("/academic/groups/{id}", post(update_group))
        .route("/academic/courses/{id}/groups", post(create_group))
        .route(
            "/academic/courses/{id}/practices",
            post(enable_course_practice),
        )
        .route(
            "/academic/courses/{id}/practices/remove",
            post(disable_course_practice),
        )
        .route(
            "/academic/courses/{id}/practices/{pid}/references",
            get(practice_references).post(upsert_reference),
        )
        .route(
            "/academic/courses/{id}/practices/{pid}/references/{rid}",
            axum::routing::delete(delete_reference),
        )
        .route(
            "/academic/courses/{id}/practices/{pid}/show-reference",
            post(set_show_reference),
        )
        .route(
            "/academic/courses/{id}/practices/{pid}/week",
            post(set_practice_week),
        )
        .route("/academic/courses/{id}/attendance", post(set_attendance))
        .route(
            "/academic/courses/{id}/export/libreta.csv",
            get(export_gradebook),
        )
        .route(
            "/academic/courses/{id}/export/entregas.csv",
            get(export_submissions),
        )
        .route(
            "/academic/groups/{id}/practices/{pid}/dates",
            post(set_group_practice_dates),
        )
        .route(
            "/academic/groups/{id}/practice-dates",
            get(group_practice_dates),
        )
        .route("/academic/courses/{id}/members", post(add_course_member))
        .route(
            "/academic/courses/{id}/members/remove",
            post(remove_course_member),
        )
        .route("/academic/courses/{id}/import", post(import_course_members))
        .route("/academic/courses/{id}/staff", post(add_course_staff))
        .route(
            "/academic/courses/{id}/staff/remove",
            post(remove_course_staff),
        )
        .route("/academic/groups/{id}/members", post(add_group_member))
        .route(
            "/academic/groups/{id}/members/remove",
            post(remove_group_member),
        )
        .route(
            "/academic/groups/{id}/practice-subgroup",
            post(set_practice_subgroup),
        )
        .route(
            "/academic/groups/{id}/subgroups/{number}/name",
            post(set_subgroup_name),
        )
        .route("/academic/groups/{id}/subgroups", post(assign_subgroups))
        .route(
            "/academic/groups/{group_id}/members/{user_id}/remove",
            post(remove_group_member_path),
        )
        .route("/practices", get(list_practices).post(create_practice))
        .route("/practice-templates/import", post(import_practice))
        .route("/practice-templates", get(list_library))
        .route(
            "/practice-templates/{key}/create",
            post(create_from_library),
        )
        .route("/practices/{id}/definition", get(practice_definition))
        .route("/practices/{id}/export", get(export_practice))
        .route("/practices/{id}/problems", get(practice_problems))
        .route("/practices/{id}/draft-changes", get(practice_draft_changes))
        .route("/practices/{id}/analyze-preview", post(analyze_preview))
        .route("/practices/{id}/live-values", post(live_values))
        .route(
            "/practices/{id}/files",
            post(upload_practice_file)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::files::MAX_FILE_SIZE + 64 * 1024,
                ))
                .get(list_practice_files),
        )
        .route(
            "/practices/{id}/files/{fid}",
            axum::routing::delete(delete_practice_file),
        )
        .route("/files/{id}", get(download_file))
        .route(
            "/submissions/{id}/files",
            post(upload_submission_file)
                .layer(axum::extract::DefaultBodyLimit::max(
                    crate::files::MAX_FILE_SIZE + 64 * 1024,
                ))
                .get(list_submission_files),
        )
        .route(
            "/submissions/{id}/files/{fid}",
            axum::routing::delete(delete_submission_file),
        )
        .merge(practice_edit_routes(state.clone()))
        .route(
            "/instruments",
            get(list_instruments).post(create_instrument),
        )
        .route("/magnitudes", get(list_magnitudes))
        .route("/instruments/export", get(export_instruments))
        .route("/instruments/import", post(import_instruments))
        .route(
            "/instruments/{id}",
            post(update_instrument).delete(delete_instrument),
        )
        .route("/instruments/{id}/scales", post(create_scale))
        .route(
            "/instruments/{id}/scales/{scale_id}",
            post(update_scale).delete(delete_scale),
        )
        .route("/submissions", get(submissions).post(create_submission))
        .route("/submissions/form", post(create_form_submission))
        .route("/submissions/invitations", get(submission_invitations))
        .route("/submissions/existing", get(existing_report))
        .route("/submissions/{id}/edit", post(edit_form_submission))
        .route("/submissions/{id}/definition", get(submission_definition))
        .route(
            "/submissions/{id}",
            get(submission_detail).delete(cancel_submission),
        )
        .route("/submissions/{id}/review", post(review_submission))
        .route(
            "/submissions/{id}/student-results",
            post(set_student_results),
        )
        .route("/submissions/{id}/accept", post(accept_invitation))
        .route("/submissions/{id}/decline", post(decline_invitation))
        .route(
            "/submissions/{id}/members",
            get(submission_members).post(add_submission_member),
        )
        .route(
            "/submissions/{id}/members/remove",
            post(remove_submission_member),
        )
        .route("/submissions/{id}/report", post(update_report_meta))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            csrf_middleware,
        ))
        .with_state(state)
}

fn practice_edit_routes(state: SharedState) -> Router<SharedState> {
    Router::new()
        .route(
            "/practices/{id}",
            post(update_practice).delete(delete_practice),
        )
        .route("/practices/{id}/duplicate", post(duplicate_practice))
        .route("/practices/{id}/versions", post(publish_practice_version))
        .route("/practices/{id}/parts", post(create_part))
        .route(
            "/practices/{id}/parts/{pid}",
            post(update_part).delete(delete_part),
        )
        .route("/practices/{id}/parts/{pid}/move", post(move_part))
        .route(
            "/practices/{id}/parts/{pid}/analysis-kind",
            post(set_part_kind),
        )
        .route("/practices/{id}/sections", post(create_section))
        .route(
            "/practices/{id}/sections/{sid}",
            post(update_section).delete(delete_section),
        )
        .route("/practices/{id}/sections/{sid}/move", post(move_section))
        .route(
            "/practices/{id}/quantities/{qid}/section",
            post(set_quantity_section),
        )
        .route(
            "/practices/{id}/results/{rid}/section",
            post(set_result_section),
        )
        .route("/practices/{id}/status", post(set_practice_status))
        .route(
            "/practices/{id}/analysis-kind",
            post(set_practice_analysis_kind),
        )
        .route(
            "/practices/{id}/regression-formulas",
            post(set_practice_regression_formulas),
        )
        .route(
            "/practices/{id}/determinations",
            post(set_practice_determinations),
        )
        .route(
            "/practices/{id}/parts/{pid}/determinations",
            post(set_part_determinations),
        )
        .route("/practices/{id}/expansion", post(set_practice_expansion))
        .route(
            "/practices/{id}/compatibility",
            post(set_practice_compatibility),
        )
        .route(
            "/practices/{id}/parts/{pid}/expansion",
            post(set_part_expansion),
        )
        .route("/practices/{id}/regression", post(set_practice_regression))
        .route(
            "/practices/{id}/parts/{pid}/regression",
            post(set_part_regression),
        )
        .route("/practices/{id}/quantities", post(create_quantity))
        .route(
            "/practices/{id}/quantities/{qid}",
            post(update_quantity).delete(delete_quantity),
        )
        .route("/practices/{id}/results", post(create_result))
        .route(
            "/practices/{id}/results/{rid}",
            post(update_result).delete(delete_result),
        )
        .route("/practices/{id}/curves", post(create_curve))
        .route(
            "/practices/{id}/curves/{cid}",
            post(update_curve).delete(delete_curve),
        )
        .route("/practices/{id}/curves/{cid}/move", post(move_curve))
        .route("/practices/{id}/quantities/{qid}/move", post(move_quantity))
        .route("/practices/{id}/results/{rid}/move", post(move_result))
        .route("/practices/{id}/intermediates", post(create_intermediate))
        .route(
            "/practices/{id}/intermediates/{iid}",
            post(update_intermediate).delete(delete_intermediate),
        )
        .route(
            "/practices/{id}/intermediates/{iid}/move",
            post(move_intermediate),
        )
        .route("/practices/{id}/point-results", post(create_point_result))
        .route(
            "/practices/{id}/point-results/{pid}",
            post(update_point_result).delete(delete_point_result),
        )
        .route(
            "/practices/{id}/point-results/{pid}/move",
            post(move_point_result),
        )
        .route("/practices/{id}/aggregates", post(create_aggregate))
        .route(
            "/practices/{id}/aggregates/{aid}",
            post(update_aggregate).delete(delete_aggregate),
        )
        .route(
            "/practices/{id}/aggregates/{aid}/move",
            post(move_aggregate),
        )
        .route(
            "/practices/{id}/results/{rid}/tolerance",
            post(set_result_tolerance),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state,
            serialize_practice_edits,
        ))
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

async fn list_practices(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<db::Practice>>, AppError> {
    let user = current_user(&state, &headers).await?;
    Ok(Json(db::practices_for_user(&state.pool, &user).await?))
}

async fn read_text(field: axum::extract::multipart::Field<'_>) -> Result<String, AppError> {
    field
        .text()
        .await
        .map_err(|_| AppError::bad_request("campo de texto invalido"))
}

fn required(value: Option<String>, name: &str) -> Result<String, AppError> {
    let value = value.ok_or_else(|| AppError::bad_request(format!("falta el campo {name}")))?;
    if value.trim().is_empty() {
        return Err(AppError::bad_request(format!("falta el campo {name}")));
    }
    Ok(value)
}

fn not_blank(value: &str, msg: &str) -> Result<(), AppError> {
    if value.trim().is_empty() {
        Err(AppError::bad_request(msg))
    } else {
        Ok(())
    }
}

fn validate_password(password: &str) -> Result<(), AppError> {
    if password.len() < db::MIN_PASSWORD_LEN {
        return Err(AppError::bad_request(
            "la contrasena debe tener al menos 8 caracteres",
        ));
    }
    Ok(())
}

fn email_taken(err: anyhow::Error) -> AppError {
    unique_name("ya existe un usuario con ese email")(err)
}

fn unique_name(message: &'static str) -> impl Fn(anyhow::Error) -> AppError {
    move |err| match err.downcast_ref::<sqlx::Error>() {
        Some(sqlx::Error::Database(db)) if db.is_unique_violation() => AppError::conflict(message),
        _ => AppError::from(err),
    }
}

fn is_valid_email(email: &str) -> bool {
    let email = email.trim();
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

const NO_SUBMISSION_ACCESS: &str = "no tenes acceso a esta entrega";

async fn ensure_submission_access(
    state: &SharedState,
    user: &db::AuthUser,
    submission_id: &str,
) -> Result<db::Role, AppError> {
    ensure_submission_member(state, user, submission_id, NO_SUBMISSION_ACCESS).await
}

async fn ensure_submission_member(
    state: &SharedState,
    user: &db::AuthUser,
    submission_id: &str,
    forbidden: &str,
) -> Result<db::Role, AppError> {
    submission_access(state, user, submission_id)
        .await?
        .ok_or_else(|| AppError::forbidden(forbidden))
}

async fn submission_access(
    state: &SharedState,
    user: &db::AuthUser,
    submission_id: &str,
) -> Result<Option<db::Role>, AppError> {
    if user.role.is_staff() {
        let course = found(
            db::submission_course_row(&state.pool, submission_id).await?,
            "entrega no encontrada",
        )?;
        if user.role != db::Role::Admin {
            let course = found(course, "entrega no encontrada")?;
            if !db::is_course_staff(&state.pool, user, &course).await?
                && !db::is_course_member(&state.pool, &course, &user.id).await?
            {
                return Ok(None);
            }
        }
    }
    let role = submission_role(state, user, submission_id).await?;
    let allowed =
        role.is_staff() || db::is_accepted_member(&state.pool, submission_id, &user.id).await?;
    Ok(allowed.then_some(role))
}

async fn submission_role(
    state: &SharedState,
    user: &db::AuthUser,
    submission_id: &str,
) -> Result<db::Role, AppError> {
    if user.role == db::Role::Admin {
        return Ok(user.role);
    }
    match db::course_of_submission(&state.pool, submission_id).await? {
        Some(course) => course_role(state, user, &course).await,
        None => Ok(db::Role::Estudiante),
    }
}

async fn course_role(
    state: &SharedState,
    user: &db::AuthUser,
    course_id: &str,
) -> Result<db::Role, AppError> {
    let staff = db::is_course_staff(&state.pool, user, course_id).await?;
    Ok(if staff {
        user.role
    } else {
        db::Role::Estudiante
    })
}

async fn session_user(
    state: &SharedState,
    headers: &HeaderMap,
) -> Result<(db::AuthUser, bool), AppError> {
    let token = session_token(headers).ok_or_else(|| AppError::unauthorized("login requerido"))?;
    db::session_user(&state.pool, &token)
        .await?
        .ok_or_else(|| AppError::unauthorized("sesion invalida o vencida"))
}

async fn current_user(state: &SharedState, headers: &HeaderMap) -> Result<db::AuthUser, AppError> {
    match session_user(state, headers).await? {
        (_, true) => Err(AppError::forbidden(
            "primero elegi tu clave y tu email (primer ingreso)",
        )),
        (user, false) => Ok(user),
    }
}

fn list_viewer(user: &db::AuthUser, headers: &HeaderMap) -> Result<db::AuthUser, AppError> {
    match headers.get("x-list-as").map(|value| value.as_bytes()) {
        None => Ok(user.clone()),
        Some(b"student") => Ok(user.as_student()),
        Some(_) => Err(AppError::bad_request(
            "No se reconoce qué cursos querés ver: recargá la página.",
        )),
    }
}

async fn pending_user(state: &SharedState, headers: &HeaderMap) -> Result<db::AuthUser, AppError> {
    Ok(session_user(state, headers).await?.0)
}

fn found<T>(value: Option<T>, message: &str) -> Result<T, AppError> {
    value.ok_or_else(|| AppError::not_found(message))
}

async fn student_not_added(state: &SharedState, user_id: &str) -> AppError {
    match db::user_role(&state.pool, user_id).await {
        Ok(Some(db::Role::Estudiante)) => {
            AppError::bad_request("el estudiante no esta inscripto en el curso")
        }
        Ok(Some(db::Role::Docente)) => {
            AppError::bad_request("la persona no está inscripta en el curso")
        }
        Ok(_) => AppError::not_found("estudiante no encontrado"),
        Err(err) => AppError::from(err),
    }
}

async fn require_role(
    state: &SharedState,
    headers: &HeaderMap,
    allowed: fn(db::Role) -> bool,
    message: &str,
) -> Result<db::AuthUser, AppError> {
    let user = current_user(state, headers).await?;
    if allowed(user.role) {
        Ok(user)
    } else {
        Err(AppError::forbidden(message))
    }
}

async fn require_admin(state: &SharedState, headers: &HeaderMap) -> Result<db::AuthUser, AppError> {
    require_role(
        state,
        headers,
        |role| role == db::Role::Admin,
        "se requiere rol admin",
    )
    .await
}

async fn require_manager(
    state: &SharedState,
    headers: &HeaderMap,
) -> Result<db::AuthUser, AppError> {
    let user = require_staff(state, headers).await?;
    if db::manages_any_course(&state.pool, &user).await? {
        Ok(user)
    } else {
        Err(AppError::forbidden("se requiere administrar algun curso"))
    }
}

async fn require_staff(state: &SharedState, headers: &HeaderMap) -> Result<db::AuthUser, AppError> {
    require_role(
        state,
        headers,
        db::Role::is_staff,
        "se requiere rol docente",
    )
    .await
}

async fn require_course_staff(
    state: &SharedState,
    headers: &HeaderMap,
    course_id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = require_staff(state, headers).await?;
    if !db::is_course_staff(&state.pool, &user, course_id).await? {
        return Err(AppError::forbidden("no sos docente de este curso"));
    }
    ensure_course_exists(state, course_id).await?;
    Ok(user)
}

async fn require_course_manager(
    state: &SharedState,
    headers: &HeaderMap,
    course_id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = require_staff(state, headers).await?;
    if !db::is_course_manager(&state.pool, &user, course_id).await? {
        return Err(AppError::forbidden("no administras este curso"));
    }
    ensure_course_exists(state, course_id).await?;
    Ok(user)
}

async fn require_open_course(state: &SharedState, course_id: &str) -> Result<(), AppError> {
    let mut conn = state.pool.acquire().await?;
    crate::courses::ensure_course_open(&mut conn, course_id)
        .await
        .map_err(AppError::from_domain_or_db)
}

async fn require_open_group(state: &SharedState, group_id: &str) -> Result<(), AppError> {
    let mut conn = state.pool.acquire().await?;
    crate::courses::ensure_group_course_open(&mut conn, group_id)
        .await
        .map_err(AppError::from_domain_or_db)
}

async fn chosen_institute(
    state: &SharedState,
    requested: Option<String>,
    allowed: Vec<String>,
) -> Result<String, AppError> {
    match requested {
        Some(id) if allowed.contains(&id) => Ok(id),
        Some(id) if !db::institute_exists(&state.pool, &id).await? => {
            Err(AppError::not_found("instituto no encontrado"))
        }
        Some(_) => Err(AppError::forbidden("no administras ese instituto")),
        None if allowed.len() == 1 => Ok(allowed.into_iter().next().unwrap_or_default()),
        None if allowed.is_empty() => Err(AppError::forbidden("no administras ningun instituto")),
        None => Err(AppError::bad_request("elegí el instituto")),
    }
}

async fn require_practice_editor(
    state: &SharedState,
    headers: &HeaderMap,
    practice_id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = require_manager(state, headers).await?;
    if user.role == db::Role::Admin {
        return Ok(user);
    }
    match db::institute_of_practice(&state.pool, practice_id).await? {
        Some(institute)
            if db::practice_institutes(&state.pool, &user)
                .await?
                .contains(&institute) =>
        {
            if db::taken_practice_ids(&state.pool, &user.id)
                .await?
                .contains(practice_id)
            {
                return Err(AppError::forbidden(
                    "Estás cursando esta práctica: la edita otra persona que administre el instituto o un admin.",
                ));
            }
            Ok(user)
        }
        Some(institute)
            if db::visible_institutes(&state.pool, &user)
                .await?
                .contains(&institute) =>
        {
            Err(AppError::forbidden(
                "no editas las practicas de este instituto",
            ))
        }
        _ => Err(AppError::not_found("practica no encontrada")),
    }
}

async fn ensure_sees_practice(
    state: &SharedState,
    user: &db::AuthUser,
    practice_id: &str,
) -> Result<(), AppError> {
    if user.role == db::Role::Admin {
        return Ok(());
    }
    match db::institute_of_practice(&state.pool, practice_id).await? {
        Some(institute)
            if db::visible_institutes(&state.pool, user)
                .await?
                .contains(&institute) =>
        {
            Ok(())
        }
        _ => Err(AppError::not_found("practica no encontrada")),
    }
}

async fn require_practice_viewer(
    state: &SharedState,
    headers: &HeaderMap,
    practice_id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = require_staff(state, headers).await?;
    ensure_sees_practice(state, &user, practice_id).await?;
    Ok(user)
}

async fn ensure_course_exists(state: &SharedState, course_id: &str) -> Result<(), AppError> {
    if !db::course_exists(&state.pool, course_id).await? {
        return Err(AppError::not_found("curso no encontrado"));
    }
    Ok(())
}

async fn group_course(
    state: &SharedState,
    headers: &HeaderMap,
    group_id: &str,
) -> Result<String, AppError> {
    require_staff(state, headers).await?;
    found(
        db::course_of_group(&state.pool, group_id).await?,
        "grupo no encontrado",
    )
}

async fn require_submission_staff(
    state: &SharedState,
    headers: &HeaderMap,
    submission_id: &str,
) -> Result<(db::AuthUser, Option<String>), AppError> {
    let user = require_staff(state, headers).await?;
    let course = found(
        db::submission_course_row(&state.pool, submission_id).await?,
        "entrega no encontrada",
    )?;
    if user.role == crate::users::Role::Admin {
        return Ok((user, course));
    }
    let course = found(course, "entrega no encontrada")?;
    if db::is_course_staff(&state.pool, &user, &course).await? {
        Ok((user, Some(course)))
    } else {
        Err(AppError::forbidden("no sos docente de este curso"))
    }
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    cookie_header
        .split(';')
        .filter_map(|cookie| cookie.trim().split_once('='))
        .find_map(|(name, value)| (name == "quantify_session").then(|| value.to_string()))
}

fn session_cookie(token: &str, max_age_seconds: i64, secure: bool) -> HeaderValue {
    let secure_flag = if secure { "; Secure" } else { "" };
    let value = format!(
        "quantify_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_seconds}{secure_flag}"
    );
    HeaderValue::from_str(&value).expect("valid cookie header")
}

#[cfg(test)]
mod tests;
