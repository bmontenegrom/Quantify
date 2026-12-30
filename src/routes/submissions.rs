use super::{
    course_role, current_user, ensure_submission_access, ensure_submission_member, read_text,
    require_submission_staff, required, submission_role, Health, SharedState,
};
use crate::{
    analysis,
    computation::{self, FormSubmissionInput},
    db::{self, NewSubmission, ReviewSubmission},
    error::AppError,
    practices,
};
use axum::{
    extract::{Multipart, Path, Query, State},
    http::HeaderMap,
    Json,
};
use serde::Deserialize;

pub(super) async fn submissions(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<db::SubmissionListItem>>, AppError> {
    let user = current_user(&state, &headers).await?;
    Ok(Json(
        db::submission_list_for_user(&state.pool, &user).await?,
    ))
}

pub(super) async fn submission_detail(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    let role = ensure_submission_access(&state, &user, &id).await?;
    let submission = db::submission_detail(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    Ok(Json(
        gate_analysis(&state.pool, submission, &user, role).await?,
    ))
}

pub(super) async fn submission_definition(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<practices::ClientDefinition>, AppError> {
    let user = current_user(&state, &headers).await?;
    ensure_submission_access(&state, &user, &id).await?;
    practices::submission_definition(&state.pool, &id)
        .await?
        .map(|d| Json(d.into()))
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))
}

fn analysis_hidden_for(role: db::Role, results_visible: bool) -> bool {
    !role.is_staff() && !results_visible
}

async fn gate_analysis(
    pool: &sqlx::SqlitePool,
    mut submission: db::SubmissionDetail,
    user: &db::AuthUser,
    role: db::Role,
) -> Result<db::SubmissionDetail, AppError> {
    if analysis_hidden_for(role, submission.results_visible_to_student) {
        submission.analysis = serde_json::Value::Null;
        submission.result_tolerances.clear();
        submission.result_tolerances_u.clear();
    }
    if role.is_staff() {
        submission.can_attach = false;
    } else {
        if let Some(group_id) = submission.group_id.as_deref() {
            let due = db::due_in(
                &mut *pool.acquire().await?,
                group_id,
                &submission.practice_id,
            )
            .await?;
            if let Some(due) = due {
                let now = chrono::Utc::now();
                if db::today_uy(now) > due {
                    submission.can_edit = false;
                    submission.can_attach = false;
                    submission.late = Some(db::late_submission_message(due));
                }
                let deadline = db::due_deadline(due);
                submission.editable_until = submission.editable_until.map(|u| u.min(deadline));
            }
        }
        submission.manual_report_members.clear();
        submission.score = None;
        if submission.status == "pendiente" {
            submission.teacher_comment = None;
            submission.reviewed_at = None;
        }
        if let Some(item) = submission
            .report_item
            .as_ref()
            .filter(|_| submission.status == "aprobada")
        {
            submission.report_grade = db::student_report_grade(pool, item, &user.id).await?;
        }
        if !(submission.show_reference && submission.results_visible_to_student) {
            submission.references.clear();
        }
        if let Some(analysis) = submission.analysis.as_object_mut() {
            analysis.remove("compatibility");
            for part in analysis
                .get_mut("parts")
                .and_then(|p| p.as_array_mut())
                .into_iter()
                .flatten()
            {
                if let Some(a) = part.get_mut("analysis").and_then(|a| a.as_object_mut()) {
                    a.remove("compatibility");
                }
            }
        }
    }
    Ok(submission)
}

pub(super) async fn create_submission(
    State(state): State<SharedState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    let mut course_id = None;
    let mut group_id = None;
    let mut practice_id = None;
    let mut file_name = None;
    let mut csv_content = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::bad_request("el formulario enviado no es valido"))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "course_id" => course_id = Some(read_text(field).await?),
            "group_id" => group_id = Some(read_text(field).await?),
            "practice_id" => practice_id = Some(read_text(field).await?),
            "csv_file" => {
                file_name = field
                    .file_name()
                    .map(str::to_string)
                    .or(Some("medidas.csv".into()));
                csv_content = Some(read_text(field).await?);
            }
            "csv_text" => csv_content = Some(read_text(field).await?),
            _ => {}
        }
    }

    let csv_content = required(csv_content, "csv_file or csv_text")?;
    let analysis = analysis::analyze_csv(&csv_content)
        .map_err(|err| AppError::bad_request(format!("CSV invalido: {err}")))?;

    let course_id = required(course_id, "course_id")?;
    let group_id = required(group_id, "group_id")?;
    let practice_id = required(practice_id, "practice_id")?;

    ensure_can_submit(&state, &user, &course_id, &group_id, &practice_id).await?;
    let mut conn = state.pool.acquire().await?;
    if db::has_report_for_practice(&mut conn, &user.id, &practice_id, &course_id).await? {
        return Err(AppError::bad_request(
            "Ya estás en otro informe de esta práctica en el curso: no podés entregarla de nuevo.",
        ));
    }
    drop(conn);

    let submission = NewSubmission {
        submitted_by_user_id: user.id.clone(),
        course_id,
        group_id,
        practice_id,
        file_name: file_name.unwrap_or_else(|| "medidas.csv".into()),
        csv_content,
        analysis,
    };

    let created = db::create_submission(&state.pool, &state.upload_dir, submission)
        .await
        .map_err(|err| {
            if err.is::<std::io::Error>() || err.is::<serde_json::Error>() {
                AppError::from(err)
            } else {
                AppError::from_domain_or_db(err)
            }
        })?
        .ok_or_else(|| {
            AppError::bad_request(
                "La práctica todavía no tiene una versión publicada: publicala para recibir entregas.",
            )
        })?;
    let role = submission_role(&state, &user, &created.id).await?;
    Ok(Json(
        gate_analysis(&state.pool, created, &user, role).await?,
    ))
}

