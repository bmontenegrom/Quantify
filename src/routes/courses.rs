use super::{
    chosen_institute, current_user, email_taken, found, group_course, is_valid_email, list_viewer,
    not_blank, require_admin, require_course_manager, require_course_staff, require_manager,
    require_open_group, require_staff, unique_name, validate_password, Health, SharedState,
};
use crate::{db, error::AppError};
use axum::{
    extract::{Multipart, Path, Query, State},
    http::HeaderMap,
    Json,
};

pub(super) async fn users(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<db::AuthUser>>, AppError> {
    let user = require_manager(&state, &headers).await?;
    Ok(Json(if user.role == crate::users::Role::Admin {
        db::users(&state.pool).await?
    } else {
        db::students_for_staff(&state.pool, &user).await?
    }))
}

pub(super) async fn create_user(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::CreateUser>,
) -> Result<Json<db::AuthUser>, AppError> {
    let user = require_manager(&state, &headers).await?;
    let role = valid_user_input(Some(&input.email), &input.display_name, &input.role)?;
    only_students_unless_admin(&user, role)?;
    validate_password(&input.password)?;
    Ok(Json(
        db::create_user(&state.pool, input)
            .await
            .map_err(email_taken)?,
    ))
}

pub(super) async fn reset_password(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<db::ResetPassword>,
) -> Result<Json<Health>, AppError> {
    super::require_admin(&state, &headers).await?;
    validate_password(&input.password)?;
    let token = super::session_token(&headers).unwrap_or_default();
    if !db::reset_password(&state.pool, &id, input, &token).await? {
        return Err(AppError::not_found("usuario no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn update_user(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(mut input): Json<db::UpdateUser>,
) -> Result<Json<db::AuthUser>, AppError> {
    super::require_admin(&state, &headers).await?;
    let role = valid_user_input(
        Some(input.email.trim()).filter(|e| !e.is_empty()),
        &input.display_name,
        &input.role,
    )?;
    input.document = match input.document.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(raw) => Some(
            db::normalize_document(raw)
                .ok_or_else(|| AppError::bad_request("la cedula no es valida"))?,
        ),
    };
    let mut tx = db::begin_write(&state.pool).await?;
    if input.email.trim().is_empty() {
        if role != db::Role::Estudiante {
            return Err(AppError::bad_request(
                "solo un estudiante puede quedar sin email",
            ));
        }
        let has_document =
            match input.document.as_deref() {
                Some(document) => !document.is_empty(),
                None => sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND document IS NOT NULL)",
                )
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?,
            };
        if !has_document {
            return Err(AppError::bad_request(
                "una cuenta sin email necesita la cedula para poder entrar",
            ));
        }
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND must_change_password = 1)",
        )
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
        if !pending {
            return Err(AppError::bad_request(
                "solo una cuenta que no completo el primer ingreso puede quedar sin email",
            ));
        }
    }
    if role != db::Role::Estudiante {
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND password_hash = '')",
        )
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
        if pending {
            return Err(AppError::bad_request(
                "resetea la clave antes de cambiarle el rol: la cedula solo sirve de clave a estudiantes",
            ));
        }
    }
    if input.document.as_deref() == Some("") {
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND must_change_password = 1)",
        )
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
        if pending {
            return Err(AppError::bad_request(
                "no se puede quitar la cedula de una cuenta que no completo el primer ingreso",
            ));
        }
    }
    if let Some(document) = input.document.as_deref().filter(|d| !d.is_empty()) {
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1 AND id <> ?2)",
        )
        .bind(document)
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
        if taken {
            return Err(AppError::conflict("la cedula es el usuario de otra cuenta"));
        }
    }
    if role != db::Role::Admin && db::is_last_admin(&mut tx, &id).await? {
        return Err(AppError::bad_request(
            "no se puede quitar el rol al unico administrador",
        ));
    }
    let updated = db::update_user(&mut tx, &id, input)
        .await
        .map_err(email_or_document_taken)?
        .ok_or_else(|| AppError::not_found("usuario no encontrado"))?;
    tx.commit().await?;
    Ok(Json(updated))
}

fn email_or_document_taken(err: anyhow::Error) -> AppError {
    let document = err
        .downcast_ref::<sqlx::Error>()
        .and_then(sqlx::Error::as_database_error)
        .is_some_and(|db| db.message().contains("users.document"));
    if document {
        return AppError::conflict("ya existe una cuenta con esa cedula");
    }
    email_taken(err)
}

fn valid_user_input(
    email: Option<&str>,
    display_name: &str,
    role: &str,
) -> Result<db::Role, AppError> {
    let invalid = || AppError::bad_request("datos de usuario invalidos");
    if !email.is_none_or(is_valid_email) || display_name.trim().is_empty() {
        return Err(invalid());
    }
    role.parse().map_err(|()| invalid())
}

