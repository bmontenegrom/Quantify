use super::{
    compute_csrf, current_user, email_taken, is_valid_email, pending_user, session_cookie,
    session_token, validate_password, Health, SharedState,
};
use crate::{db, error::AppError};
use axum::{
    extract::{ConnectInfo, State},
    http::{header, HeaderMap},
    response::IntoResponse,
    Extension, Json,
};
use chrono::Utc;

pub(super) fn client_ip(
    state: &SharedState,
    headers: &HeaderMap,
    connect: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
) -> Option<String> {
    static WARNED: std::sync::Once = std::sync::Once::new();
    if !state.trust_proxy && headers.contains_key("x-forwarded-for") {
        WARNED.call_once(|| {
            tracing::warn!("llega X-Forwarded-For sin APP_TRUST_PROXY: el límite por IP ve a todos con la IP del proxy");
        });
    }
    let forwarded = state
        .trust_proxy
        .then(|| headers.get("x-forwarded-for")?.to_str().ok())
        .flatten()
        .and_then(|value| value.rsplit(',').map(str::trim).find(|ip| !ip.is_empty()));
    forwarded
        .map(str::to_string)
        .or_else(|| connect.map(|Extension(ConnectInfo(addr))| addr.ip().to_string()))
}

pub(super) async fn login(
    State(state): State<SharedState>,
    headers: HeaderMap,
    connect: Option<Extension<ConnectInfo<std::net::SocketAddr>>>,
    Json(request): Json<db::LoginRequest>,
) -> Result<impl IntoResponse, AppError> {
    let ip_key = client_ip(&state, &headers, connect).map(|ip| format!("ip:{ip}"));
    let email_key = request
        .email
        .as_deref()
        .or(request.username.as_deref())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let email_key = format!(
        "login:{}",
        db::normalize_document(&email_key).unwrap_or(email_key)
    );

    let now = Utc::now();

    {
        let mut attempts = state
            .login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for key in std::iter::once(&email_key).chain(ip_key.as_ref()) {
            if attempts
                .get_mut(key)
                .is_some_and(|info| info.is_blocked(now))
            {
                return Err(AppError::too_many_requests(format!(
                    "demasiados intentos fallidos, esperá {} minutos",
                    db::LOGIN_BLOCK_MINUTES
                )));
            }
        }
        attempts
            .entry(email_key.clone())
            .or_default()
            .register_failure(now);
        if let Some(ip_key) = &ip_key {
            attempts
                .entry(ip_key.clone())
                .or_default()
                .register_failure_up_to(now, db::MAX_LOGIN_ATTEMPTS_PER_IP);
        }
    }

    let result = db::login(&state.pool, request).await;

    {
        let mut attempts = state
            .login_attempts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !matches!(result, Ok(None)) {
            if result.is_ok() {
                attempts.remove(&email_key);
            } else if let Some(info) = attempts.get_mut(&email_key) {
                info.release(db::MAX_LOGIN_ATTEMPTS);
            }
            if let Some(info) = ip_key.as_ref().and_then(|key| attempts.get_mut(key)) {
                info.release(db::MAX_LOGIN_ATTEMPTS_PER_IP);
            }
        }
        db::purge_expired_attempts(&mut attempts, now);
    }
    let result = result?;

    let Some((token, auth_user)) = result else {
        return Err(AppError::unauthorized("email o contrasena invalidos"));
    };
    let user = db::me_user(&state.pool, &auth_user.id)
        .await?
        .ok_or_else(|| AppError::not_found("usuario no encontrado"))?;

    let csrf_token = compute_csrf(&token, &state.secret_key);
    let mut headers = HeaderMap::new();
    headers.insert(
        header::SET_COOKIE,
        session_cookie(&token, 12 * 60 * 60, state.secure_cookies),
    );
    Ok((headers, Json(db::LoginResponse { user, csrf_token })))
}