pub(super) async fn create_form_submission(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(input): Json<FormSubmissionInput>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    ensure_can_submit(
        &state,
        &user,
        &input.course_id,
        &input.group_id,
        &input.practice_id,
    )
    .await?;
    let acting = db::AuthUser {
        role: course_role(&state, &user, &input.course_id).await?,
        ..user.clone()
    };
    let detail = computation::create_form_submission(&state.pool, &acting, input)
        .await
        .map_err(AppError::from_domain_or_db)?;
    let role = submission_role(&state, &user, &detail.id).await?;
    Ok(Json(gate_analysis(&state.pool, detail, &user, role).await?))
}

#[derive(serde::Deserialize)]
pub(super) struct EditFormBody {
    measurements: Vec<computation::MeasurementInput>,
    #[serde(default)]
    student_results: Option<Vec<db::StudentResultInput>>,
    #[serde(default)]
    student_comment: Option<String>,
}

pub(super) async fn edit_form_submission(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<EditFormBody>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    db::submission_course_row(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;

    let role = ensure_submission_member(
        &state,
        &user,
        &id,
        "Solo podés editar entregas de las que sos miembro.",
    )
    .await?;
    db::ensure_editable(&mut *state.pool.acquire().await?, &id, "modificar")
        .await
        .map_err(submission_write_error)?;
    if let Some(due) = db::submission_late_in(
        &mut *state.pool.acquire().await?,
        Some(&user.id),
        &id,
        chrono::Utc::now(),
    )
    .await?
    {
        return Err(AppError::bad_request(db::late_submission_message(due)));
    }

    let student_comment = input
        .student_comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let updated = computation::update_form_submission(
        &state.pool,
        &id,
        &input.measurements,
        input.student_results.as_deref(),
        student_comment,
        !role.is_staff(),
    )
    .await
    .map_err(submission_write_error)?;
    Ok(Json(
        gate_analysis(&state.pool, updated, &user, role).await?,
    ))
}

pub(super) fn submission_write_error(err: anyhow::Error) -> AppError {
    match err.downcast_ref::<db::SubmissionConflict>() {
        Some(db::SubmissionConflict::Gone) => AppError::not_found(err.to_string()),
        Some(db::SubmissionConflict::FilesChanged) => AppError::conflict(err.to_string()),
        None => AppError::from_domain_or_db(err),
    }
}

#[derive(serde::Deserialize)]
pub(super) struct CancelQuery {
    attachments: Option<String>,
}

pub(super) async fn cancel_submission(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(query): Query<CancelQuery>,
) -> Result<Json<Health>, AppError> {
    let user = current_user(&state, &headers).await?;
    db::submission_course_row(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;

    ensure_submission_member(
        &state,
        &user,
        &id,
        "Solo podés cancelar entregas de las que sos miembro.",
    )
    .await?;
    let (pool, dir) = (state.pool.clone(), state.upload_dir.clone());
    let user_id = user.id.clone();
    crate::files::detached(async move {
        let expected = query.attachments.map(|ids| {
            ids.split(',')
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect()
        });
        db::delete_submission(&pool, &dir, &id, expected, Some(&user_id)).await
    })
    .await?
    .map_err(submission_write_error)?;
    Ok(Json(Health { status: "ok" }))
}

pub(super) async fn review_submission(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(review): Json<ReviewSubmission>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let (user, _) = require_submission_staff(&state, &headers, &id).await?;
    if !matches!(
        review.status.as_str(),
        "pendiente" | "observada" | "aprobada"
    ) {
        return Err(AppError::bad_request(
            "el estado debe ser pendiente, observada o aprobada",
        ));
    }

    let updated = db::update_review(&state.pool, &id, review)
        .await
        .map_err(|err| match err.downcast_ref::<db::ReportScoreRejected>() {
            Some(rejected) => AppError::bad_request(rejected.to_string()),
            None => AppError::from(err),
        })?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    Ok(Json(
        gate_analysis(&state.pool, updated, &user, user.role).await?,
    ))
}

#[derive(Debug, Deserialize)]
pub(super) struct SaveStudentResults {
    results: Vec<db::StudentResultInput>,
}

pub(super) async fn set_student_results(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<SaveStudentResults>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    let role = ensure_submission_access(&state, &user, &id).await?;
    let submission = db::submission_detail(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    let is_teacher = role.is_staff();
    if !submission.course_active && !is_teacher {
        return Err(AppError::bad_request(
            "El curso fue archivado: ya no podés modificar esta entrega.",
        ));
    }
    if submission.results_visible_to_student && !is_teacher {
        return Err(AppError::bad_request(
            "no podes modificar tus calculos una vez que el docente habilito los resultados",
        ));
    }
    let definition = practices::submission_definition(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    computation::check_student_result_symbols(&definition, &body.results)
        .map_err(AppError::bad_request)?;
    db::save_student_results(&state.pool, &id, &body.results, !is_teacher)
        .await
        .map_err(AppError::from_domain_or_db)?;
    let updated = db::submission_detail(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    Ok(Json(
        gate_analysis(&state.pool, updated, &user, role).await?,
    ))
}

pub(super) async fn submission_invitations(
    State(state): State<SharedState>,
    headers: HeaderMap,
) -> Result<Json<Vec<db::PendingInvitation>>, AppError> {
    let user = current_user(&state, &headers).await?;
    let invitations = db::pending_invitations_for(&state.pool, &user.id).await?;
    Ok(Json(invitations))
}

#[derive(Debug, Deserialize)]
pub(super) struct ExistingReportQuery {
    practice_id: String,
    group_id: String,
    subgroup_number: Option<i64>,
}

pub(super) async fn existing_report(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Query(q): Query<ExistingReportQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let user = current_user(&state, &headers).await?;
    let course_id = db::course_of_group(&state.pool, &q.group_id)
        .await?
        .unwrap_or_default();
    let late = match db::submit_access(
        &state.pool,
        &user,
        &course_id,
        &q.group_id,
        &q.practice_id,
        chrono::Utc::now(),
    )
    .await?
    {
        db::SubmitAccess::Denied => {
            return Err(AppError::forbidden(
                "no tenes acceso a ese curso, grupo o practica",
            ))
        }
        db::SubmitAccess::Late(due) => Some(db::late_submission_message(due)),
        db::SubmitAccess::Allowed => None,
    };
    let due_date = db::due_in(
        &mut *state.pool.acquire().await?,
        &q.group_id,
        &q.practice_id,
    )
    .await?;
    let submission_id = match q.subgroup_number {
        Some(number) => {
            db::find_existing_report(&state.pool, &q.practice_id, &q.group_id, number).await?
        }
        None => None,
    };
    match submission_id {
        None => Ok(Json(serde_json::json!({
            "submission_id": null,
            "late": late,
            "due_date": due_date,
        }))),
        Some(sid) => {
            let is_member = db::is_accepted_member(&state.pool, &sid, &user.id).await?;
            let members = db::report_members_for(&state.pool, &sid).await?;
            let is_owner = members
                .iter()
                .any(|m| m.user_id == user.id && m.role == "owner");
            let can_accept = !is_member
                && user.role != db::Role::Admin
                && late.is_none()
                && members
                    .iter()
                    .any(|m| m.user_id == user.id && m.status == "pending");
            Ok(Json(serde_json::json!({
                "submission_id": sid,
                "is_member": is_member,
                "is_owner": is_owner,
                "can_accept": can_accept,
                "late": late,
                "due_date": due_date,
            })))
        }
    }
}

pub(super) async fn accept_invitation(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let user = current_user(&state, &headers).await?;
    let outcome = db::accept_report_invitation(&state.pool, &id, &user.id).await?;
    match outcome {
        db::AcceptOutcome::Accepted => {}
        db::AcceptOutcome::AlreadyAccepted => {}
        db::AcceptOutcome::NotInvited => {
            return Err(AppError::forbidden(
                "No tenés una invitación para este informe.",
            ));
        }
        db::AcceptOutcome::NotInGroup => {
            return Err(AppError::bad_request(
                "No sos del grupo de este informe. Pedile al docente que te agregue al grupo.",
            ));
        }
        db::AcceptOutcome::InAnotherReport => {
            return Err(AppError::bad_request(
                "Ya estás en otro informe de esta práctica en el curso.",
            ));
        }
        db::AcceptOutcome::Expired => {
            return Err(AppError::bad_request(
                "La ventana de aceptación venció. Pedile al docente que te agregue manualmente.",
            ));
        }
        db::AcceptOutcome::Late(due) => {
            return Err(AppError::bad_request(db::late_submission_message(due)));
        }
        db::AcceptOutcome::CourseArchived => {
            return Err(AppError::bad_request(
                "El curso fue archivado: ya no podés sumarte a este informe.",
            ));
        }
    }
    let submission = db::submission_detail(&state.pool, &id)
        .await?
        .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    let role = submission_role(&state, &user, &id).await?;
    Ok(Json(
        gate_analysis(&state.pool, submission, &user, role).await?,
    ))
}

pub(super) async fn decline_invitation(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Health>, AppError> {
    let user = current_user(&state, &headers).await?;
    sqlx::query(
        "DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2 AND status = 'pending'",
    )
    .bind(&id)
    .bind(&user.id)
    .execute(&state.pool)
    .await?;
    Ok(Json(Health { status: "ok" }))
}

async fn ensure_course_open(state: &SharedState, submission_id: &str) -> Result<(), AppError> {
    let mut conn = state.pool.acquire().await?;
    db::ensure_submission_course_open(&mut conn, submission_id)
        .await
        .map_err(AppError::from_domain_or_db)
}

pub(super) async fn submission_members(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Vec<db::ReportMember>>, AppError> {
    require_submission_staff(&state, &headers, &id).await?;
    let members = db::report_members_for(&state.pool, &id).await?;
    Ok(Json(members))
}

#[derive(Debug, Deserialize)]
pub(super) struct AddMemberBody {
    user_id: String,
    #[serde(default)]
    force_accept: bool,
}

pub(super) async fn add_submission_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<AddMemberBody>,
) -> Result<Json<Vec<db::ReportMember>>, AppError> {
    require_submission_staff(&state, &headers, &id).await?;
    ensure_course_open(&state, &id).await?;
    let added = db::add_report_member(&state.pool, &id, &body.user_id, body.force_accept)
        .await
        .map_err(AppError::from_domain_or_db)?;
    if !added {
        return Err(super::student_not_added(&state, &body.user_id).await);
    }
    Ok(Json(db::report_members_for(&state.pool, &id).await?))
}

#[derive(Debug, Deserialize)]
pub(super) struct RemoveMemberBody {
    user_id: String,
}

pub(super) async fn remove_submission_member(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<RemoveMemberBody>,
) -> Result<Json<Vec<db::ReportMember>>, AppError> {
    require_submission_staff(&state, &headers, &id).await?;
    ensure_course_open(&state, &id).await?;
    let removed = db::remove_report_member(&state.pool, &id, &body.user_id)
        .await
        .map_err(AppError::from_domain_or_db)?;
    if !removed {
        return Err(AppError::not_found("miembro no encontrado en este informe"));
    }
    Ok(Json(db::report_members_for(&state.pool, &id).await?))
}

#[derive(Debug, Deserialize)]
pub(super) struct UpdateReportMeta {
    group_id: Option<String>,
    subgroup_number: Option<i64>,
}

pub(super) async fn update_report_meta(
    State(state): State<SharedState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<UpdateReportMeta>,
) -> Result<Json<db::SubmissionDetail>, AppError> {
    let (user, course) = require_submission_staff(&state, &headers, &id).await?;
    ensure_course_open(&state, &id).await?;
    if let (Some(group_id), Some(course)) = (body.group_id.as_deref(), course) {
        if db::course_of_group(&state.pool, group_id).await?.as_deref() != Some(&course) {
            return Err(AppError::bad_request(
                "el grupo no es del curso de la entrega",
            ));
        }
    }
    let updated = db::update_report_meta(
        &state.pool,
        &id,
        body.group_id.as_deref(),
        body.subgroup_number,
    )
    .await
    .map_err(AppError::from_domain_or_db)?
    .ok_or_else(|| AppError::not_found("entrega no encontrada"))?;
    Ok(Json(
        gate_analysis(&state.pool, updated, &user, user.role).await?,
    ))
}

async fn ensure_can_submit(
    state: &SharedState,
    user: &db::AuthUser,
    course_id: &str,
    group_id: &str,
    practice_id: &str,
) -> Result<(), AppError> {
    match db::submit_access(
        &state.pool,
        user,
        course_id,
        group_id,
        practice_id,
        chrono::Utc::now(),
    )
    .await?
    {
        db::SubmitAccess::Allowed => Ok(()),
        db::SubmitAccess::Late(due) => Err(AppError::bad_request(db::late_submission_message(due))),
        db::SubmitAccess::Denied => Err(AppError::forbidden(
            "no tenes acceso a ese curso, grupo o practica",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_hidden_only_for_students_without_visibility() {
        assert!(!analysis_hidden_for(db::Role::Docente, false));
        assert!(!analysis_hidden_for(db::Role::Admin, false));
        assert!(!analysis_hidden_for(db::Role::Docente, true));
        assert!(analysis_hidden_for(db::Role::Estudiante, false));
        assert!(!analysis_hidden_for(db::Role::Estudiante, true));
    }
}