fn only_students_unless_admin(user: &db::AuthUser, role: db::Role) -> Result<(), AppError> {
    if user.role == db::Role::Admin || role == db::Role::Estudiante {
        return Ok(());
    }
    Err(AppError::forbidden(
        "solo un admin gestiona docentes y admins",
    ))
}

pub(super) async fn grades(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<db::CourseGradebook>>, AppError> {
    let user = current_user(&state, &headers).await?;
    let viewer = list_viewer(&user, &headers)?;
    let mut books = db::gradebook_for_user(&state.pool, &viewer).await?;
    if viewer.role != user.role {
        for summary in books.iter_mut().flat_map(|book| &mut book.students) {
            summary.student.role = user.role;
        }
    }
    Ok(Json(books))
}

#[derive(serde::Deserialize)]
pub(super) struct ListBody<T> {
    items: Vec<T>,
}

pub(super) async fn replace_grade_scale(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(body): Json<ListBody<db::ScaleStep>>,
) -> Result<Json<Vec<db::ScaleStep>>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    let items = db::normalize_scale(body.items);
    db::validate_scale(&items).map_err(AppError::bad_request)?;
    Ok(Json(
        db::replace_scale(&state.pool, &course_id, &items).await?,
    ))
}

pub(super) async fn replace_course_outcomes(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(body): Json<ListBody<db::CourseOutcome>>,
) -> Result<Json<Vec<db::CourseOutcome>>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    let items = db::normalize_outcomes(body.items);
    db::validate_outcomes(&items).map_err(AppError::bad_request)?;
    Ok(Json(
        db::replace_outcomes(&state.pool, &course_id, &items).await?,
    ))
}

fn check_grade_category(fields: &mut db::GradeCategoryFields) -> Result<(), AppError> {
    fields.min_pct = fields.min_pct.map(|min| min.map(db::round_pct));
    if fields.name.trim().is_empty() || !db::GRADE_KINDS.contains(&fields.kind.as_str()) {
        return Err(AppError::bad_request(
            "la categoria necesita nombre y un tipo valido",
        ));
    }
    if fields.equal_items
        && fields
            .total_points
            .is_none_or(|total| !db::reaches_min_points(total))
    {
        return Err(AppError::bad_request(
            "con items iguales el total tiene que ser al menos 0,01",
        ));
    }
    if fields.equal_items
        && fields
            .total_points
            .is_some_and(|total| total > db::MAX_GRADE_POINTS)
    {
        return Err(AppError::bad_request(db::TOO_MANY_POINTS));
    }
    if fields
        .min_pct
        .flatten()
        .is_some_and(|min| !(0.0..=100.0).contains(&min))
    {
        return Err(AppError::bad_request(
            "El mínimo de la categoría tiene que estar entre 0 y 100 %.",
        ));
    }
    Ok(())
}

fn check_grade_component(fields: &db::GradeComponentFields) -> Result<(), AppError> {
    if fields.name.trim().is_empty() || !db::reaches_min_points(fields.max_points) {
        return Err(AppError::bad_request(
            "el item necesita nombre y una escala de al menos 0,01",
        ));
    }
    if fields.max_points > db::MAX_GRADE_POINTS {
        return Err(AppError::bad_request(db::TOO_MANY_POINTS));
    }
    Ok(())
}

const MAX_SCHEME_ENTRIES: usize = 500;

fn check_scheme_items(input: &db::SchemeItems) -> Result<(), AppError> {
    let entries = input.add.len() + input.weights.len();
    if entries == 0 {
        return Err(AppError::bad_request("No hay cambios para guardar."));
    }
    if entries > MAX_SCHEME_ENTRIES {
        return Err(AppError::bad_request(format!(
            "Se pueden guardar hasta {MAX_SCHEME_ENTRIES} cambios por vez."
        )));
    }
    for (index, item) in input.add.iter().enumerate() {
        check_grade_category(&mut item.category_fields())
            .and_then(|()| check_grade_component(&item.fields))
            .map_err(|err| {
                let label = match item.fields.name.trim() {
                    "" => format!("Ítem {}", index + 1),
                    name => format!("\"{name}\""),
                };
                AppError::bad_request(format!("{label}: {}", err.message()))
            })?;
    }
    let mut seen = std::collections::HashSet::new();
    if !input.weights.iter().all(|item| seen.insert(&item.id)) {
        return Err(AppError::bad_request(
            "Hay un ítem repetido en los cambios.",
        ));
    }
    Ok(())
}

pub(super) async fn save_scheme_items(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::SchemeItems>,
) -> Result<Json<Health>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    check_scheme_items(&input)?;
    db::save_scheme_items(&state.pool, &course_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(Health { status: "ok" }))
}