pub(super) async fn logout(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    if let Some(token) = session_token(&headers) {
        db::logout(&state.pool, &token).await?;
    }

    let mut response_headers = HeaderMap::new();
    response_headers.insert(
        header::SET_COOKIE,
        session_cookie("", 0, state.secure_cookies),
    );
    Ok((response_headers, Json(Health { status: "ok" })))
}

pub(super) async fn me(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<db::LoginResponse>, AppError> {
    let auth_user = pending_user(&state, &headers).await?;
    let token = session_token(&headers).unwrap_or_default();
    let user = db::me_user(&state.pool, &auth_user.id)
        .await?
        .ok_or_else(|| AppError::not_found("usuario no encontrado"))?;
    let csrf_token = compute_csrf(&token, &state.secret_key);
    Ok(Json(db::LoginResponse { user, csrf_token }))
}

pub(super) async fn change_password(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::ChangePassword>,
) -> Result<Json<Health>, AppError> {
    let user = current_user(&state, &headers).await?;
    validate_password(&input.new_password)?;
    if user.document.is_some() && db::normalize_document(&input.new_password) == user.document {
        return Err(AppError::bad_request(
            "la clave nueva no puede ser tu cedula",
        ));
    }
    let changed = db::change_password(&state.pool, &user.id, input).await?;
    if !changed {
        return Err(AppError::unauthorized("contrasena actual incorrecta"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(serde::Deserialize)]
pub(super) struct FirstLogin {
    email: String,
    new_password: String,
}

pub(super) async fn first_login(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<FirstLogin>,
) -> Result<Json<db::MeUser>, AppError> {
    let user = pending_user(&state, &headers).await?;
    if !is_valid_email(&input.email) {
        return Err(AppError::bad_request("email invalido"));
    }
    validate_password(&input.new_password)?;
    if user.document.is_some() && db::normalize_document(&input.new_password) == user.document {
        return Err(AppError::bad_request(
            "la clave nueva no puede ser tu cedula",
        ));
    }
    let token = session_token(&headers).unwrap_or_default();
    let done = db::complete_first_login(
        &state.pool,
        &user.id,
        &token,
        &input.email,
        &input.new_password,
    )
    .await
    .map_err(email_taken)?;
    if !done {
        return Err(AppError::bad_request("la cuenta ya eligio su clave"));
    }
    db::me_user(&state.pool, &user.id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("usuario no encontrado"))
}

pub(super) async fn update_profile(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::UpdateProfileInput>,
) -> Result<Json<db::MeUser>, AppError> {
    let user = current_user(&state, &headers).await?;
    if !is_valid_email(&input.email) || input.display_name.trim().is_empty() {
        return Err(AppError::bad_request("datos de usuario invalidos"));
    }
    let mut tx = db::begin_write(&state.pool).await?;
    match input.default_group_id.as_deref() {
        Some("") => db::clear_user_default_group(&mut tx, &user.id).await?,
        Some(group_id) => {
            db::set_user_default_group(&mut tx, &user.id, group_id)
                .await?
                .ok_or_else(|| AppError::bad_request("no perteneces a ese grupo"))?;
            match db::set_user_default_subgroup(
                &mut tx,
                &user.id,
                group_id,
                input.default_subgroup_number,
            )
            .await
            .map_err(AppError::from_domain_or_db)?
            {
                db::SubgroupChoice::Saved => {}
                db::SubgroupChoice::Unavailable => {
                    return Err(AppError::bad_request(
                        "subgrupo no disponible para este grupo",
                    ))
                }
                db::SubgroupChoice::Locked(chosen) => {
                    return Err(AppError::bad_request(format!(
                        "Ya tenés el subgrupo {chosen} en este grupo. Para cambiarlo, pedile al docente."
                    )))
                }
            }
        }
        None => {}
    }

    if !db::update_own_profile(&mut tx, &user.id, &input.email, &input.display_name)
        .await
        .map_err(email_taken)?
    {
        return Err(AppError::not_found("usuario no encontrado"));
    }
    tx.commit().await?;

    let me = db::me_user(&state.pool, &user.id)
        .await?
        .ok_or_else(|| AppError::not_found("usuario no encontrado"))?;
    Ok(Json(me))
}