async fn manage_grade_category(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
) -> Result<(), AppError> {
    let course = found(
        db::course_of_grade_category(&state.pool, id).await?,
        "la categoria no existe",
    )?;
    require_course_manager(state, headers, &course).await?;
    Ok(())
}

async fn manage_grade_component(
    state: &SharedState,
    headers: &HeaderMap,
    id: &str,
) -> Result<(), AppError> {
    let course = found(
        db::course_of_grade_component(&state.pool, id).await?,
        "el componente de nota no existe",
    )?;
    require_course_manager(state, headers, &course).await?;
    Ok(())
}

pub(super) async fn create_grade_category(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(mut input): Json<db::CreateGradeCategory>,
) -> Result<Json<db::GradeCategory>, AppError> {
    require_course_manager(&state, &headers, &input.course_id).await?;
    check_grade_category(&mut input.fields)?;
    Ok(Json(db::create_grade_category(&state.pool, input).await?))
}

pub(super) async fn update_grade_category(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(mut fields): Json<db::GradeCategoryFields>,
) -> Result<Json<db::GradeCategory>, AppError> {
    manage_grade_category(&state, &headers, &id).await?;
    check_grade_category(&mut fields)?;
    let category = db::update_grade_category(&state.pool, &id, fields)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(found(category, "la categoria no existe")?))
}

#[derive(serde::Deserialize)]
pub(super) struct DeleteGradesQuery {
    #[serde(default)]
    expected_scores: i64,
}

pub(super) async fn delete_grade_category(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<DeleteGradesQuery>,
) -> Result<Json<Health>, AppError> {
    manage_grade_category(&state, &headers, &id).await?;
    db::delete_grade_category(&state.pool, &id, query.expected_scores)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn create_grade_component(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::CreateGradeComponent>,
) -> Result<Json<db::GradeComponent>, AppError> {
    manage_grade_category(&state, &headers, &input.category_id).await?;
    check_grade_component(&input.fields)?;
    Ok(Json(
        db::create_grade_component(&state.pool, input)
            .await
            .map_err(AppError::from_domain_or_db)?,
    ))
}

pub(super) async fn update_grade_component(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(fields): Json<db::GradeComponentFields>,
) -> Result<Json<db::GradeComponent>, AppError> {
    manage_grade_component(&state, &headers, &id).await?;
    check_grade_component(&fields)?;
    let component = db::update_grade_component(&state.pool, &id, fields)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(found(component, "el componente de nota no existe")?))
}

pub(super) async fn delete_grade_component(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<DeleteGradesQuery>,
) -> Result<Json<Health>, AppError> {
    manage_grade_component(&state, &headers, &id).await?;
    db::delete_grade_component(&state.pool, &id, query.expected_scores)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn upsert_grade_score(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::UpsertGradeScore>,
) -> Result<Json<Health>, AppError> {
    super::require_staff(&state, &headers).await?;
    let course = found(
        db::course_of_grade_component(&state.pool, &input.component_id).await?,
        "el componente de nota no existe",
    )?;
    require_course_staff(&state, &headers, &course).await?;
    if input.raw_points.is_some_and(|points| points < 0.0) {
        return Err(AppError::bad_request("la nota no puede ser negativa"));
    }
    db::upsert_grade_score(&state.pool, input)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn academic_context(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<db::AcademicContext>, AppError> {
    let user = current_user(&state, &headers).await?;
    let viewer = list_viewer(&user, &headers)?;
    let mut context = db::academic_context(&state.pool, &viewer).await?;
    if viewer.role != user.role {
        context.can_manage = db::manages_any_course(&state.pool, &user).await?;
    }
    Ok(Json(context))
}

pub(super) async fn create_course(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(mut input): Json<db::CreateCourse>,
) -> Result<Json<db::Course>, AppError> {
    let user = require_staff(&state, &headers).await?;
    let managed = db::managed_institutes(&state.pool, &user).await?;
    input.institute_id = Some(chosen_institute(&state, input.institute_id.take(), managed).await?);
    not_blank(&input.name, "nombre es requerido")?;
    not_blank(&input.term, "periodo es requerido")?;
    Ok(Json(db::create_course(&state.pool, input).await?))
}

#[derive(serde::Deserialize)]
pub(super) struct DuplicateCourse {
    name: String,
    term: String,
}

pub(super) async fn duplicate_course(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<DuplicateCourse>,
) -> Result<Json<db::Course>, AppError> {
    let user = require_staff(&state, &headers).await?;
    let forbidden = || AppError::forbidden("solo quien administra el instituto duplica el curso");
    let admin = user.role == crate::users::Role::Admin;
    not_blank(&input.name, "nombre es requerido")?;
    not_blank(&input.term, "periodo es requerido")?;
    match db::duplicate_course(&state.pool, &user, &id, &input.name, &input.term).await? {
        Some(course) => Ok(Json(course)),
        None if admin => Err(AppError::not_found("curso no encontrado")),
        None if db::is_course_member(&state.pool, &id, &user.id).await? => {
            Err(AppError::forbidden(
                "Estás inscripto en este curso: lo tiene que duplicar otra persona que \
                 administre el instituto o un admin.",
            ))
        }
        None => Err(forbidden()),
    }
}

const INSTITUTE_TAKEN: &str = "ya existe un instituto con ese nombre";

pub(super) async fn create_institute(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<db::InstituteInput>,
) -> Result<Json<db::Institute>, AppError> {
    require_admin(&state, &headers).await?;
    not_blank(&input.name, "nombre es requerido")?;
    Ok(Json(
        db::create_institute(&state.pool, &input.name)
            .await
            .map_err(unique_name(INSTITUTE_TAKEN))?,
    ))
}

pub(super) async fn rename_institute(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<db::InstituteInput>,
) -> Result<Json<Health>, AppError> {
    require_admin(&state, &headers).await?;
    not_blank(&input.name, "nombre es requerido")?;
    if !db::rename_institute(&state.pool, &id, &input.name)
        .await
        .map_err(unique_name(INSTITUTE_TAKEN))?
    {
        return Err(AppError::not_found("instituto no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

async fn require_institute_manager(
    state: &SharedState,
    headers: &HeaderMap,
    institute_id: &str,
) -> Result<db::AuthUser, AppError> {
    let user = require_staff(state, headers).await?;
    if !db::institute_exists(&state.pool, institute_id).await? {
        return Err(AppError::not_found("instituto no encontrado"));
    }
    if !db::is_institute_manager(&state.pool, &user, institute_id).await? {
        return Err(AppError::forbidden("no administras este instituto"));
    }
    Ok(user)
}

pub(super) async fn add_institute_staff(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<StaffInput>,
) -> Result<Json<Health>, AppError> {
    let user = require_institute_manager(&state, &headers, &id).await?;
    let manager = if user.role == crate::users::Role::Admin {
        Some(input.manager)
    } else if input.manager {
        return Err(AppError::forbidden(
            "solo un admin define quien administra el instituto",
        ));
    } else {
        None
    };
    if !db::add_institute_staff(&state.pool, &id, &input.user_id, manager).await? {
        return Err(AppError::bad_request(
            "solo se agregan docentes al instituto",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn remove_institute_staff(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<db::AddGroupMember>,
) -> Result<Json<Health>, AppError> {
    let user = require_institute_manager(&state, &headers, &id).await?;
    let only_plain = user.role != crate::users::Role::Admin;
    if db::remove_institute_staff(&state.pool, &id, &input.user_id, only_plain).await? {
        return Ok(Json(Health { status: "ok" }));
    }
    match db::institute_manager_flag(&state.pool, &id, &input.user_id).await? {
        Some(true) => Err(AppError::forbidden(
            "solo un admin quita a quien administra el instituto",
        )),
        _ => Err(AppError::not_found("el docente no es del instituto")),
    }
}

pub(super) async fn update_course(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::UpdateCourse>,
) -> Result<Json<db::Course>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    not_blank(&input.name, "nombre es requerido")?;
    not_blank(&input.term, "periodo es requerido")?;
    if input
        .u_sig_figs
        .as_deref()
        .is_some_and(|v| !db::U_SIG_FIGS.contains(&v))
    {
        return Err(AppError::bad_request(
            "cifras de la incertidumbre inválidas",
        ));
    }
    if input
        .notation
        .as_deref()
        .is_some_and(|v| !db::NOTATIONS.contains(&v))
    {
        return Err(AppError::bad_request("notación inválida"));
    }
    let updated = db::update_course(&state.pool, &course_id, input)
        .await?
        .ok_or_else(|| AppError::not_found("curso no encontrado"))?;
    Ok(Json(updated))
}

fn reserved_group_name(name: &str) -> Result<(), AppError> {
    if crate::courses::group_key(name) == "general" {
        return Err(AppError::bad_request(
            "General es el grupo de quienes no tienen otro: elegí otro nombre",
        ));
    }
    Ok(())
}

pub(super) async fn create_group(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::CreateGroup>,
) -> Result<Json<db::LabGroup>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    not_blank(&input.name, "nombre de grupo es requerido")?;
    reserved_group_name(&input.name)?;
    if !valid_subgroup_count(input.subgroup_count.unwrap_or(4)) {
        return Err(AppError::bad_request("cantidad de subgrupos invalida"));
    }
    db::validate_group_schedule(
        input.weekday,
        input.start_time.as_deref(),
        input.end_time.as_deref(),
    )
    .map_err(AppError::bad_request)?;
    Ok(Json(
        db::create_group(&state.pool, &course_id, input)
            .await
            .map_err(AppError::from_domain_or_db)?,
    ))
}

pub(super) async fn update_group(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
    Json(input): Json<db::UpdateGroup>,
) -> Result<Json<db::LabGroup>, AppError> {
    require_course_manager(
        &state,
        &headers,
        &group_course(&state, &headers, &group_id).await?,
    )
    .await?;
    not_blank(&input.name, "nombre de grupo es requerido")?;
    let current: Option<String> = sqlx::query_scalar("SELECT name FROM lab_groups WHERE id = ?1")
        .bind(&group_id)
        .fetch_optional(&state.pool)
        .await?;
    if current.as_deref() != Some("General") {
        reserved_group_name(&input.name)?;
    }
    if !valid_subgroup_count(input.subgroup_count) {
        return Err(AppError::bad_request("cantidad de subgrupos invalida"));
    }
    db::validate_group_schedule(
        input.weekday,
        input.start_time.as_deref(),
        input.end_time.as_deref(),
    )
    .map_err(AppError::bad_request)?;
    let updated = db::update_group(&state.pool, &group_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?
        .ok_or_else(|| AppError::not_found("grupo no encontrado"))?;
    Ok(Json(updated))
}

fn valid_subgroup_count(value: i64) -> bool {
    (1..=24).contains(&value)
}

pub(super) async fn add_group_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
    Json(input): Json<db::AddGroupMember>,
) -> Result<Json<Health>, AppError> {
    require_course_staff(
        &state,
        &headers,
        &group_course(&state, &headers, &group_id).await?,
    )
    .await?;
    let user_id = input.user_id.clone();
    if db::add_group_member(&state.pool, &group_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?
        .is_none()
    {
        return Err(super::student_not_added(&state, &user_id).await);
    }
    Ok(Json(Health { status: "ok" }))
}

fn conflict_if_not_accepted(err: anyhow::Error) -> AppError {
    if err.is::<db::NotAccepted>() {
        AppError::conflict(err.to_string())
    } else {
        AppError::from_domain_or_db(err)
    }
}

pub(super) async fn add_course_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::EnrollCourseMember>,
) -> Result<Json<Health>, AppError> {
    let user = require_course_manager(&state, &headers, &course_id).await?;
    let enrolled = if only_removes_plain_staff(&state, &user, &course_id).await? {
        db::enroll_plain_course_member(&state.pool, &course_id, &input.user_id, &input.accepted)
            .await
    } else {
        db::enroll_course_member(&state.pool, &course_id, &input.user_id, &input.accepted).await
    }
    .map_err(|err| match err.downcast_ref::<db::EnrollmentBlock>() {
        Some(db::EnrollmentBlock::ManagesInstitute) => AppError::forbidden(err.to_string()),
        _ => conflict_if_not_accepted(err),
    })?;
    if !enrolled {
        return Err(AppError::not_found("estudiante no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn remove_course_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::AddGroupMember>,
) -> Result<Json<Health>, AppError> {
    let user = require_course_manager(&state, &headers, &course_id).await?;
    let removed = if only_removes_plain_staff(&state, &user, &course_id).await? {
        db::unenroll_plain_course_member(&state.pool, &course_id, &input.user_id).await
    } else {
        db::unenroll_course_member(&state.pool, &course_id, &input.user_id).await
    }
    .map_err(AppError::from_domain_or_db)?;
    if !removed {
        if db::is_course_member(&state.pool, &course_id, &input.user_id).await?
            && db::staff_manager_flag(&state.pool, &course_id, &input.user_id).await? == Some(true)
        {
            return Err(AppError::forbidden(ONLY_ADMIN_REMOVES_MANAGERS));
        }
        return Err(AppError::not_found(
            "el alumno no está inscripto en el curso",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn remove_group_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
    Json(input): Json<db::AddGroupMember>,
) -> Result<Json<Health>, AppError> {
    require_course_staff(
        &state,
        &headers,
        &group_course(&state, &headers, &group_id).await?,
    )
    .await?;
    let removed = db::remove_group_member(&state.pool, &group_id, &input.user_id)
        .await
        .map_err(AppError::from_domain_or_db)?;
    if !removed {
        return Err(AppError::not_found("miembro de grupo no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn remove_group_member_path(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((group_id, user_id)): Path<(String, String)>,
) -> Result<Json<Health>, AppError> {
    require_course_staff(
        &state,
        &headers,
        &group_course(&state, &headers, &group_id).await?,
    )
    .await?;
    let removed = db::remove_group_member(&state.pool, &group_id, &user_id)
        .await
        .map_err(AppError::from_domain_or_db)?;
    if !removed {
        return Err(AppError::not_found("miembro de grupo no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn set_practice_subgroup(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
    Json(input): Json<db::SetPracticeSubgroup>,
) -> Result<Json<Option<db::PracticeSubgroupAssignment>>, AppError> {
    let user = current_user(&state, &headers).await?;
    if input.practice_id.trim().is_empty() || !valid_subgroup_count(input.subgroup_number) {
        return Err(AppError::bad_request("datos de subgrupo invalidos"));
    }
    let practice_id = input.practice_id.clone();
    let requested = input.subgroup_number;
    if let Some(assignment) =
        db::set_practice_subgroup_assignment(&state.pool, &group_id, &user.id, input)
            .await
            .map_err(AppError::from_domain_or_db)?
    {
        return Ok(Json(Some(assignment)));
    }
    if !db::practice_subgroup_exists(&state.pool, &group_id, &practice_id, requested).await? {
        return Err(AppError::bad_request(
            "subgrupo no disponible para este grupo",
        ));
    }
    match db::resolve_user_subgroup(&state.pool, &user.id, &group_id, &practice_id).await? {
        Some(assigned) if assigned == requested => Ok(Json(None)),
        Some(assigned) => Err(AppError::forbidden(format!(
            "tu subgrupo para esta práctica es el {assigned} y no se puede cambiar desde acá"
        ))),
        None => Err(AppError::forbidden(
            "no podés elegir subgrupo para esta práctica",
        )),
    }
}

pub(super) async fn assign_subgroups(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
    Json(input): Json<db::AssignSubgroups>,
) -> Result<Json<Health>, AppError> {
    require_course_staff(
        &state,
        &headers,
        &group_course(&state, &headers, &group_id).await?,
    )
    .await?;
    db::assign_subgroups(&state.pool, &group_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?;
    Ok(Json(Health { status: "ok" }))
}

#[derive(serde::Deserialize)]
pub(super) struct SubgroupNameInput {
    name: String,
}

pub(super) async fn set_subgroup_name(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((group_id, number)): Path<(String, String)>,
    Json(input): Json<SubgroupNameInput>,
) -> Result<Json<Health>, AppError> {
    let user = current_user(&state, &headers).await?;
    let number: i64 = number
        .parse()
        .map_err(|_| AppError::bad_request("subgrupo no disponible para este grupo"))?;
    let mut as_staff = false;
    if user.role.is_staff() {
        let course = group_course(&state, &headers, &group_id).await?;
        as_staff = db::is_course_staff(&state.pool, &user, &course).await?;
        if !as_staff && !db::is_course_member(&state.pool, &course, &user.id).await? {
            return Err(AppError::forbidden("no sos docente de este curso"));
        }
    }
    if !as_staff && !db::is_usual_subgroup_member(&state.pool, &group_id, &user.id, number).await? {
        return Err(AppError::forbidden(
            "solo los integrantes del subgrupo o el docente pueden ponerle nombre",
        ));
    }
    if as_staff {
        require_open_group(&state, &group_id).await?;
    } else {
        let mut conn = state.pool.acquire().await?;
        crate::courses::ensure_group_open_for_student(&mut conn, &group_id)
            .await
            .map_err(AppError::from_domain_or_db)?;
    }
    if input.name.trim().chars().count() > 40 {
        return Err(AppError::bad_request(
            "el nombre del subgrupo puede tener hasta 40 caracteres",
        ));
    }
    if !db::set_subgroup_name(&state.pool, &group_id, number, &input.name).await? {
        return Err(AppError::bad_request(
            "subgrupo no disponible para este grupo",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn enable_course_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::SetCoursePractice>,
) -> Result<Json<Health>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    let same_institute = matches!(
        (
            db::institute_of_practice(&state.pool, &input.practice_id).await?,
            db::institute_of_course(&state.pool, &course_id).await?,
        ),
        (Some(practice), Some(course)) if practice == course
    );
    if !same_institute
        && crate::practices::practice(&state.pool, &input.practice_id)
            .await?
            .is_some()
    {
        return Err(AppError::bad_request("la practica es de otro instituto"));
    }
    if !db::enable_course_practice(&state.pool, &course_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::bad_request(
            "Solo se puede habilitar una practica publicada (no un borrador ni una archivada).",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn disable_course_practice(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::SetCoursePractice>,
) -> Result<Json<Health>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    if !db::disable_course_practice(&state.pool, &course_id, &input.practice_id)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::not_found("practica no habilitada en el curso"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn practice_references(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((course_id, practice_id)): Path<(String, String)>,
) -> Result<Json<db::PracticeReferences>, AppError> {
    require_course_staff(&state, &headers, &course_id).await?;
    db::list_references(&state.pool, &course_id, &practice_id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found("practica no habilitada en el curso"))
}

pub(super) async fn upsert_reference(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((course_id, practice_id)): Path<(String, String)>,
    Json(input): Json<db::UpsertReference>,
) -> Result<Json<db::Reference>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    db::upsert_reference(&state.pool, &course_id, &practice_id, input)
        .await
        .map_err(AppError::from_domain_or_db)?
        .map(Json)
        .ok_or_else(|| AppError::not_found("practica no habilitada en el curso"))
}

pub(super) async fn delete_reference(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((course_id, practice_id, id)): Path<(String, String, String)>,
) -> Result<Json<Health>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    if !db::delete_reference(&state.pool, &course_id, &practice_id, &id)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::not_found("valor de referencia no encontrado"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(serde::Deserialize)]
pub(super) struct ShowReference {
    show: bool,
}

pub(super) async fn set_show_reference(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((course_id, practice_id)): Path<(String, String)>,
    Json(input): Json<ShowReference>,
) -> Result<Json<Health>, AppError> {
    require_course_manager(&state, &headers, &course_id).await?;
    if !db::set_show_reference(&state.pool, &course_id, &practice_id, input.show)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::not_found("practica no habilitada en el curso"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(serde::Deserialize)]
pub(super) struct StaffInput {
    user_id: String,
    #[serde(default)]
    manager: bool,
}

pub(super) async fn add_course_staff(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<StaffInput>,
) -> Result<Json<Health>, AppError> {
    let user = require_course_manager(&state, &headers, &course_id).await?;
    let role = found(
        db::user_role(&state.pool, &input.user_id).await?,
        "usuario no encontrado",
    )?;
    if role != db::Role::Docente {
        return Err(AppError::bad_request(
            "solo se agregan docentes al personal",
        ));
    }
    let institute = db::institute_of_course(&state.pool, &course_id)
        .await?
        .unwrap_or_default();
    if !db::in_institute_staff(&state.pool, &institute, &input.user_id).await? {
        return Err(AppError::bad_request(
            "el docente no es del instituto del curso",
        ));
    }
    let added = if user.role == crate::users::Role::Admin
        || db::is_institute_manager(&state.pool, &user, &institute).await?
    {
        db::add_course_staff(&state.pool, &course_id, &input.user_id, input.manager).await?
    } else if input.manager {
        return Err(AppError::forbidden(
            "solo un admin define quien administra el curso",
        ));
    } else {
        db::add_plain_course_staff(&state.pool, &course_id, &input.user_id).await?
    };
    if !added {
        if db::is_course_member(&state.pool, &course_id, &input.user_id).await? {
            return Err(AppError::conflict(
                "Esa persona está inscripta como estudiante en este curso. \
                 Para agregarla al personal primero hay que darle de baja, y eso solo se puede \
                 si no tiene entregas ni notas en el curso.",
            ));
        }
        return Err(AppError::bad_request(
            "solo se agregan docentes al personal",
        ));
    }
    Ok(Json(Health { status: "ok" }))
}

const ONLY_ADMIN_REMOVES_MANAGERS: &str = "solo un admin quita a quien administra el curso";

async fn only_removes_plain_staff(
    state: &SharedState,
    user: &db::AuthUser,
    course_id: &str,
) -> Result<bool, AppError> {
    let institute = db::institute_of_course(&state.pool, course_id)
        .await?
        .unwrap_or_default();
    Ok(user.role != db::Role::Admin
        && !db::is_institute_manager(&state.pool, user, &institute).await?)
}

pub(super) async fn remove_course_staff(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<db::AddGroupMember>,
) -> Result<Json<Health>, AppError> {
    let user = require_course_manager(&state, &headers, &course_id).await?;
    let only_plain = only_removes_plain_staff(&state, &user, &course_id).await?;
    if db::remove_course_staff(&state.pool, &course_id, &input.user_id, only_plain).await? {
        return Ok(Json(Health { status: "ok" }));
    }
    match db::staff_manager_flag(&state.pool, &course_id, &input.user_id).await? {
        Some(true) => Err(AppError::forbidden(ONLY_ADMIN_REMOVES_MANAGERS)),
        _ => Err(AppError::not_found(
            "el docente no es del personal del curso",
        )),
    }
}

#[derive(serde::Deserialize)]
pub(super) struct ImportQuery {
    #[serde(default)]
    confirm: bool,
}

pub(super) async fn import_course_members(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Query(query): Query<ImportQuery>,
    mut multipart: Multipart,
) -> Result<Json<db::ImportReport>, AppError> {
    let user = require_course_manager(&state, &headers, &course_id).await?;
    let only_plain = only_removes_plain_staff(&state, &user, &course_id).await?;
    let invalid = || AppError::bad_request("el formulario enviado no es valido");
    let mut file = None;
    let mut accepted = db::AcceptedTeachers::new();
    while let Some(field) = multipart.next_field().await.map_err(|_| invalid())? {
        match field.name() {
            Some("file") => {
                file = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|_| AppError::bad_request("no se pudo leer el archivo"))?,
                );
            }
            Some("accepted") => {
                let sent = field.bytes().await.map_err(|_| invalid())?;
                accepted = serde_json::from_slice(&sent).map_err(|_| invalid())?;
            }
            _ => {}
        }
    }
    let file = file.ok_or_else(|| AppError::bad_request("falta el archivo"))?;
    let accepted = query.confirm.then_some(&accepted);
    let report = db::import_members(&state.pool, &course_id, &file, accepted, only_plain)
        .await
        .map_err(conflict_if_not_accepted)?;
    Ok(Json(report))
}

fn present<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    <Option<String> as serde::Deserialize>::deserialize(deserializer).map(Some)
}

fn optional_date(text: Option<&str>) -> Result<Option<chrono::NaiveDate>, AppError> {
    text.map(db::parse_iso_date)
        .transpose()
        .map_err(AppError::bad_request)
}

#[derive(serde::Deserialize)]
pub(super) struct PracticeWeek {
    week: Option<String>,
}

pub(super) async fn set_practice_week(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((course_id, practice_id)): Path<(String, String)>,
    Json(input): Json<PracticeWeek>,
) -> Result<Json<Health>, AppError> {
    require_course_staff(&state, &headers, &course_id).await?;
    let week = optional_date(input.week.as_deref())?;
    if !db::set_practice_week(&state.pool, &course_id, &practice_id, week)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::not_found("la práctica no está en el curso"));
    }
    Ok(Json(Health { status: "ok" }))
}

#[derive(serde::Deserialize)]
pub(super) struct GroupPracticeDatesInput {
    #[serde(default, deserialize_with = "present")]
    session_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    due_date: Option<Option<String>>,
}

pub(super) async fn set_group_practice_dates(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path((group_id, practice_id)): Path<(String, String)>,
    Json(input): Json<GroupPracticeDatesInput>,
) -> Result<Json<Health>, AppError> {
    let course_id = group_course(&state, &headers, &group_id).await?;
    let user = require_course_staff(&state, &headers, &course_id).await?;
    let change = db::DatesChange {
        session_date: input
            .session_date
            .map(|date| optional_date(date.as_deref()))
            .transpose()?,
        due_date: input
            .due_date
            .map(|date| optional_date(date.as_deref()))
            .transpose()?,
    };
    if !db::set_group_practice_dates(&state.pool, &user.id, &group_id, &practice_id, change)
        .await
        .map_err(AppError::from_domain_or_db)?
    {
        return Err(AppError::not_found("la práctica no está en el curso"));
    }
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn group_practice_dates(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<db::PracticeDates>>, AppError> {
    let course_id = group_course(&state, &headers, &group_id).await?;
    require_course_staff(&state, &headers, &course_id).await?;
    Ok(Json(
        db::group_practice_dates(&mut *state.pool.acquire().await?, &group_id).await?,
    ))
}

#[derive(serde::Deserialize)]
pub(super) struct AttendanceInput {
    practice_id: String,
    user_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    present: Option<bool>,
}

pub(super) async fn set_attendance(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
    Json(input): Json<AttendanceInput>,
) -> Result<Json<db::AttendanceCell>, AppError> {
    let user = require_course_staff(&state, &headers, &course_id).await?;
    Ok(Json(
        db::set_attendance(
            &state.pool,
            &user.id,
            &course_id,
            &input.practice_id,
            &input.user_id,
            input.present,
        )
        .await
        .map_err(AppError::from_domain_or_db)?,
    ))
}

async fn export_course(
    state: &SharedState,
    headers: &HeaderMap,
    course_id: &str,
) -> Result<(db::Course, bool), AppError> {
    let user = require_course_staff(state, headers, course_id).await?;
    let course = db::course_by_id(&state.pool, course_id)
        .await?
        .ok_or_else(|| AppError::not_found("el curso no existe"))?;
    Ok((course, user.role == crate::users::Role::Admin))
}

fn csv_download(name: String, bytes: Vec<u8>) -> axum::response::Response {
    use axum::{http::header, response::IntoResponse};
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                crate::files::content_disposition(&name),
            ),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
        ],
        bytes,
    )
        .into_response()
}

pub(super) async fn export_gradebook(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
) -> Result<axum::response::Response, AppError> {
    let (course, include_documents) = export_course(&state, &headers, &course_id).await?;
    let name = db::export_file_name("libreta", &course.name, &course.term);
    let bytes = db::gradebook_csv(&state.pool, course, include_documents).await?;
    Ok(csv_download(name, bytes))
}

pub(super) async fn export_submissions(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(course_id): Path<String>,
) -> Result<axum::response::Response, AppError> {
    let (course, include_documents) = export_course(&state, &headers, &course_id).await?;
    let name = db::export_file_name("entregas", &course.name, &course.term);
    let bytes = db::submissions_csv(&state.pool, &course.id, include_documents).await?;
    Ok(csv_download(name, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_subgroup_count_range() {
        assert!(valid_subgroup_count(1));
        assert!(valid_subgroup_count(24));
        assert!(!valid_subgroup_count(0));
        assert!(!valid_subgroup_count(25));
    }
}
