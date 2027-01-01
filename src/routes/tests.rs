use super::*;
use axum::body::Body;
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

pub(crate) fn test_state(pool: sqlx::SqlitePool, dir: &TempDir) -> SharedState {
    Arc::new(AppState {
        pool,
        upload_dir: dir.path().to_path_buf(),
        secret_key: "secreto".into(),
        secure_cookies: false,
        trust_proxy: false,
        login_attempts: Default::default(),
    })
}

const TEACHER: (&str, &str) = ("docente@quantify.local", "docente123");
const STUDENT: (&str, &str) = ("estudiante@quantify.local", "estudiante123");
const ADMIN: (&str, &str) = ("admin@quantify.local", "admin123");

struct Session {
    cookie: String,
    csrf: String,
}

struct TestApp {
    app: Router,
    pool: sqlx::SqlitePool,
    _dir: TempDir,
}

impl TestApp {
    async fn new() -> Self {
        let (pool, dir) = crate::computation::tests::setup().await;
        crate::computation::tests::p1_partes(&pool).await;
        crate::db::assign_default_institute(&pool).await.unwrap();
        let app = api_router(test_state(pool.clone(), &dir));
        TestApp {
            app,
            pool,
            _dir: dir,
        }
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        session: Option<&Session>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let builder = axum::http::Request::builder().method(method).uri(uri);
        self.send_request(builder, session, body).await
    }

    async fn send_request(
        &self,
        mut builder: axum::http::request::Builder,
        session: Option<&Session>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        if let Some(session) = session {
            builder = builder
                .header(header::COOKIE, &session.cookie)
                .header("x-csrf-token", &session.csrf);
        }
        let body = match body {
            Some(value) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(builder.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes)
                    .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
            },
        )
    }

    async fn get(&self, uri: &str, session: Option<&Session>) -> (StatusCode, Value) {
        self.send(Method::GET, uri, session, None).await
    }

    async fn post(&self, uri: &str, session: &Session, body: Value) -> (StatusCode, Value) {
        self.send(Method::POST, uri, Some(session), Some(body))
            .await
    }

    async fn delete(&self, uri: &str, session: &Session) -> (StatusCode, Value) {
        self.send(Method::DELETE, uri, Some(session), None).await
    }

    async fn put(&self, uri: &str, session: &Session, body: Value) -> (StatusCode, Value) {
        self.send(Method::PUT, uri, Some(session), Some(body)).await
    }

    async fn gradebook(&self, session: &Session, course_id: &str) -> Value {
        let (status, grades) = self.get("/grades", Some(session)).await;
        assert_eq!(status, StatusCode::OK, "{grades}");
        grades
            .as_array()
            .unwrap()
            .iter()
            .find(|book| book["course"]["id"] == course_id)
            .unwrap()
            .clone()
    }

    async fn grade_item(&self, session: &Session, course_id: &str) -> (StatusCode, Value) {
        let (status, category) = self
            .post(
                "/grades/categories",
                session,
                json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        self.post(
            "/grades/components",
            session,
            json!({ "category_id": category["id"], "name": "Informe 1", "max_points": 10.0, "weight_points": 10.0 }),
        )
        .await
    }

    async fn try_login(
        &self,
        (email, password): (&str, &str),
    ) -> (StatusCode, Option<String>, Value) {
        let request = axum::http::Request::post("/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": password }).to_string(),
            ))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(str::to_string);
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            cookie,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn login(&self, credentials: (&str, &str)) -> Session {
        let (status, cookie, body) = self.try_login(credentials).await;
        assert_eq!(status, StatusCode::OK, "login de {}", credentials.0);
        Session {
            cookie: cookie.unwrap(),
            csrf: body["csrf_token"].as_str().unwrap().to_string(),
        }
    }

    async fn user_id(&self, teacher: &Session, email: &str) -> String {
        let (_, users) = self.get("/users", Some(teacher)).await;
        users
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["email"] == email)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn new_student(&self, teacher: &Session, email: &str) -> String {
        self.new_user(teacher, email, "estudiante").await
    }

    async fn new_user(&self, session: &Session, email: &str, role: &str) -> String {
        let (status, user) = self
            .post(
                "/users",
                session,
                json!({
                    "email": email,
                    "display_name": email,
                    "role": role,
                    "password": "clave-segura",
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{user}");
        let id = user["id"].as_str().unwrap().to_string();
        if role == "docente" {
            let (status, body) = self
                .post(
                    "/academic/institutes/instituto/staff",
                    session,
                    json!({ "user_id": id }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        id
    }

    async fn enroll(&self, teacher: &Session, course_id: &str, group_id: &str, user_id: &str) {
        let body = json!({ "user_id": user_id });
        let (status, _) = self
            .post(
                &format!("/academic/courses/{course_id}/members"),
                teacher,
                body.clone(),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = self
            .post(
                &format!("/academic/groups/{group_id}/members"),
                teacher,
                body,
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }

    async fn new_course(&self, staff_email: &str) -> String {
        let admin = self.login(ADMIN).await;
        let (status, course) = self
            .post(
                "/academic/courses",
                &admin,
                json!({ "name": "Física", "term": "2026", "institute_id": "instituto" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{course}");
        let course_id = course["id"].as_str().unwrap().to_string();
        let staff = self.user_id(&admin, staff_email).await;
        let institute = course["institute_id"].as_str().unwrap();
        let (status, body) = self
            .post(
                &format!("/academic/institutes/{institute}/staff"),
                &admin,
                json!({ "user_id": staff }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, body) = self
            .post(
                &format!("/academic/courses/{course_id}/staff"),
                &admin,
                json!({ "user_id": staff, "manager": true }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        course_id
    }

    async fn course_with_student(&self, teacher: &Session) -> (String, String) {
        let course_id = self.new_course(TEACHER.0).await;
        let (status, group) = self
            .post(
                &format!("/academic/courses/{course_id}/groups"),
                teacher,
                json!({ "name": "Grupo 1", "subgroup_count": 4 }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{group}");
        let group_id = group["id"].as_str().unwrap().to_string();
        let student = self.user_id(teacher, STUDENT.0).await;
        self.enroll(teacher, &course_id, &group_id, &student).await;
        let (status, _) = self
            .post(
                &format!("/academic/courses/{course_id}/practices"),
                teacher,
                json!({ "practice_id": "p1-partes" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        (course_id, group_id)
    }

    async fn form_submission(
        &self,
        student: &Session,
        course_id: &str,
        group_id: &str,
        subgroup_number: i64,
    ) -> (StatusCode, Value) {
        let (status, table) = self
            .post(
                &format!("/academic/groups/{group_id}/practice-subgroup"),
                student,
                json!({ "practice_id": "p1-partes", "subgroup_number": subgroup_number }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{table}");
        self.submit_form(student, course_id, group_id, subgroup_number)
            .await
    }

    async fn submit_form(
        &self,
        student: &Session,
        course_id: &str,
        group_id: &str,
        subgroup_number: i64,
    ) -> (StatusCode, Value) {
        let (_, definition) = self
            .get("/practices/p1-partes/definition", Some(student))
            .await;
        let t1 = definition["quantities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["symbol"] == "T1")
            .unwrap()["id"]
            .clone();
        self.post(
            "/submissions/form",
            student,
            json!({
                "course_id": course_id,
                "group_id": group_id,
                "practice_id": "p1-partes",
                "measurements": [{ "quantity_id": t1, "values": [5.0, 5.2, 4.9] }],
                "subgroup_number": subgroup_number,
                "student_results": [],
            }),
        )
        .await
    }
}

#[tokio::test]
async fn login_sets_a_session_and_me_returns_the_csrf_token() {
    let app = TestApp::new().await;
    let session = app.login(TEACHER).await;
    let (status, me) = app.get("/auth/me", Some(&session)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["user"]["email"], TEACHER.0);
    assert_eq!(me["csrf_token"].as_str().unwrap().len(), 64);
    let (status, _) = app.get("/auth/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn repeated_wrong_passwords_block_the_email() {
    let app = TestApp::new().await;
    for _ in 0..db::MAX_LOGIN_ATTEMPTS {
        let (status, cookie, _) = app.try_login((STUDENT.0, "incorrecta")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(cookie.is_none());
    }
    let (status, _, _) = app.try_login(STUDENT).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = app.try_login(TEACHER).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn logout_ends_the_session() {
    let app = TestApp::new().await;
    let session = app.login(STUDENT).await;
    let (status, _) = app
        .send(Method::POST, "/auth/logout", Some(&session), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.get("/auth/me", Some(&session)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_default_group_must_be_one_of_the_student() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let (status, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let session = app.login(STUDENT).await;
    let profile = |name: &str, group: &Value, table: i64| json!({ "display_name": name, "email": STUDENT.0, "default_group_id": group, "default_subgroup_number": table });

    let (status, _) = app
        .post("/auth/profile", &session, profile("Ana", &other["id"], 1))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            "/auth/profile",
            &session,
            profile("Ana", &json!(group_id), 9),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, me) = app.get("/auth/me", Some(&session)).await;
    assert_ne!(me["user"]["display_name"], "Ana");
    assert_eq!(me["user"]["default_group_id"], Value::Null);

    let (status, me) = app
        .post(
            "/auth/profile",
            &session,
            profile("Ana", &json!(group_id), 2),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["display_name"], "Ana");
    assert_eq!(me["default_group_id"], json!(group_id));
    assert_eq!(me["default_subgroup_number"], 2);

    let taken = json!({ "display_name": "Otra", "email": TEACHER.0, "default_group_id": group_id, "default_subgroup_number": 2 });
    let (status, _) = app.post("/auth/profile", &session, taken).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, me) = app.get("/auth/me", Some(&session)).await;
    assert_eq!(me["user"]["display_name"], "Ana");
    assert_eq!(me["user"]["default_subgroup_number"], 2);

    let clear = |group: Value| json!({ "display_name": "Ana", "email": STUDENT.0, "default_group_id": group });
    let (status, body) = app
        .post(
            "/auth/profile",
            &session,
            profile("Ana", &json!(group_id), 3),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        "Ya tenés el subgrupo 2 en este grupo. Para cambiarlo, pedile al docente."
    );
    let (status, me) = app
        .post("/auth/profile", &session, clear(json!(group_id)))
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["default_subgroup_number"], 2);
    let (status, me) = app.post("/auth/profile", &session, clear(json!(""))).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["default_group_id"], Value::Null);
    assert_eq!(me["default_subgroup_number"], Value::Null);
    assert_eq!(me["subgroups"][&group_id], 2);

    app.post(
        "/auth/profile",
        &session,
        profile("Ana", &json!(group_id), 2),
    )
    .await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/{student_id}/remove"),
            &teacher,
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, me) = app.get("/auth/me", Some(&session)).await;
    assert_eq!(me["user"]["default_group_id"], Value::Null);
    assert_eq!(me["user"]["default_subgroup_number"], Value::Null);
    assert_eq!(me["user"]["subgroups"], json!({}));

    app.enroll(&teacher, &course_id, &group_id, &student_id)
        .await;
    let (status, me) = app
        .post(
            "/auth/profile",
            &session,
            profile("Ana", &json!(group_id), 3),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["default_subgroup_number"], 3);
}

#[tokio::test]
async fn a_user_changes_the_profile_and_the_password() {
    let app = TestApp::new().await;
    let session = app.login(STUDENT).await;
    let (status, _) = app
        .post(
            "/auth/profile",
            &session,
            json!({ "display_name": "Ana", "email": "no-es-email" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, me) = app
        .post(
            "/auth/profile",
            &session,
            json!({ "display_name": "Ana", "email": STUDENT.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["display_name"], "Ana");

    let change =
        |current: &str, new: &str| json!({ "current_password": current, "new_password": new });
    let (status, _) = app
        .post(
            "/auth/password",
            &session,
            change("incorrecta", "nueva-clave"),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = app
        .post("/auth/password", &session, change(STUDENT.1, "corta"))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post("/auth/password", &session, change(STUDENT.1, "nueva-clave"))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = app.try_login(STUDENT).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    app.login((STUDENT.0, "nueva-clave")).await;
}

#[tokio::test]
async fn writes_without_a_valid_csrf_token_are_rejected() {
    let app = TestApp::new().await;
    let mut session = app.login(TEACHER).await;
    let body = json!({ "name": "X", "term": "2026" });
    let without_header = axum::http::Request::post("/academic/courses")
        .header(header::COOKIE, &session.cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.app.clone().oneshot(without_header).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let (status, _) = app
        .send(Method::POST, "/academic/courses", None, Some(body.clone()))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    session.csrf = "falso".into();
    let (status, _) = app.post("/academic/courses", &session, body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn students_and_anonymous_users_cannot_manage_courses_or_users() {
    let app = TestApp::new().await;
    let student = app.login(STUDENT).await;
    let (status, _) = app
        .post(
            "/academic/courses",
            &student,
            json!({ "name": "X", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.get("/users", Some(&student)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.get("/users", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = app.get("/academic/context", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_repeated_email_is_a_conflict() {
    let app = TestApp::new().await;
    app.new_course(TEACHER.0).await;
    let teacher = app.login(TEACHER).await;
    let user = |email: &str| json!({ "email": email, "display_name": "Repetido", "role": "estudiante", "password": "clave-segura" });
    let (status, body) = app.post("/users", &teacher, user(STUDENT.0)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "ya existe un usuario con ese email");

    let admin = app.login(ADMIN).await;
    let student = app.user_id(&admin, STUDENT.0).await;
    let (status, _) = app
        .post(&format!("/users/{student}"), &admin, user(TEACHER.0))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_teacher_manages_courses_groups_and_members() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let (status, _) = app
        .post(
            "/academic/courses",
            &admin,
            json!({ "name": " ", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (course_id, group_id) = app.course_with_student(&teacher).await;

    let (status, course) = app
        .post(
            &format!("/academic/courses/{course_id}"),
            &teacher,
            json!({ "name": "Física I", "term": "2026", "submission_edit_hours": 48 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(course["name"], "Física I");
    let (status, _) = app
        .post(
            "/academic/courses/no-existe",
            &admin,
            json!({ "name": "X", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 30 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, group) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": "Grupo A", "subgroup_count": 6, "group_type": "practico" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    assert_eq!(group["name"], "Grupo A");
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": "Grupo A", "subgroup_count": 0, "group_type": "practico" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, scheduled) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo M", "weekday": 2, "start_time": "08:00", "end_time": "11:00" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{scheduled}");
    assert_eq!(scheduled["weekday"], 2);
    assert_eq!(scheduled["start_time"], "08:00");
    assert_eq!(scheduled["end_time"], "11:00");
    let scheduled_id = scheduled["id"].as_str().unwrap().to_string();
    let (status, edited) = app
        .post(
            &format!("/academic/groups/{scheduled_id}"),
            &teacher,
            json!({ "name": "Grupo M", "subgroup_count": 4, "group_type": "regular",
                    "weekday": 5, "start_time": "14:00", "end_time": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["weekday"], 5);
    assert_eq!(edited["start_time"], "14:00");
    assert!(edited["end_time"].is_null());
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let listed = context.to_string();
    assert!(listed.contains(r#""weekday":5"#), "{listed}");
    for (schedule, message) in [
        (json!({ "weekday": 8 }), "lunes a domingo"),
        (
            json!({ "start_time": "11:00", "end_time": "08:00" }),
            "anterior",
        ),
        (json!({ "start_time": "25:00" }), "HH:MM"),
        (json!({ "start_time": "8:0" }), "HH:MM"),
        (
            json!({ "start_time": "08:00", "end_time": "08: 00" }),
            "HH:MM",
        ),
        (json!({ "end_time": "11:00" }), "la de inicio"),
    ] {
        let mut body = json!({ "name": "Grupo M", "subgroup_count": 4, "group_type": "regular" });
        body.as_object_mut()
            .unwrap()
            .extend(schedule.as_object().unwrap().clone());
        let (status, error) = app
            .post(&format!("/academic/groups/{scheduled_id}"), &teacher, body)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert!(error.to_string().contains(message), "{error}");
    }
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo N", "weekday": 0 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(context.to_string().contains(&course_id));
    let student = app.login(STUDENT).await;
    let (status, context) = app.get("/academic/context", Some(&student)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(context.to_string().contains(&course_id));

    let (status, table) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 99 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/remove"),
            &teacher,
            json!({ "user_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/remove"),
            &teacher,
            json!({ "user_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    app.enroll(&teacher, &course_id, &group_id, &student_id)
        .await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/{student_id}/remove"),
            &teacher,
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/{student_id}/remove"),
            &teacher,
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members"),
            &teacher,
            json!({ "user_id": "no-existe" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let practice = |id: &str| json!({ "practice_id": id });
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices/remove"),
            &teacher,
            practice("p1-partes"),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices/remove"),
            &teacher,
            practice("p1-partes"),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices"),
            &teacher,
            practice("no-existe"),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_admin_manages_users() {
    let app = TestApp::new().await;
    let session = app.login(ADMIN).await;
    let (status, _) = app
        .post(
            "/users",
            &session,
            json!({ "email": "mal", "display_name": "X", "role": "estudiante", "password": "clave-segura" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            "/users",
            &session,
            json!({ "email": "x@quantify.local", "display_name": "X", "role": "estudiante", "password": "corta" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let id = app.new_student(&session, "nuevo@quantify.local").await;
    app.login(("nuevo@quantify.local", "clave-segura")).await;

    let (status, updated) = app
        .post(
            &format!("/users/{id}"),
            &session,
            json!({ "email": "nuevo@quantify.local", "display_name": "Nuevo", "role": "docente" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["role"], "docente");
    let (status, _) = app
        .post(
            &format!("/users/{id}"),
            &session,
            json!({ "email": "nuevo@quantify.local", "display_name": "Nuevo", "role": "rey" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            "/users/no-existe",
            &session,
            json!({ "email": "z@quantify.local", "display_name": "Z", "role": "estudiante" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let admin = app.user_id(&session, ADMIN.0).await;
    let (status, _) = app
        .post(
            &format!("/users/{admin}"),
            &session,
            json!({ "email": ADMIN.0, "display_name": "Admin", "role": "docente" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = app
        .post(
            &format!("/users/{id}/password"),
            &session,
            json!({ "password": "otra-clave-segura" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    app.login(("nuevo@quantify.local", "otra-clave-segura"))
        .await;
    let (status, _) = app
        .post(
            "/users/no-existe/password",
            &session,
            json!({ "password": "otra-clave-segura" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_teacher_grades_and_the_gradebook_shows_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let category = |kind: &str, equal: bool, total: Value| json!({ "course_id": course_id, "kind": kind, "name": "Preguntas", "equal_items": equal, "total_points": total });
    for body in [
        category("tarea", true, json!(30.0)),
        category("pregunta", true, Value::Null),
        category("pregunta", true, json!(0.0)),
        json!({ "course_id": course_id, "kind": "pregunta", "name": " ", "equal_items": false }),
    ] {
        let (status, answer) = app.post("/grades/categories", &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    }
    let (status, created) = app
        .post(
            "/grades/categories",
            &teacher,
            category("pregunta", true, json!(30.0)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let category_id = created["id"].as_str().unwrap().to_string();
    let item = |max: f64| json!({ "category_id": category_id, "name": "P", "max_points": max });
    let (status, _) = app.post("/grades/components", &teacher, item(0.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut items = Vec::new();
    for _ in 0..3 {
        let (status, created) = app.post("/grades/components", &teacher, item(10.0)).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        items.push(created["id"].as_str().unwrap().to_string());
    }
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let score = |component: &str, points: Value| json!({ "component_id": component, "student_id": student_id, "raw_points": points });
    let (status, _) = app
        .post("/grades/scores", &teacher, score(&items[0], json!(-1.0)))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post("/grades/scores", &teacher, score(&items[0], json!(11.0)))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post("/grades/scores", &teacher, score(&items[0], json!(7.5)))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post("/grades/scores", &teacher, score("no-existe", json!(1.0)))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let student = app.login(STUDENT).await;
    let grades = app.gradebook(&student, &course_id).await;
    assert_eq!(grades["categories"][0]["total_points"], 30.0, "{grades}");
    assert_eq!(grades["categories"][0]["items"][0]["weight_points"], 10.0);
    let summary = &grades["students"][0];
    assert_eq!(summary["scores"][0]["raw_points"], 7.5, "{grades}");
    assert_eq!(summary["scores"][0]["normalized_points"], 7.5);
    assert_eq!(summary["scores"][1]["raw_points"], Value::Null);
    assert_eq!(
        summary["totals_by_category"][0]["category_id"],
        category_id.as_str()
    );
    assert_eq!(summary["totals_by_category"][0]["possible"], 30.0);
    assert_eq!(summary["totals_by_category"][0]["pct"], 25.0);
    assert_eq!(summary["total_possible"], 30.0);
    assert_eq!(summary["total_pct"], 25.0);

    let (status, _) = app.post("/grades/components", &teacher, item(10.0)).await;
    assert_eq!(status, StatusCode::OK);
    let grades = app.gradebook(&student, &course_id).await;
    assert_eq!(grades["categories"][0]["items"][3]["weight_points"], 7.5);
    assert_eq!(
        grades["students"][0]["scores"][0]["normalized_points"],
        5.625
    );

    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": items[0], "student_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (kept,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM grade_scores")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);
    let (status, _) = app
        .post("/grades/scores", &teacher, score(&items[0], Value::Null))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM grade_scores")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (status, _) = app
        .post("/grades/categories", &teacher, json!({ "course_id": course_id, "kind": "otro", "name": "Vacía", "equal_items": false }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let grades = app.gradebook(&student, &course_id).await;
    assert_eq!(
        grades["students"][0]["totals_by_category"][1]["possible"],
        0.0
    );
    assert_eq!(
        grades["students"][0]["totals_by_category"][1]["pct"],
        Value::Null
    );
}

#[tokio::test]
async fn an_equal_items_category_ignores_the_item_weight() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "pregunta", "name": "Preguntas", "equal_items": true, "total_points": 10.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let (status, item) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "P1", "max_points": 10.0, "weight_points": 0.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["weight_points"], 10.0, "{item}");
    let (status, item) = app
        .put(
            &format!("/grades/components/{}", item["id"].as_str().unwrap()),
            &teacher,
            json!({ "name": "P1", "max_points": 10.0, "weight_points": 0.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{item}");
}

#[tokio::test]
async fn an_enrolled_student_without_a_group_sees_the_course_grades() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    sqlx::query("DELETE FROM group_members WHERE user_id = ?1")
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app.grade_item(&teacher, &course_id).await;
    assert_eq!(status, StatusCode::OK);
    let student = app.login(STUDENT).await;
    let grades = app.gradebook(&student, &course_id).await;
    assert_eq!(
        grades["students"][0]["student"]["id"],
        student_id.as_str(),
        "{grades}"
    );
    assert_eq!(grades["students"][0]["total_possible"], 10.0, "{grades}");
}

#[tokio::test]
async fn only_the_course_manager_edits_the_grade_scheme() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let (_, component) = app.grade_item(&teacher, &course_id).await;
    let component_id = component["id"].as_str().unwrap();
    let category_id = component["category_id"].as_str().unwrap();
    let category_uri = format!("/grades/categories/{category_id}");
    let component_uri = format!("/grades/components/{component_id}");
    let category = json!({ "kind": "informe", "name": "Informes", "equal_items": false });
    let item = json!({ "name": "Informe 1", "max_points": 10.0, "weight_points": 5.0 });

    let (status, _) = app
        .post(
            "/grades/categories",
            &helper,
            json!({ "course_id": course_id, "kind": "informe", "name": "X", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/grades/components",
            &helper,
            json!({ "category_id": category_id, "name": "X", "max_points": 10.0, "weight_points": 1.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for (uri, body) in [(&category_uri, &category), (&component_uri, &item)] {
        let (status, _) = app.put(uri, &helper, body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        let (status, _) = app.delete(uri, &helper).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
    }
    let (status, _) = app
        .post(
            "/grades/scores",
            &helper,
            json!({ "component_id": component_id, "student_id": app.user_id(&admin, STUDENT.0).await, "raw_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, updated) = app.put(&component_uri, &teacher, item).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["weight_points"], 5.0);
    let (status, updated) = app.put(&category_uri, &teacher, category).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    for uri in [
        "/grades/categories/no-existe",
        "/grades/components/no-existe",
    ] {
        let (status, _) = app
            .put(
                uri,
                &teacher,
                json!({ "kind": "otro", "name": "X", "equal_items": false, "max_points": 1.0 }),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        let (status, _) = app.delete(uri, &teacher).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn the_course_manager_replaces_the_scale_and_the_outcomes() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let student = app.login(STUDENT).await;
    let scale_uri = format!("/grades/courses/{course_id}/scale");
    let outcomes_uri = format!("/grades/courses/{course_id}/outcomes");

    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(
        book["scale"],
        json!([
            { "label": "Excelente", "min_pct": 90.0, "passing": true },
            { "label": "Muy bueno", "min_pct": 75.0, "passing": true },
            { "label": "Bueno", "min_pct": 60.0, "passing": true },
            { "label": "Aceptable", "min_pct": 50.0, "passing": true },
            { "label": "Insuficiente", "min_pct": 30.0, "passing": false },
            { "label": "Muy insuficiente", "min_pct": 0.0, "passing": false },
        ])
    );
    assert_eq!(book["outcomes"], json!([]));

    let scale = json!({ "items": [
        { "label": "Reprueba", "min_pct": 0.0, "passing": false },
        { "label": " Aprueba ", "min_pct": 60.0, "passing": true },
    ] });
    let outcomes = json!({ "items": [
        { "label": "Exonera", "min_pct": 85.0 },
        { "label": "Reprueba", "min_pct": 0.0 },
    ] });
    for session in [&helper, &student] {
        let (status, _) = app.put(&scale_uri, session, scale.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = app.put(&outcomes_uri, session, outcomes.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let (status, saved) = app.put(&scale_uri, &teacher, scale).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let expected_scale = json!([
        { "label": "Aprueba", "min_pct": 60.0, "passing": true },
        { "label": "Reprueba", "min_pct": 0.0, "passing": false },
    ]);
    assert_eq!(saved, expected_scale);
    let (status, saved) = app.put(&outcomes_uri, &teacher, outcomes).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let expected_outcomes = json!([
        { "label": "Exonera", "min_pct": 85.0 },
        { "label": "Reprueba", "min_pct": 0.0 },
    ]);
    assert_eq!(saved, expected_outcomes);

    for items in [
        json!([]),
        json!([{ "label": "A", "min_pct": 50.0, "passing": true }]),
        json!([
            { "label": "A", "min_pct": 0.0, "passing": true },
            { "label": "B", "min_pct": 0.0, "passing": false },
        ]),
        json!([
            { "label": "A", "min_pct": 120.0, "passing": true },
            { "label": "B", "min_pct": 0.0, "passing": false },
        ]),
        json!([
            { "label": "", "min_pct": 50.0, "passing": true },
            { "label": "B", "min_pct": 0.0, "passing": false },
        ]),
        json!([
            { "label": "A", "min_pct": 50.0, "passing": true },
            { "label": "a", "min_pct": 0.0, "passing": false },
        ]),
        json!([
            { "label": "A", "min_pct": 5e-10, "passing": false },
            { "label": "B", "min_pct": 0.0, "passing": false },
        ]),
    ] {
        let (status, answer) = app
            .put(&scale_uri, &teacher, json!({ "items": items }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{items} {answer}");
    }
    for items in [
        json!([{ "label": "A", "min_pct": 0.0 }, { "label": "B", "min_pct": 50.0 }]),
        json!([{ "label": "A", "min_pct": 50.0 }, { "label": "B", "min_pct": 50.0 }, { "label": "C", "min_pct": 0.0 }]),
        json!([{ "label": "A", "min_pct": 50.0 }, { "label": "B", "min_pct": 10.0 }]),
        json!([{ "label": "A", "min_pct": 5e-10 }, { "label": "B", "min_pct": 0.0 }]),
    ] {
        let (status, answer) = app
            .put(&outcomes_uri, &teacher, json!({ "items": items }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{items} {answer}");
    }
    let (_, answer) = app
        .put(
            &outcomes_uri,
            &teacher,
            json!({ "items": [{ "label": "A", "min_pct": 50.0 }] }),
        )
        .await;
    assert_eq!(
        answer["error"], "El último estado tiene que empezar en 0 %.",
        "{answer}"
    );

    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["scale"], expected_scale);
    assert_eq!(book["outcomes"], expected_outcomes);

    let (status, saved) = app
        .put(&outcomes_uri, &teacher, json!({ "items": [] }))
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        app.gradebook(&teacher, &course_id).await["outcomes"],
        json!([])
    );

    let (status, saved) = app
        .put(
            &scale_uri,
            &teacher,
            json!({ "items": [{ "label": "Todo", "min_pct": 0.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved[0]["passing"], false, "{saved}");

    let negative_zero = |value: &Value| value["min_pct"].as_f64().unwrap().is_sign_negative();
    let (status, saved) = app
        .put(
            &scale_uri,
            &teacher,
            json!({ "items": [{ "label": "Todo", "min_pct": -0.0, "passing": true }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(!negative_zero(&saved[0]), "{saved}");
    let (status, saved) = app
        .put(
            &outcomes_uri,
            &teacher,
            json!({ "items": [{ "label": "Todo", "min_pct": -0.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(!negative_zero(&saved[0]), "{saved}");
    let book = app.gradebook(&teacher, &course_id).await;
    assert!(!negative_zero(&book["scale"][0]), "{book}");
    assert!(!negative_zero(&book["outcomes"][0]), "{book}");
}

#[tokio::test]
async fn the_student_sees_grade_and_outcome_only_once_published() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let student = app.login(STUDENT).await;
    let student_id = app.user_id(&admin, STUDENT.0).await;

    let category = |min_pct: Value| {
        json!({ "course_id": course_id, "kind": "parcial", "name": "Parciales",
                "equal_items": false, "min_pct": min_pct })
    };
    for min_pct in [json!(120.0), json!(-1.0)] {
        let (status, answer) = app
            .post("/grades/categories", &teacher, category(min_pct))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    }
    let (status, created) = app
        .post("/grades/categories", &teacher, category(json!(50.0)))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["min_pct"], 50.0);
    let category_id = created["id"].as_str().unwrap();
    let (status, answer) = app
        .put(
            &format!("/grades/categories/{category_id}"),
            &teacher,
            json!({ "kind": "parcial", "name": "Parciales", "equal_items": false, "min_pct": 100.5 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    let category_uri = format!("/grades/categories/{category_id}");
    let rename = |extra: Value| {
        let mut body = json!({ "kind": "parcial", "name": "Parciales", "equal_items": false });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body
    };
    for (extra, expected) in [
        (json!({}), json!(50.0)),
        (json!({ "min_pct": 33.333 }), json!(33.33)),
        (json!({ "min_pct": -0.004 }), json!(0.0)),
        (json!({ "min_pct": null }), Value::Null),
        (json!({}), Value::Null),
        (json!({ "min_pct": 50.0 }), json!(50.0)),
    ] {
        let (status, updated) = app.put(&category_uri, &teacher, rename(extra)).await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["min_pct"], expected, "{updated}");
    }
    let (status, rounded) = app
        .post("/grades/categories", &teacher, category(json!(12.345678)))
        .await;
    assert_eq!(status, StatusCode::OK, "{rounded}");
    assert_eq!(rounded["min_pct"], 12.35);
    let (status, _) = app
        .delete(
            &format!("/grades/categories/{}", rounded["id"].as_str().unwrap()),
            &teacher,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, item) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category_id, "name": "Parcial 1", "max_points": 10.0, "weight_points": 10.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": item["id"], "student_id": student_id, "raw_points": 4.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .put(
            &format!("/grades/courses/{course_id}/outcomes"),
            &teacher,
            json!({ "items": [{ "label": "Exonera", "min_pct": 30.0 }, { "label": "Reprueba", "min_pct": 0.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let assert_full = |book: &Value| {
        let summary = &book["students"][0];
        assert_eq!(summary["total_pct"], 40.0, "{book}");
        assert_eq!(summary["scale_label"], "Insuficiente", "{book}");
        assert_eq!(summary["passing"], false, "{book}");
        assert_eq!(summary["outcome"], "Reprueba", "{book}");
        assert_eq!(
            summary["missing_minimums"],
            json!([{ "category_id": category_id, "name": "Parciales", "min_pct": 50.0, "pct": 40.0 }]),
            "{book}"
        );
        assert_eq!(summary["totals_by_category"][0]["min_pct"], 50.0, "{book}");
        assert_eq!(book["categories"][0]["min_pct"], 50.0, "{book}");
        assert_eq!(book["scale"].as_array().unwrap().len(), 6, "{book}");
        assert_eq!(book["outcomes"].as_array().unwrap().len(), 2, "{book}");
    };
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["course"]["results_published"], false);
    assert_full(&book);

    let hidden = app.gradebook(&student, &course_id).await;
    let summary = &hidden["students"][0];
    assert_eq!(summary["total_pct"], 40.0, "{hidden}");
    for field in ["scale_label", "passing", "outcome"] {
        assert_eq!(summary[field], Value::Null, "{field} {hidden}");
    }
    assert_eq!(summary["missing_minimums"], json!([]), "{hidden}");
    assert_eq!(
        summary["totals_by_category"][0]["min_pct"],
        Value::Null,
        "{hidden}"
    );
    assert_eq!(hidden["categories"][0]["min_pct"], Value::Null, "{hidden}");
    assert_eq!(hidden["scale"], json!([]), "{hidden}");
    assert_eq!(hidden["outcomes"], json!([]), "{hidden}");

    let course_uri = format!("/academic/courses/{course_id}");
    let publish = json!({ "name": book["course"]["name"], "term": book["course"]["term"], "results_published": true });
    let (status, _) = app.post(&course_uri, &helper, publish.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        app.gradebook(&student, &course_id).await["scale"],
        json!([])
    );
    let (status, course) = app.post(&course_uri, &teacher, publish).await;
    assert_eq!(status, StatusCode::OK, "{course}");
    assert_eq!(course["results_published"], true);
    let shown = app.gradebook(&student, &course_id).await;
    assert_eq!(shown["course"]["results_published"], true);
    assert_full(&shown);
}

#[tokio::test]
async fn the_grade_scheme_validates_and_cascades() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "parcial", "name": "Parciales", "equal_items": false }),
        )
        .await;
    let category_id = category["id"].as_str().unwrap().to_string();
    let item = |weight: Value| json!({ "category_id": category_id, "name": "P", "max_points": 10.0, "weight_points": weight });
    for weight in [Value::Null, json!(0.0)] {
        let (status, answer) = app.post("/grades/components", &teacher, item(weight)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    }
    let mut items = Vec::new();
    for weight in [4.0, 6.0] {
        let (status, created) = app
            .post("/grades/components", &teacher, item(json!(weight)))
            .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        items.push(created["id"].as_str().unwrap().to_string());
    }
    for (component, points) in [(&items[0], 8.0), (&items[1], 5.0)] {
        let (status, _) = app
            .post(
                "/grades/scores",
                &teacher,
                json!({ "component_id": component, "student_id": student_id, "raw_points": points }),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["categories"][0]["total_points"], 10.0, "{book}");
    assert_eq!(
        book["categories"][0]["total_points"],
        book["students"][0]["total_possible"]
    );

    let (status, answer) = app
        .put(
            &format!("/grades/components/{}", items[0]),
            &teacher,
            json!({ "name": "P", "max_points": 7.0, "weight_points": 4.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], "hay notas que superan el nuevo máximo");
    let category_uri = format!("/grades/categories/{category_id}");
    let (status, _) = app
        .put(
            &category_uri,
            &teacher,
            json!({ "kind": "parcial", "name": "Parciales", "equal_items": true }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .put(
            &category_uri,
            &teacher,
            json!({ "kind": "parcial", "name": "Parciales", "equal_items": true, "total_points": 30.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, updated) = app
        .put(
            &category_uri,
            &teacher,
            json!({ "kind": "examen", "name": "Exámenes", "equal_items": false, "total_points": 99.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["total_points"], 30.0);
    let weights: Vec<f64> =
        sqlx::query_scalar("SELECT weight_points FROM grade_components ORDER BY position")
            .fetch_all(&app.pool)
            .await
            .unwrap();
    assert_eq!(weights, vec![15.0, 15.0]);

    let pool = &app.pool;
    let count = |sql: &'static str| async move {
        sqlx::query_scalar::<_, i64>(sql)
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let (status, refused) = app
        .delete(&format!("/grades/components/{}", items[0]), &teacher)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(refused["error"]
        .as_str()
        .unwrap()
        .contains("recargá y confirmá de nuevo"));
    assert_eq!(count("SELECT COUNT(*) FROM grade_scores").await, 2);
    let (status, _) = app
        .delete(
            &format!("/grades/components/{}?expected_scores=1", items[0]),
            &teacher,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(count("SELECT COUNT(*) FROM grade_components").await, 1);
    assert_eq!(count("SELECT COUNT(*) FROM grade_scores").await, 1);
    let (status, _) = app
        .delete(&format!("{category_uri}?expected_scores=1"), &teacher)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(count("SELECT COUNT(*) FROM grade_categories").await, 0);
    assert_eq!(count("SELECT COUNT(*) FROM grade_components").await, 0);
    assert_eq!(count("SELECT COUNT(*) FROM grade_scores").await, 0);
}

#[tokio::test]
async fn report_items_link_to_one_enabled_practice_of_the_course() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let other_id = app.new_course(TEACHER.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{other_id}/practices"),
            &teacher,
            json!({ "practice_id": "fluidos-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let mut categories = Vec::new();
    for kind in ["informe", "parcial"] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": kind, "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        categories.push(category);
    }
    let (informes, parciales) = (&categories[0], &categories[1]);
    let item = |category: &Value, max: f64, practice: Value| {
        json!({ "category_id": category["id"], "name": "I", "max_points": max,
                "weight_points": 5.0, "practice_id": practice })
    };
    let (status, linked) = app
        .post(
            "/grades/components",
            &teacher,
            item(informes, 10.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!(linked["practice_id"], "p1-partes");
    let linked_uri = format!("/grades/components/{}", linked["id"].as_str().unwrap());
    for (category, practice, error) in [
        (
            parciales,
            "p1-partes",
            "solo los ítems de informe o de pregunta se vinculan a una práctica",
        ),
        (
            informes,
            "p1-partes",
            "esa práctica ya tiene un ítem de informe",
        ),
        (
            informes,
            "fluidos-1",
            "la práctica no está habilitada en el curso",
        ),
    ] {
        let (status, answer) = app
            .post(
                "/grades/components",
                &teacher,
                item(category, 10.0, json!(practice)),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{practice}");
        assert_eq!(answer["error"], error);
    }
    let (status, free) = app
        .post(
            "/grades/components",
            &teacher,
            item(informes, 10.0, Value::Null),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{free}");
    let (status, answer) = app
        .put(
            &format!("/grades/components/{}", free["id"].as_str().unwrap()),
            &teacher,
            item(informes, 10.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], "esa práctica ya tiene un ítem de informe");
    let (status, kept) = app
        .put(
            &linked_uri,
            &teacher,
            item(informes, 10.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["practice_id"], "p1-partes");
    sqlx::query(
        "INSERT INTO course_practices (course_id, practice_id, enabled, created_at) \
         VALUES (?1, 'fluidos-1', 1, 'x')",
    )
    .bind(&course_id)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE course_practices SET enabled = 0 WHERE course_id = ?1")
        .bind(&course_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, kept) = app
        .put(
            &linked_uri,
            &teacher,
            item(informes, 10.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["practice_id"], "p1-partes");
    let (status, answer) = app
        .put(
            &format!("/grades/components/{}", free["id"].as_str().unwrap()),
            &teacher,
            item(informes, 10.0, json!("fluidos-1")),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "la práctica no está habilitada en el curso"
    );
    for sql in [
        "UPDATE course_practices SET enabled = 1 WHERE practice_id = 'fluidos-1'",
        "UPDATE practices SET status = 'archivada' WHERE id = 'fluidos-1'",
    ] {
        sqlx::query(sql).execute(&app.pool).await.unwrap();
    }
    let (status, answer) = app
        .put(
            &format!("/grades/components/{}", free["id"].as_str().unwrap()),
            &teacher,
            item(informes, 10.0, json!("fluidos-1")),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");

    let score = |points: f64| json!({ "component_id": linked["id"], "student_id": student_id, "raw_points": points });
    let (status, _) = app.post("/grades/scores", &teacher, score(8.0)).await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE grade_scores SET source = 'informe'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app.post("/grades/scores", &teacher, score(9.0)).await;
    assert_eq!(status, StatusCode::OK);
    let book = app.gradebook(&teacher, &course_id).await;
    let cell = book["students"][0]["scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["component_id"] == linked["id"])
        .unwrap()
        .clone();
    assert_eq!(cell["raw_points"], 9.0, "{cell}");
    assert_eq!(cell["source"], "manual");
    assert_eq!(
        book["categories"][0]["items"][0]["practice_id"],
        "p1-partes"
    );

    let (status, answer) = app
        .put(
            &linked_uri,
            &teacher,
            item(informes, 8.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], "hay notas que superan el nuevo máximo");

    let report_scores = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM grade_scores WHERE source = 'informe'")
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    sqlx::query("UPDATE grade_scores SET source = 'informe'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, kept) = app
        .put(
            &linked_uri,
            &teacher,
            json!({ "name": "I", "max_points": 10.0, "weight_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["practice_id"], "p1-partes");
    assert_eq!(report_scores().await, 1);
    let (status, stale) = app
        .put(&linked_uri, &teacher, item(informes, 10.0, Value::Null))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        stale["error"],
        "Hay 1 nota cargada en el ítem; recargá y confirmá de nuevo."
    );
    assert_eq!(report_scores().await, 1);
    let mut unlink = item(informes, 10.0, Value::Null);
    unlink["expected_scores"] = json!(1);
    let (status, cleared) = app.put(&linked_uri, &teacher, unlink).await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["practice_id"], Value::Null);
    assert_eq!(report_scores().await, 0);
    let all_scores = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM grade_scores")
            .fetch_one(&app.pool)
            .await
            .unwrap()
    };
    assert_eq!(all_scores().await, 0);
    let (status, blank) = app
        .post(
            "/grades/components",
            &teacher,
            item(informes, 10.0, json!(" ")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{blank}");
    assert_eq!(blank["practice_id"], Value::Null);
    let (status, blank) = app
        .put(
            &format!("/grades/components/{}", free["id"].as_str().unwrap()),
            &teacher,
            item(informes, 10.0, json!("")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{blank}");
    assert_eq!(blank["practice_id"], Value::Null);
    sqlx::query("UPDATE course_practices SET enabled = 1 WHERE practice_id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, relinked) = app
        .put(
            &linked_uri,
            &teacher,
            item(informes, 10.0, json!("p1-partes")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{relinked}");
    assert_eq!(relinked["practice_id"], "p1-partes");
    let (status, _) = app.post("/grades/scores", &teacher, score(8.0)).await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE grade_scores SET source = 'informe'")
        .execute(&app.pool)
        .await
        .unwrap();

    let category_uri = format!("/grades/categories/{}", informes["id"].as_str().unwrap());
    let retype = |expected: i64| json!({ "kind": "otro", "name": "Otros", "equal_items": false, "expected_scores": expected });
    let (status, stale) = app.put(&category_uri, &teacher, retype(0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        stale["error"],
        "Hay 1 nota cargada en la categoría; recargá y confirmá de nuevo."
    );
    assert_eq!(report_scores().await, 1);
    let (status, _) = app.put(&category_uri, &teacher, retype(1)).await;
    assert_eq!(status, StatusCode::OK);
    let links: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM grade_components WHERE practice_id IS NOT NULL")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(links, 0);
    assert_eq!(report_scores().await, 0);
    assert_eq!(all_scores().await, 0);
}

#[tokio::test]
async fn linking_an_item_copies_reviews_already_graded() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let teacher_id = app.user_id(&app.login(ADMIN).await, TEACHER.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices"),
            &teacher,
            json!({ "practice_id": "fluidos-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
         VALUES (?1, ?2, 'member', 'accepted', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(&id)
    .bind(&teacher_id)
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let item = |practice: Value| {
        json!({ "category_id": category["id"], "name": "Informe", "max_points": 10.0,
                "weight_points": 5.0, "practice_id": practice, "expected_scores": 1 })
    };
    let points = |component: &Value, user: &str| {
        let (pool, component, user) = (&app.pool, component["id"].clone(), user.to_string());
        async move {
            sqlx::query_as::<_, (f64, String)>(
                "SELECT raw_points, source FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
            )
            .bind(component.as_str().unwrap())
            .bind(user)
            .fetch_optional(pool)
            .await
            .unwrap()
        }
    };
    let report = |points: f64| Some((points, "informe".to_string()));
    let review = |status: &str, score: f64| {
        let uri = format!("/submissions/{id}/review");
        let body = json!({ "status": status, "teacher_comment": "", "score": score });
        let (app, teacher) = (&app, &teacher);
        async move { app.post(&uri, teacher, body).await }
    };

    let (_, first) = app
        .post("/grades/components", &teacher, item(json!("p1-partes")))
        .await;
    let first_uri = format!("/grades/components/{}", first["id"].as_str().unwrap());
    let (status, _) = review("aprobada", 7.0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&first, &student_id).await, report(7.0));
    assert_eq!(points(&first, &teacher_id).await, None);
    let (status, _) = app.put(&first_uri, &teacher, item(Value::Null)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&first, &student_id).await, None);
    let (status, _) = app
        .put(&first_uri, &teacher, item(json!("p1-partes")))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&first, &student_id).await, report(7.0));
    let (status, _) = app.put(&first_uri, &teacher, item(Value::Null)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&first, &student_id).await, None);

    let (status, reviewed) = review("aprobada", 7.0).await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    assert_eq!(reviewed["status"], "aprobada");
    assert_eq!(reviewed["report_item"], Value::Null);
    assert_eq!(reviewed["score"], 7.0);
    let (_, own) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(own["score"], Value::Null, "{own}");
    assert_eq!(own["report_grade"], Value::Null);
    let (_, list) = app.get("/submissions", Some(&student)).await;
    let listed = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id.as_str())
        .unwrap();
    assert_eq!(listed["score"], Value::Null);
    let (status, answer) = review("aprobada", 8.0).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "la práctica no tiene un ítem de informe vinculado"
    );
    let (status, cleared) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            json!({ "status": "aprobada", "teacher_comment": "", "score": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["score"], Value::Null);
    let (status, _) = review("aprobada", 7.0).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    sqlx::query("UPDATE submissions SET score = 7 WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();

    let (status, second) = app
        .post("/grades/components", &teacher, item(json!("p1-partes")))
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(points(&second, &student_id).await, report(7.0));
    assert_eq!(points(&second, &teacher_id).await, None);

    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": second["id"], "student_id": student_id, "raw_points": 3.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        points(&second, &student_id).await,
        Some((3.0, "manual".into()))
    );
    sqlx::query("UPDATE submissions SET practice_id = 'fluidos-1', score = 6 WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, moved) = app
        .put(
            &format!("/grades/components/{}", second["id"].as_str().unwrap()),
            &teacher,
            item(json!("fluidos-1")),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(points(&second, &student_id).await, report(6.0));
}

async fn scheme_rows(app: &TestApp) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT json_array(id, kind, name, equal_items, total_points, position) FROM grade_categories \
         UNION ALL SELECT json_array(id, name, max_points, weight_points, position, practice_id) FROM grade_components \
         UNION ALL SELECT json_array(component_id, student_id, raw_points, source) FROM grade_scores \
         ORDER BY 1",
    )
    .fetch_all(&app.pool)
    .await
    .unwrap()
}

fn scheme_seen(book: &Value) -> Value {
    book["categories"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|category| {
            category["items"].as_array().unwrap().iter().map(|item| {
                json!({ "id": item["id"], "weight_points": item["weight_points"],
                        "practice_id": item["practice_id"], "kind": category["kind"] })
            })
        })
        .collect()
}

fn scheme_item(kind: &str, name: &str, max: f64, weight: f64, practice: Value) -> Value {
    json!({ "kind": kind, "category_name": format!("Categoría {kind}"), "name": name,
            "max_points": max, "weight_points": weight, "practice_id": practice })
}

#[tokio::test]
async fn the_scheme_table_creates_categories_and_items_in_one_call() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices"),
            &teacher,
            json!({ "practice_id": "fluidos-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let uri = format!("/grades/courses/{course_id}/items");
    let (status, answer) = app
        .put(
            &uri,
            &teacher,
            json!({ "expected": [], "weights": [], "add": [
                scheme_item("informe", "Informe – Partes", 10.0, 5.0, json!("p1-partes")),
                scheme_item("pregunta", "Pregunta 1 – Partes", 4.0, 2.5, json!("p1-partes")),
                scheme_item("informe", "Informe – Fluidos", 12.0, 7.5, json!("fluidos-1")),
                scheme_item("pregunta", "Pregunta 2 – Partes", 4.0, 2.5, json!("p1-partes")),
                scheme_item("examen", "Examen", 100.0, 40.0, Value::Null),
            ] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({ "status": "ok" }));

    let book = app.gradebook(&teacher, &course_id).await;
    let shown: Vec<Value> = book["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|category| {
            let items: Vec<Value> = category["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| {
                    json!([
                        i["name"],
                        i["max_points"],
                        i["weight_points"],
                        i["practice_id"],
                        i["position"]
                    ])
                })
                .collect();
            json!([
                category["kind"],
                category["name"],
                category["equal_items"],
                category["min_pct"],
                category["position"],
                items
            ])
        })
        .collect();
    assert_eq!(
        json!(shown),
        json!([
            [
                "informe",
                "Categoría informe",
                false,
                null,
                1,
                [
                    ["Informe – Partes", 10.0, 5.0, "p1-partes", 1],
                    ["Informe – Fluidos", 12.0, 7.5, "fluidos-1", 2]
                ]
            ],
            [
                "pregunta",
                "Categoría pregunta",
                false,
                null,
                2,
                [
                    ["Pregunta 1 – Partes", 4.0, 2.5, "p1-partes", 1],
                    ["Pregunta 2 – Partes", 4.0, 2.5, "p1-partes", 2]
                ]
            ],
            [
                "examen",
                "Categoría examen",
                false,
                null,
                3,
                [["Examen", 100.0, 40.0, null, 1]]
            ]
        ])
    );
}

#[tokio::test]
async fn a_rejected_scheme_table_leaves_the_course_as_it_was() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let other_id = app.new_course(TEACHER.0).await;
    let (_, foreign) = app.grade_item(&teacher, &other_id).await;
    let uri = format!("/grades/courses/{course_id}/items");
    let informe = || scheme_item("informe", "Informe – Partes", 10.0, 5.0, json!("p1-partes"));
    let parcial = |weight: f64| scheme_item("parcial", "Parcial 1", 10.0, weight, Value::Null);
    let first = json!({ "expected": [], "add": [informe()], "weights": [] });
    let (status, answer) = app.put(&uri, &teacher, first.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let book = app.gradebook(&teacher, &course_id).await;
    let item_id = book["categories"][0]["items"][0]["id"].clone();
    let weight = |id: &Value, points: f64| json!({ "id": id, "weight_points": points });
    let seen = scheme_seen(&book);
    let before = scheme_rows(&app).await;

    let stale = "El esquema cambió mientras lo editabas. Revisá la tabla y volvé a guardar.";
    let gone = "Uno de los ítems ya no existe en este curso.";
    let many: Vec<Value> = (0..501).map(|_| parcial(1.0)).collect();
    for (body, error) in [
        (first, stale),
        (
            json!({ "expected": [seen[0], seen[0]], "add": [parcial(5.0)], "weights": [] }),
            stale,
        ),
        (
            json!({ "expected": seen, "add": [parcial(5.0), parcial(5.0), scheme_item("parcial", " ", 10.0, 5.0, Value::Null)], "weights": [] }),
            "Ítem 3: el item necesita nombre y una escala de al menos 0,01",
        ),
        (
            json!({ "expected": seen, "add": [parcial(5.0), informe()], "weights": [weight(&item_id, 9.0)] }),
            "\"Informe – Partes\": esa práctica ya tiene un ítem de informe",
        ),
        (
            json!({ "expected": seen, "add": [parcial(5.0)], "weights": [weight(&item_id, 9.0), weight(&foreign["id"], 9.0)] }),
            gone,
        ),
        (
            json!({ "expected": seen, "add": [], "weights": [weight(&json!("no-existe"), 9.0)] }),
            gone,
        ),
        (
            json!({ "expected": seen, "add": [], "weights": [weight(&item_id, 9.0), weight(&item_id, 8.0)] }),
            "Hay un ítem repetido en los cambios.",
        ),
        (
            json!({ "expected": seen, "add": [], "weights": [] }),
            "No hay cambios para guardar.",
        ),
        (
            json!({ "expected": seen, "add": many, "weights": [] }),
            "Se pueden guardar hasta 500 cambios por vez.",
        ),
        (
            json!({ "expected": seen, "add": [], "weights": [weight(&item_id, 0.0)] }),
            "\"Informe – Partes\": el aporte del item tiene que ser al menos 0,01",
        ),
        (
            json!({ "expected": seen, "add": [parcial(0.0)], "weights": [] }),
            "\"Parcial 1\": el aporte del item tiene que ser al menos 0,01",
        ),
        (
            json!({ "expected": seen, "add": [scheme_item("tarea", "Tarea", 10.0, 5.0, Value::Null)], "weights": [] }),
            "\"Tarea\": la categoria necesita nombre y un tipo valido",
        ),
        (
            json!({ "expected": seen, "add": [scheme_item("parcial", "Parcial 1", 0.0, 5.0, Value::Null)], "weights": [] }),
            "\"Parcial 1\": el item necesita nombre y una escala de al menos 0,01",
        ),
    ] {
        let (status, answer) = app.put(&uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}: {answer}");
        assert_eq!(answer["error"], error);
        assert_eq!(scheme_rows(&app).await, before, "{error}");
    }

    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    for login in [("ayudante@quantify.local", "clave-segura"), STUDENT] {
        let session = app.login(login).await;
        let body = json!({ "expected": seen, "add": [parcial(5.0)], "weights": [] });
        let (status, _) = app.put(&uri, &session, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{}", login.0);
    }
    assert_eq!(scheme_rows(&app).await, before);
}

#[tokio::test]
async fn the_scheme_table_makes_only_the_touched_equal_categories_individual() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let mut parciales = Vec::new();
    for (kind, name) in [
        ("pregunta", "Preguntas"),
        ("parcial", "Parciales"),
        ("otro", "Otros"),
        ("pregunta", "Más preguntas"),
    ] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": name, "equal_items": true, "total_points": 15.0 }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        for n in 1..=2 {
            let (status, item) = app
                .post(
                    "/grades/components",
                    &teacher,
                    json!({ "category_id": category["id"], "name": format!("{name} {n}"), "max_points": 10.0 }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{item}");
            if kind == "parcial" {
                parciales.push(item["id"].clone());
            }
        }
    }
    let (status, answer) = app
        .put(
            &format!("/grades/courses/{course_id}/items"),
            &teacher,
            json!({ "expected": scheme_seen(&app.gradebook(&teacher, &course_id).await),
                    "add": [scheme_item("pregunta", "Nueva", 3.0, 3.0, Value::Null)],
                    "weights": [{ "id": parciales[1], "weight_points": 9.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let book = app.gradebook(&teacher, &course_id).await;
    let shown: Vec<Value> = book["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|category| {
            let weights: Vec<&Value> = category["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| &item["weight_points"])
                .collect();
            json!([
                category["name"],
                category["equal_items"],
                category["total_points"],
                weights
            ])
        })
        .collect();
    assert_eq!(
        json!(shown),
        json!([
            ["Preguntas", false, 18.0, [7.5, 7.5, 3.0]],
            ["Parciales", false, 16.5, [7.5, 9.0]],
            ["Otros", true, 15.0, [7.5, 7.5]],
            ["Más preguntas", true, 15.0, [7.5, 7.5]]
        ])
    );
}

#[tokio::test]
async fn a_new_question_goes_to_the_category_that_already_has_its_practice() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    for practice in ["p1-partes", "fluidos-1"] {
        let (status, answer) = app
            .post(
                &format!("/academic/courses/{course_id}/practices"),
                &teacher,
                json!({ "practice_id": practice }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    for (name, equal, practice) in [
        ("Iguales", true, Value::Null),
        ("Propias", false, json!("p1-partes")),
        ("Repetidas", false, json!("p1-partes")),
    ] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": "pregunta", "name": name, "equal_items": equal, "total_points": 15.0 }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        let (status, item) = app
            .post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category["id"], "name": name, "max_points": 10.0, "weight_points": 2.0, "practice_id": practice }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
    }
    let save = |practice: &'static str| {
        let (app, teacher, course_id) = (&app, &teacher, &course_id);
        async move {
            let (status, answer) = app
                .put(
                    &format!("/grades/courses/{course_id}/items"),
                    teacher,
                    json!({ "expected": scheme_seen(&app.gradebook(teacher, course_id).await),
                            "add": [scheme_item("pregunta", "Nueva", 3.0, 3.0, json!(practice))],
                            "weights": [] }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{answer}");
            let book = app.gradebook(teacher, course_id).await;
            let shown: Vec<Value> = book["categories"]
                .as_array()
                .unwrap()
                .iter()
                .map(|category| {
                    json!([
                        category["name"],
                        category["equal_items"],
                        category["total_points"],
                        category["items"].as_array().unwrap().len()
                    ])
                })
                .collect();
            json!(shown)
        }
    };
    assert_eq!(
        save("p1-partes").await,
        json!([
            ["Iguales", true, 15.0, 1],
            ["Propias", false, 5.0, 2],
            ["Repetidas", false, 2.0, 1]
        ])
    );
    assert_eq!(
        save("fluidos-1").await,
        json!([
            ["Iguales", false, 18.0, 2],
            ["Propias", false, 5.0, 2],
            ["Repetidas", false, 2.0, 1]
        ])
    );
}

#[tokio::test]
async fn the_scheme_table_notices_every_change_made_by_someone_else() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let category = |equal: bool| json!({ "course_id": course_id, "kind": "parcial", "name": "Parciales", "equal_items": equal, "total_points": 10.0 });
    let (status, created) = app
        .post("/grades/categories", &teacher, category(true))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let category_uri = format!("/grades/categories/{}", created["id"].as_str().unwrap());
    let item = |name: &str, weight: f64| json!({ "category_id": created["id"], "name": name, "max_points": 10.0, "weight_points": weight });
    let mut ids = Vec::new();
    for name in ["Parcial 1", "Parcial 2", "Parcial 3"] {
        let (status, item) = app
            .post("/grades/components", &teacher, item(name, 1.0))
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
        ids.push(item["id"].as_str().unwrap().to_string());
    }
    let uri = format!("/grades/courses/{course_id}/items");
    let save = |seen: Value| {
        let body = json!({ "expected": seen, "weights": [],
            "add": [scheme_item("examen", "Examen", 10.0, 5.0, Value::Null)] });
        let (app, teacher, uri) = (&app, &teacher, &uri);
        async move { app.put(uri, teacher, body).await }
    };
    let seen = || async { scheme_seen(&app.gradebook(&teacher, &course_id).await) };
    let rejected = |seen: Value| {
        let (app, save) = (&app, &save);
        async move {
            let before = scheme_rows(app).await;
            let (status, answer) = save(seen).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
            assert_eq!(
                answer["error"],
                "El esquema cambió mientras lo editabas. Revisá la tabla y volvé a guardar."
            );
            assert_eq!(scheme_rows(app).await, before);
        }
    };

    let (status, answer) = save(seen().await).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let (status, _) = app.put(&category_uri, &teacher, category(false)).await;
    assert_eq!(status, StatusCode::OK);
    let old = seen().await;
    let first_uri = format!("/grades/components/{}", ids[0]);
    let (status, _) = app.put(&first_uri, &teacher, item("Parcial 1", 6.0)).await;
    assert_eq!(status, StatusCode::OK);
    rejected(old).await;

    let old = seen().await;
    let (status, _) = app.put(&category_uri, &teacher, category(true)).await;
    assert_eq!(status, StatusCode::OK);
    rejected(old).await;

    let old = seen().await;
    let (status, _) = app.delete(&first_uri, &teacher).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post("/grades/components", &teacher, item("Parcial 4", 1.0))
        .await;
    assert_eq!(status, StatusCode::OK);
    rejected(old).await;

    let old = seen().await;
    let mut questions = category(true);
    questions["kind"] = json!("pregunta");
    let (status, _) = app.put(&category_uri, &teacher, questions).await;
    assert_eq!(status, StatusCode::OK);
    rejected(old).await;

    let old = seen().await;
    let mut linked = item("Parcial 2", 1.0);
    linked["practice_id"] = json!("p1-partes");
    let (status, answer) = app
        .put(&format!("/grades/components/{}", ids[1]), &teacher, linked)
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    rejected(old).await;

    for field in ["practice_id", "kind"] {
        let mut partial = seen().await;
        partial[0].as_object_mut().unwrap().remove(field);
        let (status, _) = save(partial).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
    }
    let (status, answer) = save(seen().await).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn grade_points_have_an_upper_limit() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let error = "Los puntos no pueden superar 100.000.";
    let named = format!("\"Parcial 1\": {error}");
    let (limit, over) = (100_000.0, 100_000.5);

    let category = |total: f64| json!({ "course_id": course_id, "kind": "otro", "name": "Otros", "equal_items": true, "total_points": total });
    let (status, equal) = app
        .post("/grades/categories", &teacher, category(limit))
        .await;
    assert_eq!(status, StatusCode::OK, "{equal}");
    let equal_uri = format!("/grades/categories/{}", equal["id"].as_str().unwrap());
    let (_, created) = app.grade_item(&teacher, &course_id).await;
    let item_uri = format!("/grades/components/{}", created["id"].as_str().unwrap());
    let item = |max: f64, weight: f64| json!({ "category_id": created["category_id"], "name": "I", "max_points": max, "weight_points": weight });
    let (status, answer) = app.put(&item_uri, &teacher, item(limit, limit)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let uri = format!("/grades/courses/{course_id}/items");
    let table = |seen: &Value, max: f64, added: f64, changed: f64| {
        json!({ "expected": seen,
                "add": [scheme_item("parcial", "Parcial 1", max, added, Value::Null)],
                "weights": [{ "id": created["id"], "weight_points": changed }] })
    };
    let seen = scheme_seen(&app.gradebook(&teacher, &course_id).await);
    let before = scheme_rows(&app).await;
    for points in [over, 1e300] {
        for (method, uri, body, error) in [
            (Method::POST, "/grades/categories", category(points), error),
            (Method::PUT, &equal_uri, category(points), error),
            (Method::POST, "/grades/components", item(points, 5.0), error),
            (
                Method::POST,
                "/grades/components",
                item(10.0, points),
                error,
            ),
            (Method::PUT, &item_uri, item(points, 5.0), error),
            (Method::PUT, &item_uri, item(10.0, points), error),
            (Method::PUT, &uri, table(&seen, points, 5.0, 5.0), &named),
            (Method::PUT, &uri, table(&seen, 10.0, points, 5.0), &named),
            (
                Method::PUT,
                &uri,
                table(&seen, 10.0, 5.0, points),
                &format!("\"I\": {error}"),
            ),
        ] {
            let (status, answer) = app.send(method, uri, Some(&teacher), Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
            assert_eq!(answer["error"], error, "{uri}");
            assert_eq!(scheme_rows(&app).await, before, "{uri}");
        }
    }
    let (status, answer) = app
        .put(&uri, &teacher, table(&seen, limit, limit, limit))
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn the_scheme_table_changes_weights_without_touching_scales_or_scores() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (_, item) = app.grade_item(&teacher, &course_id).await;
    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": item["id"], "student_id": student_id, "raw_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let before = app.gradebook(&teacher, &course_id).await;
    assert_eq!(before["students"][0]["total_points"], 5.0, "{before}");

    let (status, answer) = app
        .put(
            &format!("/grades/courses/{course_id}/items"),
            &teacher,
            json!({ "expected": scheme_seen(&before),
                    "add": [],
                    "weights": [{ "id": item["id"], "weight_points": 30.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let after = app.gradebook(&teacher, &course_id).await;
    let changed = &after["categories"][0]["items"][0];
    assert_eq!(changed["max_points"], 10.0);
    assert_eq!(changed["weight_points"], 30.0);
    let summary = &after["students"][0];
    assert_eq!(summary["scores"][0]["raw_points"], 5.0, "{after}");
    assert_eq!(summary["total_points"], 15.0, "{after}");
    assert_eq!(summary["total_possible"], 30.0, "{after}");
}

#[tokio::test]
async fn the_scheme_table_brings_the_grades_of_approved_reports() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    sqlx::query(
        "UPDATE submissions SET status = 'aprobada', score = 7, reviewed_at = '2026-01-01T00:00:00Z' WHERE id = ?1",
    )
    .bind(created["id"].as_str().unwrap())
    .execute(&app.pool)
    .await
    .unwrap();
    let uri = format!("/grades/courses/{course_id}/items");
    let body = |max: f64| {
        json!({ "expected": [], "weights": [], "add": [
            scheme_item("informe", "Informe – Partes", max, 5.0, json!("p1-partes"))
        ] })
    };

    let (status, answer) = app.put(&uri, &teacher, body(6.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    let error = answer["error"].as_str().unwrap();
    assert!(
        error.starts_with("\"Informe – Partes\": hay revisiones de informe con puntos que superan"),
        "{error}"
    );
    assert!(scheme_rows(&app).await.is_empty());

    let (status, answer) = app.put(&uri, &teacher, body(10.0)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let scores: Vec<(f64, String)> = sqlx::query_as("SELECT raw_points, source FROM grade_scores")
        .fetch_all(&app.pool)
        .await
        .unwrap();
    assert_eq!(scores, [(7.0, "informe".to_string())]);
}

#[tokio::test]
async fn the_last_saved_review_feeds_the_gradebook() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let other_id = app.new_student(&teacher, "otro@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &other_id).await;
    let student = app.login(STUDENT).await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;
    let (_, a) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let (_, b) = app.form_submission(&other, &course_id, &group_id, 3).await;
    let (a, b) = (a["id"].as_str().unwrap(), b["id"].as_str().unwrap());
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
         VALUES (?1, ?2, 'member', 'accepted', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(b)
    .bind(&student_id)
    .execute(&app.pool)
    .await
    .unwrap();
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
        )
        .await;
    let (status, component) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "Informe P1", "max_points": 10.0,
                    "weight_points": 5.0, "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{component}");
    let review = |submission: &str, score: f64| {
        let uri = format!("/submissions/{submission}/review");
        let body = json!({ "status": "aprobada", "teacher_comment": "", "score": score });
        let (app, teacher) = (&app, &teacher);
        async move { app.post(&uri, teacher, body).await }
    };
    let points = || async {
        sqlx::query_scalar::<_, f64>(
            "SELECT raw_points FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
        )
        .bind(component["id"].as_str().unwrap())
        .bind(&student_id)
        .fetch_optional(&app.pool)
        .await
        .unwrap()
    };

    let (status, _) = review(a, 6.0).await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let (status, _) = review(b, 8.0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points().await, Some(8.0));
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let (status, _) = review(a, 9.0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points().await, Some(9.0));
}

#[tokio::test]
async fn the_review_grades_the_report_of_each_accepted_member() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    let third_id = app.new_student(&teacher, "tercero@quantify.local").await;
    for id in [&partner_id, &third_id] {
        app.enroll(&teacher, &course_id, &group_id, id).await;
    }
    let student = app.login(STUDENT).await;
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let third = app.login(("tercero@quantify.local", "clave-segura")).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (_, other) = app.form_submission(&third, &course_id, &group_id, 3).await;
    let other_id = other["id"].as_str().unwrap().to_string();
    let members_uri = format!("/submissions/{id}/members");
    let (status, _) = app
        .post(&members_uri, &teacher, json!({ "user_id": partner_id }))
        .await;
    assert_eq!(status, StatusCode::OK);

    let review = |submission: &str, score: Value| {
        let uri = format!("/submissions/{submission}/review");
        let body = json!({ "status": "aprobada", "teacher_comment": "", "score": score });
        let (app, teacher) = (&app, &teacher);
        async move { app.post(&uri, teacher, body).await }
    };
    let (status, answer) = review(&id, json!(7.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "la práctica no tiene un ítem de informe vinculado"
    );

    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let item = |practice: Value| {
        json!({ "category_id": category["id"], "name": "Informe P1", "max_points": 10.0,
                "weight_points": 5.0, "practice_id": practice })
    };
    let (status, component) = app
        .post("/grades/components", &teacher, item(json!("p1-partes")))
        .await;
    assert_eq!(status, StatusCode::OK, "{component}");
    let component_id = component["id"].as_str().unwrap().to_string();

    let points = |user: &str| {
        let (pool, component_id, user) = (&app.pool, &component_id, user.to_string());
        async move {
            sqlx::query_as::<_, (f64, String)>(
                "SELECT raw_points, source FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
            )
            .bind(component_id)
            .bind(user)
            .fetch_optional(pool)
            .await
            .unwrap()
        }
    };
    let report = |points: f64| Some((points, "informe".to_string()));

    for score in [11.0, -1.0] {
        let (status, answer) = review(&id, json!(score)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(answer["error"], "los puntos tienen que estar entre 0 y 10");
    }
    let observed = || {
        let uri = format!("/submissions/{id}/review");
        let body = json!({ "status": "observada", "teacher_comment": "", "score": 4.0 });
        let (app, teacher) = (&app, &teacher);
        async move { app.post(&uri, teacher, body).await }
    };
    let (status, _) = observed().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&student_id).await, None);
    let seen = || async {
        let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
        let (_, list) = app.get("/submissions", Some(&student)).await;
        let listed = list
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id.as_str())
            .unwrap()["score"]
            .clone();
        (detail["score"].clone(), listed)
    };
    assert_eq!(seen().await, (Value::Null, Value::Null));
    let (_, staff) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert_eq!(staff["score"], 4.0);
    review(&id, json!(4.0)).await;
    assert_eq!(seen().await, (Value::Null, Value::Null));
    assert_eq!(points(&student_id).await, report(4.0));
    let (status, reviewed) = review(&id, json!(7.0)).await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    assert_eq!(
        reviewed["report_item"]["component_id"],
        component_id.as_str()
    );
    assert_eq!(reviewed["report_item"]["name"], "Informe P1");
    assert_eq!(reviewed["report_item"]["max_points"], 10.0);
    assert_eq!(points(&student_id).await, report(7.0));
    assert_eq!(points(&partner_id).await, None);
    sqlx::query("UPDATE submissions SET course_id = NULL")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, legacy) = review(&id, json!(8.0)).await;
    assert_eq!(status, StatusCode::OK, "{legacy}");
    assert_eq!(legacy["report_item"]["component_id"], component_id.as_str());
    assert_eq!(points(&student_id).await, report(8.0));
    sqlx::query("UPDATE grade_scores SET comment = 'bien' WHERE student_id = ?1")
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    observed().await;
    assert_eq!(points(&student_id).await, None);

    let manual = |raw: Value| json!({ "component_id": component_id, "student_id": student_id, "raw_points": raw });
    let (status, _) = app
        .post("/grades/scores", &teacher, manual(json!(5.0)))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, blocked) = review(&id, json!(9.0)).await;
    assert_eq!(points(&student_id).await, Some((5.0, "manual".into())));
    assert_eq!(
        blocked["manual_report_members"],
        json!(["Estudiante de prueba"])
    );
    assert_eq!(blocked["report_grade"], Value::Null);
    let (_, own) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(own["manual_report_members"], json!([]));
    assert_eq!(own["score"], Value::Null);
    assert_eq!(
        own["report_grade"],
        json!({ "raw_points": 5.0, "max_points": 10.0 })
    );
    observed().await;
    let (_, own) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(points(&student_id).await, Some((5.0, "manual".into())));
    assert_eq!(own["report_grade"], Value::Null, "{own}");
    review(&id, json!(9.0)).await;
    sqlx::query("UPDATE grade_scores SET comment = 'revisar' WHERE student_id = ?1")
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app
        .post("/grades/scores", &teacher, manual(Value::Null))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&student_id).await, report(9.0));
    let comment: Option<String> =
        sqlx::query_scalar("SELECT comment FROM grade_scores WHERE student_id = ?1")
            .bind(&student_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(comment.as_deref(), Some("revisar"));
    review(&id, json!(9.0)).await;
    assert_eq!(points(&student_id).await, report(9.0));

    let (status, _) = app
        .post("/grades/scores", &teacher, manual(json!(4.0)))
        .await;
    assert_eq!(status, StatusCode::OK);
    let mut lower = item(json!("p1-partes"));
    lower["max_points"] = json!(5.0);
    let (status, answer) = app
        .put(
            &format!("/grades/components/{component_id}"),
            &teacher,
            lower,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "hay revisiones de informe con puntos que superan el máximo del ítem: \
         Estudiante de prueba (Grupo 1, subgrupo 2): 9 puntos"
    );
    let (status, _) = app
        .post("/grades/scores", &teacher, manual(Value::Null))
        .await;
    assert_eq!(status, StatusCode::OK);
    review(&id, json!(9.0)).await;
    assert_eq!(points(&student_id).await, report(9.0));
    let (status, _) = app
        .post("/grades/scores", &teacher, manual(json!(9.0)))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&student_id).await, report(9.0));
    review(&id, json!(8.0)).await;
    assert_eq!(points(&student_id).await, report(8.0));
    review(&id, json!(9.0)).await;

    let (status, _) = app
        .post(&format!("/submissions/{id}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&partner_id).await, report(9.0));
    let remove = |submission: &str, user: &str| {
        let uri = format!("/submissions/{submission}/members/remove");
        let body = json!({ "user_id": user });
        let (app, teacher) = (&app, &teacher);
        async move { app.post(&uri, teacher, body).await }
    };
    let (status, _) = remove(&id, &partner_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&partner_id).await, None);

    review(&other_id, json!(6.0)).await;
    assert_eq!(points(&third_id).await, report(6.0));
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
         VALUES (?1, ?2, 'member', 'accepted', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(&other_id)
    .bind(&student_id)
    .execute(&app.pool)
    .await
    .unwrap();
    review(&other_id, json!(6.0)).await;
    assert_eq!(points(&student_id).await, report(6.0));
    let (status, _) = remove(&other_id, &student_id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(points(&student_id).await, report(9.0));

    sqlx::query(
        "UPDATE submissions SET status = 'pendiente', results_visible_to_student = 0 WHERE id = ?1",
    )
    .bind(&id)
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        app.delete(&format!("/submissions/{id}"), &student).await.0,
        StatusCode::OK
    );
    assert_eq!(points(&student_id).await, None);
    assert_eq!(points(&third_id).await, report(6.0));

    let seen: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM grade_scores WHERE component_id = ?1 AND source = 'informe'",
    )
    .bind(&component_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let mut unlink = item(Value::Null);
    unlink["expected_scores"] = json!(seen);
    let (status, unlinked) = app
        .put(
            &format!("/grades/components/{component_id}"),
            &teacher,
            unlink,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{unlinked}");
    let (status, detail) = app
        .get(&format!("/submissions/{other_id}"), Some(&teacher))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["report_item"], Value::Null);
    let (status, _) = review(&other_id, json!(7.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = review(&other_id, json!(6.0)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_teacher_manages_instruments_and_scales() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let other_id = &app.new_course(TEACHER.0).await;

    let instrument = |kind: &str| json!({ "course_id": course_id, "name": "Regla", "kind": kind, "quantity": "longitud", "unit": "mm" });
    let (status, _) = app.post("/instruments", &teacher, instrument("otro")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, created) = app
        .post("/instruments", &teacher, instrument("analogico"))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/instruments/{id}"),
            &teacher,
            json!({ "name": "Regla 30 cm", "kind": "analogico", "quantity": "longitud", "unit": "mm" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let scale =
        |step: f64| json!({ "label": "1 mm", "step": step, "b_model": "resolucion", "unit": "mm" });
    let (status, _) = app
        .post(&format!("/instruments/{id}/scales"), &teacher, scale(0.0))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, created_scale) = app
        .post(&format!("/instruments/{id}/scales"), &teacher, scale(1.0))
        .await;
    assert_eq!(status, StatusCode::OK, "{created_scale}");
    let scale_id = created_scale["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/instruments/{id}/scales/{scale_id}"),
            &teacher,
            scale(0.5),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let student = app.login(STUDENT).await;
    let (status, listed) = app
        .get(
            &format!("/instruments?course_id={course_id}"),
            Some(&student),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let (status, _) = app
        .get(
            &format!("/instruments?course_id={other_id}"),
            Some(&student),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post("/instruments", &student, instrument("analogico"))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, exported) = app
        .get(
            &format!("/instruments/export?course_id={course_id}"),
            Some(&teacher),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            "/instruments/import",
            &teacher,
            json!({ "course_id": other_id, "instruments": exported["instruments"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, imported) = app
        .get(
            &format!("/instruments?course_id={other_id}"),
            Some(&teacher),
        )
        .await;
    assert_eq!(imported.as_array().unwrap().len(), 1);
    let (status, _) = app
        .post(
            "/instruments/import",
            &teacher,
            json!({ "course_id": " ", "instruments": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, magnitudes) = app.get("/magnitudes", Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!magnitudes.as_array().unwrap().is_empty());

    let scale_uri = format!("/instruments/{id}/scales/{scale_id}");
    assert_eq!(app.delete(&scale_uri, &teacher).await.0, StatusCode::OK);
    assert_eq!(
        app.delete(&scale_uri, &teacher).await.0,
        StatusCode::NOT_FOUND
    );
    let instrument_uri = format!("/instruments/{id}");
    assert_eq!(
        app.delete(&instrument_uri, &teacher).await.0,
        StatusCode::OK
    );
    assert_eq!(
        app.delete(&instrument_uri, &teacher).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_student_submits_a_form_and_only_members_see_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();

    for session in [&student, &teacher] {
        let (status, list) = app.get("/submissions", Some(session)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(list.to_string().contains(&id));
    }
    let (status, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(detail["analysis"].is_null());
    let (status, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!detail["analysis"].is_null());
    let (status, _) = app
        .get(&format!("/submissions/{id}/definition"), Some(&student))
        .await;
    assert_eq!(status, StatusCode::OK);

    app.new_student(&teacher, "otro@quantify.local").await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;
    let (status, _) = app.get(&format!("/submissions/{id}"), Some(&other)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .get("/practices/p1-partes/definition", Some(&other))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .post(
            "/submissions/form",
            &other,
            json!({
                "course_id": course_id,
                "group_id": group_id,
                "practice_id": "p1-partes",
                "measurements": [],
                "subgroup_number": 1,
                "student_results": [],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.get("/submissions/no-existe", Some(&teacher)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_student_edits_and_cancels_a_submission() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let measurements = created["measurements"].clone();
    let (status, edited) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": measurements_input(&measurements), "student_comment": "  revisado  " }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["student_comment"], "revisado");

    let uri = format!("/submissions/{id}");
    assert_eq!(app.delete(&uri, &student).await.0, StatusCode::OK);
    assert_eq!(app.get(&uri, Some(&teacher)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(app.delete(&uri, &student).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn editing_a_submission_keeps_its_discarded_readings() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    let t1 = definition["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "T1")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let (status, table) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let meta = json!({ t1: { "bins": 7, "discarded": [3250] } });
    let (status, created) = app
        .post(
            "/submissions/form",
            &student,
            json!({
                "course_id": course_id,
                "group_id": group_id,
                "practice_id": "p1-partes",
                "measurements": [{ "quantity_id": t1, "values": [5.0, 5.2, 4.9] }],
                "meta": meta,
                "subgroup_number": 1,
                "student_results": [],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["measurement_meta"], meta);
    let uri = format!("/submissions/{}", created["id"].as_str().unwrap());

    let sent = [
        None,
        Some(Value::Null),
        Some(json!({ t1: { "bins": 3, "discarded": [1] } })),
    ];
    let mut first = 6.0;
    for (who, session) in [("estudiante", &student), ("docente", &teacher)] {
        for other in &sent {
            first += 1.0;
            let comment = format!("{who} {first}");
            let mut body = json!({
                "measurements": [{ "quantity_id": t1, "values": [first, 5.2, 4.9] }],
                "student_comment": comment,
            });
            if let Some(other) = other {
                body["meta"] = other.clone();
            }
            let (status, edited) = app.post(&format!("{uri}/edit"), session, body).await;
            assert_eq!(status, StatusCode::OK, "{edited}");
            let (_, read) = app.get(&uri, Some(session)).await;
            for seen in [&edited, &read] {
                assert_eq!(seen["measurement_meta"], meta, "{comment}: {other:?}");
                assert_eq!(seen["student_comment"], comment.as_str());
                assert_eq!(seen["measurements"][0]["value"], first, "{seen}");
            }
        }
    }
}

#[tokio::test]
async fn a_malformed_record_of_discarded_readings_is_rejected() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    let t1 = definition["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "T1")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let (status, table) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let body = |meta: &Value| {
        json!({
            "course_id": course_id,
            "group_id": group_id,
            "practice_id": "p1-partes",
            "measurements": [{ "quantity_id": t1, "values": [5.0, 5.2, 4.9] }],
            "meta": meta,
            "subgroup_number": 1,
            "student_results": [],
        })
    };

    for meta in [
        json!({ t1: { "discarded": "abc" } }),
        json!({ t1: { "discarded": ["x"] } }),
        json!({ t1: { "bins": { "a": 1 } } }),
        json!({ t1: { "bins": -1 } }),
        json!({ t1: { "bins": 0 } }),
        json!({ t1: null }),
        json!({ t1: [7, [3250]] }),
        json!("hola"),
        json!([1]),
    ] {
        let (status, refused) = app.post("/submissions/form", &student, body(&meta)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{meta}: {refused}");
        assert_eq!(
            refused["error"],
            "El registro de lecturas descartadas no tiene el formato esperado. \
             Recargá la página y volvé a entregar.",
            "{meta}"
        );
        let (_, list) = app.get("/submissions", Some(&student)).await;
        assert_eq!(list, json!([]), "{meta}");
    }

    for meta in [
        Value::Null,
        json!({ t1: { "bins": null, "discarded": [3250] } }),
    ] {
        let (status, created) = app.post("/submissions/form", &student, body(&meta)).await;
        assert_eq!(status, StatusCode::OK, "{meta}: {created}");
        assert_eq!(created["measurement_meta"], meta);
        let uri = format!("/submissions/{}", created["id"].as_str().unwrap());
        let (status, deleted) = app.delete(&uri, &student).await;
        assert!(status.is_success(), "{deleted}");
    }
}

#[tokio::test]
async fn a_manager_sets_how_the_course_expresses_results() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    app.post(
        &format!("/academic/courses/{course_id}/staff"),
        &teacher,
        json!({ "user_id": helper_id }),
    )
    .await;
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let format_of = |context: &Value| {
        let course = context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == course_id.as_str())
            .unwrap()
            .clone();
        (course["u_sig_figs"].clone(), course["notation"].clone())
    };
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(format_of(&context), (json!("auto"), json!("auto")));

    let uri = format!("/academic/courses/{course_id}");
    let rule =
        json!({ "name": "Física", "term": "2026", "u_sig_figs": "2", "notation": "cientifica" });
    let (status, _) = app.post(&uri, &helper, rule.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for invalid in [
        json!({ "name": "Física", "term": "2026", "u_sig_figs": "3" }),
        json!({ "name": "Física", "term": "2026", "notation": "ingenieria" }),
    ] {
        let (status, _) = app.post(&uri, &teacher, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, course) = app.post(&uri, &teacher, rule).await;
    assert_eq!(status, StatusCode::OK, "{course}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(format_of(&context), (json!("2"), json!("cientifica")));
    let (status, _) = app
        .post(&uri, &teacher, json!({ "name": "Física", "term": "2026" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(format_of(&context), (json!("2"), json!("cientifica")));
}

#[tokio::test]
async fn a_manager_archives_a_course_and_its_structure_freezes() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let student_id = app.user_id(&admin, STUDENT.0).await;
    let newcomer = app.new_student(&teacher, "nuevo@quantify.local").await;
    let outsider = app.login(("nuevo@quantify.local", "clave-segura")).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let course_uri = format!("/academic/courses/{course_id}");
    let archive = |active: bool| json!({ "name": "Física", "term": "2026", "active": active });
    let instrument = json!({ "course_id": course_id, "name": "Regla", "kind": "analogico", "quantity": "longitud", "unit": "cm" });
    let scale = json!({ "label": "1 mm", "step": 1.0, "b_model": "resolucion", "unit": "mm" });
    let (_, created) = app.post("/instruments", &teacher, instrument.clone()).await;
    let instrument_uri = format!("/instruments/{}", created["id"].as_str().unwrap());
    let (_, created) = app
        .post(&format!("{instrument_uri}/scales"), &teacher, scale.clone())
        .await;
    let scale_uri = format!(
        "{instrument_uri}/scales/{}",
        created["id"].as_str().unwrap()
    );

    let (status, _) = app.post(&course_uri, &helper, archive(false)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, course) = app.post(&course_uri, &teacher, archive(false)).await;
    assert_eq!(status, StatusCode::OK, "{course}");
    assert_eq!(course["active"], false);

    let frozen = [
        (format!("{course_uri}/groups"), json!({ "name": "G2" })),
        (
            format!("/academic/groups/{group_id}"),
            json!({ "name": "G1", "subgroup_count": 4, "group_type": "practico" }),
        ),
        (
            format!("/academic/groups/{group_id}/members/remove"),
            json!({ "user_id": student_id }),
        ),
        (
            format!("/academic/groups/{group_id}/subgroups"),
            json!({ "assignments": [] }),
        ),
        (
            format!("{course_uri}/practices/remove"),
            json!({ "practice_id": "p1-partes" }),
        ),
        (
            format!("{course_uri}/members"),
            json!({ "user_id": newcomer }),
        ),
        (
            format!("{course_uri}/members/remove"),
            json!({ "user_id": student_id }),
        ),
        (
            format!("/academic/groups/{group_id}/members"),
            json!({ "user_id": newcomer }),
        ),
        (
            format!("/academic/groups/{group_id}/subgroups"),
            json!({ "assignments": [{ "user_id": student_id, "subgroup_number": 2 }] }),
        ),
        ("/instruments".to_string(), instrument.clone()),
        (instrument_uri.clone(), instrument),
        (
            "/instruments/import".to_string(),
            json!({ "course_id": course_id, "instruments": [] }),
        ),
        (format!("{instrument_uri}/scales"), scale.clone()),
        (scale_uri.clone(), scale),
    ];
    for (uri, body) in &frozen {
        let (status, body) = app.post(uri, &teacher, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
        assert!(body.to_string().contains("archivado"), "{uri}: {body}");
    }
    for uri in [&scale_uri, &instrument_uri] {
        let (status, body) = app.delete(uri, &teacher).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
        assert!(body.to_string().contains("archivado"), "{uri}: {body}");
    }
    let (status, body) = app.import_ods(&teacher, &course_id, false).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.to_string().contains("archivado"), "{body}");
    for (uri, body, allowed, message) in [
        (
            format!("/academic/groups/{group_id}/practice-subgroup"),
            json!({ "practice_id": "p1-partes", "subgroup_number": 2 }),
            &student,
            crate::courses::ARCHIVED_COURSE_STUDENT,
        ),
        (
            format!("/academic/groups/{group_id}/subgroups/1/name"),
            json!({ "name": "Los Ohmios" }),
            &teacher,
            crate::courses::ARCHIVED_COURSE,
        ),
    ] {
        let (status, answer) = app.post(&uri, allowed, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {answer}");
        assert_eq!(answer["error"], message, "{uri}");
        let (status, answer) = app.post(&uri, &outsider, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {answer}");
    }
    let (status, component) = app.grade_item(&teacher, &course_id).await;
    assert_eq!(status, StatusCode::OK, "{component}");

    let (status, _) = app.post(&course_uri, &teacher, archive(true)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app.post(&frozen[0].0, &teacher, frozen[0].1.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn an_archived_course_freezes_its_submissions() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/members"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(&course_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(detail["can_edit"], false);
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": measurements_input(&created["measurements"]) }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("archivado"), "{body}");
    let (status, _) = app.delete(&format!("/submissions/{id}"), &student).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/student-results"),
            &student,
            json!({ "results": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("archivado"), "{body}");
    let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
    assert!(!invitations.to_string().contains(&id), "{invitations}");
    for (uri, body) in [
        (
            "members",
            json!({ "user_id": partner_id, "force_accept": true }),
        ),
        ("members/remove", json!({ "user_id": partner_id })),
        ("report", json!({ "subgroup_number": 3 })),
    ] {
        let (status, body) = app
            .post(&format!("/submissions/{id}/{uri}"), &teacher, body)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
        assert!(body.to_string().contains("archivado"), "{uri}: {body}");
    }
    let (status, _) = app
        .get(&format!("/submissions/{id}/members"), Some(&teacher))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app
        .post(&format!("/submissions/{id}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("archivado"), "{body}");
}

#[tokio::test]
async fn the_submission_detail_carries_the_course_result_format_even_when_archived() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    app.new_student(&teacher, "ajeno@quantify.local").await;
    let student = app.login(STUDENT).await;
    let outsider = app.login(("ajeno@quantify.local", "clave-segura")).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    sqlx::query(
        "UPDATE courses SET u_sig_figs = '1', notation = 'cientifica', active = 0 WHERE id = ?1",
    )
    .bind(&course_id)
    .execute(&app.pool)
    .await
    .unwrap();

    let (status, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["u_sig_figs"], "1");
    assert_eq!(detail["notation"], "cientifica");
    let (status, body) = app
        .get(&format!("/submissions/{id}"), Some(&outsider))
        .await;
    assert!(status.is_client_error(), "{status}: {body}");
    assert!(body.get("u_sig_figs").is_none(), "{body}");
}

#[tokio::test]
async fn an_archived_practice_still_recalculates_the_student_submission() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let measurements = measurements_input(&created["measurements"]);
    sqlx::query("UPDATE practices SET status = 'archivada' WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();

    for uri in [
        "/practices/p1-partes/analyze-preview",
        "/practices/p1-partes/live-values",
    ] {
        let (status, body) = app
            .post(
                uri,
                &student,
                json!({ "measurements": measurements, "submission_id": id }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        let (status, _) = app
            .post(uri, &student, json!({ "measurements": measurements }))
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
}

fn measurements_input(measurements: &Value) -> Value {
    let ids: std::collections::BTreeSet<String> = measurements
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["quantity_id"].as_str().unwrap().to_string())
        .collect();
    ids.into_iter()
        .map(|id| json!({ "quantity_id": id, "values": [5.1, 5.0, 4.8] }))
        .collect()
}

#[tokio::test]
async fn a_reviewed_submission_is_locked_for_the_student() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();

    let (status, _) = app
        .post(
            &format!("/submissions/{id}/student-results"),
            &student,
            json!({ "results": [{ "symbol": "no-existe", "value": 1.0 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/student-results"),
            &student,
            json!({ "results": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let review = |status: &str| json!({ "status": status, "teacher_comment": "bien", "results_visible": true });
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            review("rara"),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/review"),
            &student,
            review("aprobada"),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, reviewed) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            review("aprobada"),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    assert_eq!(reviewed["status"], "aprobada");
    let (status, _) = app
        .post(
            "/submissions/no-existe/review",
            &teacher,
            review("aprobada"),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert!(!detail["analysis"].is_null());
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/student-results"),
            &student,
            json!({ "results": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/student-results"),
            &teacher,
            json!({ "results": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": measurements_input(&created["measurements"]) }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        app.delete(&format!("/submissions/{id}"), &student).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_pending_review_hides_the_teacher_comment_from_the_student() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();

    for (state, visible, shown) in [
        ("pendiente", false, false),
        ("pendiente", true, false),
        ("observada", false, true),
        ("aprobada", false, true),
        ("pendiente", false, false),
    ] {
        let (status, reviewed) = app
            .post(
                &format!("/submissions/{id}/review"),
                &teacher,
                json!({ "status": state, "teacher_comment": "borrador", "results_visible": visible }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{reviewed}");
        assert_eq!(reviewed["teacher_comment"], "borrador");
        let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
        let expected = if shown {
            json!("borrador")
        } else {
            json!(null)
        };
        assert_eq!(detail["teacher_comment"], expected, "{state} {visible}");
        assert_eq!(detail["reviewed_at"].is_null(), !shown, "{state} {visible}");
        assert_eq!(detail["analysis"].is_null(), !visible, "{state} {visible}");
        let (_, staff) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
        assert_eq!(staff["teacher_comment"], "borrador");
        assert_eq!(staff["reviewed_at"].is_null(), !shown, "{state} {visible}");
    }
}

#[tokio::test]
async fn subgroup_members_and_staff_name_a_subgroup() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let mut sessions = vec![];
    for (email, subgroup) in [
        (STUDENT.0, 2),
        ("companero@quantify.local", 2),
        ("otro@quantify.local", 3),
    ] {
        let session = if email == STUDENT.0 {
            app.login(STUDENT).await
        } else {
            let id = app.new_student(&teacher, email).await;
            app.enroll(&teacher, &course_id, &group_id, &id).await;
            app.login((email, "clave-segura")).await
        };
        let (status, me) = app
            .post(
                "/auth/profile",
                &session,
                json!({ "display_name": email, "email": email, "default_group_id": group_id, "default_subgroup_number": subgroup }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{me}");
        sessions.push(session);
    }
    let (student, partner, other) = (&sessions[0], &sessions[1], &sessions[2]);
    let name_uri = |n: i64| format!("/academic/groups/{group_id}/subgroups/{n}/name");

    let (status, _) = app
        .post(&name_uri(2), student, json!({ "name": "  Los Ohmios " }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(&name_uri(2), other, json!({ "name": "Intrusos" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/auth/profile",
            other,
            json!({ "display_name": "otro", "email": "otro@quantify.local", "default_group_id": group_id, "default_subgroup_number": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(&name_uri(2), other, json!({ "name": "Intrusos" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    app.new_user(&admin, "ajeno@quantify.local", "docente")
        .await;
    let outsider = app.login(("ajeno@quantify.local", "clave-segura")).await;
    let (status, _) = app
        .post(&name_uri(3), &outsider, json!({ "name": "Intrusos" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(&name_uri(3), &teacher, json!({ "name": "Equipo B" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_id}/subgroups/abc/name"),
            &teacher,
            json!({ "name": "x" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "subgrupo no disponible para este grupo");
    let (status, _) = app
        .post(
            "/academic/groups/no-existe/subgroups/1/name",
            &teacher,
            json!({ "name": "x" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for (n, name) in [
        (99, "x".to_string()),
        (99, String::new()),
        (3, "x".repeat(41)),
    ] {
        let (status, _) = app
            .post(&name_uri(n), &teacher, json!({ "name": name }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let names = |context: &Value| {
        context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["groups"].as_array().unwrap().clone())
            .find(|g| g["id"] == json!(group_id))
            .unwrap()["subgroup_names"]
            .clone()
    };
    let (_, context) = app.get("/academic/context", Some(student)).await;
    assert_eq!(
        names(&context),
        json!({ "2": "Los Ohmios", "3": "Equipo B" })
    );

    let (status, created) = app.form_submission(student, &course_id, &group_id, 2).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(student)).await;
    assert_eq!(detail["subgroup_name"], "Los Ohmios");
    let (_, list) = app.get("/submissions", Some(&teacher)).await;
    assert!(list
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["id"] == json!(id) && s["subgroup_name"] == "Los Ohmios"));
    let (_, invitations) = app.get("/submissions/invitations", Some(partner)).await;
    assert_eq!(invitations[0]["subgroup_name"], "Los Ohmios");

    let (status, _) = app.post(&name_uri(3), other, json!({ "name": "" })).await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(student)).await;
    assert_eq!(names(&context), json!({ "2": "Los Ohmios" }));

    app.post(&name_uri(3), &teacher, json!({ "name": "Equipo B" }))
        .await;
    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": "Grupo 1", "subgroup_count": 2, "group_type": "regular" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(student)).await;
    assert_eq!(names(&context), json!({ "2": "Los Ohmios" }));
}

#[tokio::test]
async fn staff_assign_usual_subgroups_and_practice_exceptions() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    let third_id = app.new_student(&teacher, "tercero@quantify.local").await;
    for id in [&partner_id, &third_id] {
        app.enroll(&teacher, &course_id, &group_id, id).await;
    }
    let student = app.login(STUDENT).await;
    let profile = |n: i64| json!({ "display_name": "Ana", "email": STUDENT.0, "default_group_id": group_id, "default_subgroup_number": n });
    app.post("/auth/profile", &student, profile(2)).await;
    let uri = format!("/academic/groups/{group_id}/subgroups");
    let member_subgroups = |context: &Value| {
        context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["groups"].as_array().unwrap().clone())
            .find(|g| g["id"] == json!(group_id))
            .unwrap()["member_subgroups"]
            .clone()
    };

    let (status, body) = app
        .post(
            &uri,
            &teacher,
            json!({ "assignments": [
                { "user_id": student_id, "subgroup_number": 3 },
                { "user_id": partner_id, "subgroup_number": 1 },
                { "user_id": third_id, "subgroup_number": null },
            ] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(
        member_subgroups(&context),
        json!({ student_id.clone(): 3, partner_id.clone(): 1 })
    );
    let (status, body) = app.post("/auth/profile", &student, profile(2)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        "Ya tenés el subgrupo 3 en este grupo. Para cambiarlo, pedile al docente."
    );

    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let exception = |n: Value| json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": partner_id, "subgroup_number": n }] });
    let (status, body) = app.post(&uri, &teacher, exception(json!(3))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["subgroup_assignments"].as_array().unwrap().clone())
        .any(|a| a["user_id"] == json!(partner_id) && a["subgroup_number"] == 3));
    let (status, body) = app.submit_form(&partner, &course_id, &group_id, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, handed_in) = app.submit_form(&partner, &course_id, &group_id, 3).await;
    assert_eq!(status, StatusCode::OK, "{handed_in}");
    let (status, body) = app.post(&uri, &teacher, exception(json!(1))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let handed_in = format!("/submissions/{}", handed_in["id"].as_str().unwrap());
    let (status, body) = app.delete(&handed_in, &partner).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let no_exception = |context: &Value| {
        context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["subgroup_assignments"].as_array().unwrap().clone())
            .all(|a| a["user_id"] != json!(partner_id))
    };
    let (status, _) = app.post(&uri, &teacher, exception(json!(1))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(no_exception(&context));
    let usual =
        |n: Value| json!({ "assignments": [{ "user_id": partner_id, "subgroup_number": n }] });
    app.post(&uri, &teacher, exception(json!(3))).await;
    let (status, _) = app.post(&uri, &teacher, usual(json!(3))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(no_exception(&context));
    app.post(&uri, &teacher, usual(json!(1))).await;

    let (status, _) = app.post(&uri, &student, json!({ "assignments": [] })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    app.new_user(&admin, "ajeno@quantify.local", "docente")
        .await;
    let outsider = app.login(("ajeno@quantify.local", "clave-segura")).await;
    let (status, _) = app
        .post(&uri, &outsider, json!({ "assignments": [] }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    for bad in [
        json!({ "assignments": [
            { "user_id": partner_id, "subgroup_number": 2 },
            { "user_id": "no-existe", "subgroup_number": 1 },
        ] }),
        json!({ "assignments": [
            { "user_id": partner_id, "subgroup_number": 2 },
            { "user_id": third_id, "subgroup_number": 9 },
        ] }),
        json!({ "practice_id": "no-existe", "assignments": [{ "user_id": partner_id, "subgroup_number": 2 }] }),
    ] {
        let (status, body) = app.post(&uri, &teacher, bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(member_subgroups(&context)[&partner_id], 1);

    let own = |n: i64| json!({ "practice_id": "p1-partes", "subgroup_number": n });
    let own_uri = format!("/academic/groups/{group_id}/practice-subgroup");
    let (status, body) = app.post(&own_uri, &student, own(3)).await;
    assert_eq!((status, body), (StatusCode::OK, Value::Null));
    let (status, _) = app.post(&own_uri, &student, own(4)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let assignments = context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap();
    assert!(assignments
        .iter()
        .all(|a| a["user_id"] != json!(student_id)));
    app.post(
        &uri,
        &teacher,
        json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": student_id, "subgroup_number": 4 }] }),
    )
    .await;
    let (status, created) = app.submit_form(&student, &course_id, &group_id, 4).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let report = created["id"].as_str().unwrap().to_string();
    let (status, body) = app
        .post(
            &format!("/submissions/{report}/members"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (payload, kept) in [
        (usual(json!(1)), true),
        (usual(json!(4)), true),
        (exception(json!(2)), false),
    ] {
        let (status, body) = app.post(&uri, &teacher, payload.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
        assert_eq!(invitations.to_string().contains(&report), kept, "{payload}");
    }
}

#[tokio::test]
async fn students_change_only_the_subgroups_they_picked() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let id = app.new_student(&teacher, "elige@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &id).await;
    let student = app.login(("elige@quantify.local", "clave-segura")).await;
    let own_uri = format!("/academic/groups/{group_id}/practice-subgroup");
    let own = |n: i64| json!({ "practice_id": "p1-partes", "subgroup_number": n });
    let board = format!("/academic/groups/{group_id}/subgroups");
    let exception = async || {
        let (_, context) = app.get("/academic/context", Some(&teacher)).await;
        context["courses"][0]["subgroup_assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["user_id"] == json!(id))
            .map(|a| a["subgroup_number"].as_i64().unwrap())
    };

    for n in [2, 3] {
        let (status, body) = app.post(&own_uri, &student, own(n)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(exception().await, Some(3));

    let usual = json!({ "assignments": [{ "user_id": id, "subgroup_number": 1 }] });
    app.post(&board, &teacher, usual).await;
    assert_eq!(exception().await, None);
    let (status, _) = app.post(&own_uri, &student, own(2)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let none = json!({ "assignments": [{ "user_id": id, "subgroup_number": null }] });
    app.post(&board, &teacher, none).await;
    let (status, _) = app.post(&own_uri, &student, own(4)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(exception().await, Some(4));
    let none = json!({ "assignments": [{ "user_id": id, "subgroup_number": null }] });
    app.post(&board, &teacher, none).await;
    assert_eq!(
        exception().await,
        Some(4),
        "quitar el habitual no borra lo elegido"
    );

    let author_id = app.user_id(&teacher, STUDENT.0).await;
    let author_exception = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": author_id, "subgroup_number": 4 }] });
    app.post(&board, &teacher, author_exception).await;
    let author = app.login(STUDENT).await;
    let (status, created) = app.submit_form(&author, &course_id, &group_id, 4).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let report = created["id"].as_str().unwrap().to_string();
    let invite = json!({ "user_id": id });
    let (status, body) = app
        .post(&format!("/submissions/{report}/members"), &teacher, invite)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    app.post(&own_uri, &student, own(2)).await;
    let (_, invitations) = app.get("/submissions/invitations", Some(&student)).await;
    assert!(!invitations.to_string().contains(&report), "{invitations}");
    let profile = json!({ "display_name": "Elige", "email": "elige@quantify.local", "default_group_id": group_id, "default_subgroup_number": 2 });
    let (status, body) = app.post("/auth/profile", &student, profile).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(exception().await, None);

    let by_teacher = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": id, "subgroup_number": 4 }] });
    app.post(&board, &teacher, by_teacher).await;
    let (status, _) = app.post(&own_uri, &student, own(2)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = app.post(&own_uri, &student, own(4)).await;
    assert_eq!((status, body), (StatusCode::OK, Value::Null));
    assert_eq!(exception().await, Some(4));
    let (status, _) = app.post(&own_uri, &student, own(20)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let cleared = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": id, "subgroup_number": null }] });
    app.post(&board, &teacher, cleared).await;
    app.post(
        &board,
        &teacher,
        json!({ "assignments": [{ "user_id": id, "subgroup_number": null }] }),
    )
    .await;
    app.post(&own_uri, &student, own(3)).await;
    let (status, body) = app.submit_form(&student, &course_id, &group_id, 3).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = app.post(&own_uri, &student, own(2)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "ya entregó en el 3");
    let reported = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": id, "subgroup_number": null }] });
    let (status, _) = app.post(&board, &teacher, reported).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "ya entregó: se mueve el informe"
    );
    sqlx::query("DELETE FROM practice_subgroup_assignments WHERE user_id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app.post(&own_uri, &student, own(2)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "sin fila, igual ya entregó");
    assert_eq!(exception().await, None);
    app.post(&board, &teacher, json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": id, "subgroup_number": 3 }] })).await;
    app.post(
        &board,
        &teacher,
        json!({ "assignments": [{ "user_id": id, "subgroup_number": 1 }] }),
    )
    .await;
    assert_eq!(
        exception().await,
        Some(3),
        "ya entregó en el 3 para esa práctica"
    );
    let profile = json!({ "display_name": "Elige", "email": "elige@quantify.local", "default_group_id": group_id, "default_subgroup_number": 2 });
    app.post("/auth/profile", &student, profile).await;
    assert_eq!(
        exception().await,
        Some(3),
        "ya entregó en el 3 para esa práctica"
    );
}

#[tokio::test]
async fn leaving_the_group_drops_pending_invitations() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/members"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
    assert!(invitations.to_string().contains(&id));

    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/{partner_id}/remove"),
            &teacher,
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
    assert!(!invitations.to_string().contains(&id), "{invitations}");
}

#[tokio::test]
async fn report_members_are_invited_accepted_declined_and_removed() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    let third_id = app.new_student(&teacher, "tercero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let third = app.login(("tercero@quantify.local", "clave-segura")).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let members_uri = format!("/submissions/{id}/members");

    let invite = |user_id: &str| json!({ "user_id": user_id });
    let (status, members) = app.post(&members_uri, &teacher, invite(&partner_id)).await;
    assert_eq!(status, StatusCode::OK, "{members}");
    let (status, _) = app.post(&members_uri, &teacher, invite("no-existe")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app.post(&members_uri, &student, invite(&third_id)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
    assert!(invitations.to_string().contains(&id));
    let existing = format!(
        "/submissions/existing?practice_id=p1-partes&group_id={group_id}&subgroup_number=2"
    );
    let (status, report) = app.get(&existing, Some(&partner)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["submission_id"], id.as_str());
    assert_eq!(report["can_accept"], true);
    let (_, report) = app.get(&existing, Some(&student)).await;
    assert_eq!(report["is_owner"], true);
    let (status, _) = app.get(&existing, Some(&third)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let student_id = app.user_id(&app.login(ADMIN).await, STUDENT.0).await;
    let (status, _) = app
        .post(&members_uri, &teacher, json!({ "user_id": student_id }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, none) = app
        .get(
            &format!(
                "/submissions/existing?practice_id=p1-partes&group_id={group_id}&subgroup_number=3"
            ),
            Some(&student),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(none["submission_id"].is_null(), "{none}");
    assert!(none["late"].is_null(), "{none}");

    let (status, _) = app
        .post(&format!("/submissions/{id}/accept"), &third, json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(&format!("/submissions/{id}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.get(&format!("/submissions/{id}"), Some(&partner)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = app.post(&members_uri, &teacher, invite(&third_id)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "el estudiante no esta inscripto en el curso");
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/members"),
            &teacher,
            json!({ "user_id": third_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app.post(&members_uri, &teacher, invite(&third_id)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Agregalo primero al grupo del informe.");
    app.enroll(&teacher, &course_id, &group_id, &third_id).await;
    let (status, _) = app.post(&members_uri, &teacher, invite(&third_id)).await;
    assert_eq!(status, StatusCode::OK);
    let (_, invitations) = app.get("/submissions/invitations", Some(&third)).await;
    assert!(invitations.to_string().contains(&id));
    let (status, _) = app
        .post(&format!("/submissions/{id}/decline"), &third, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, invitations) = app.get("/submissions/invitations", Some(&third)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!invitations.to_string().contains(&id));

    let (status, members) = app.get(&members_uri, Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(members.to_string().contains(&partner_id));
    let remove_uri = format!("/submissions/{id}/members/remove");
    let (status, members) = app.post(&remove_uri, &teacher, invite(&partner_id)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!members.to_string().contains(&partner_id));
    let (status, _) = app.post(&remove_uri, &teacher, invite(&partner_id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_teacher_moves_a_report_to_another_subgroup() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, updated) = app
        .post(
            &format!("/submissions/{id}/report"),
            &teacher,
            json!({ "subgroup_number": 3 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["subgroup_number"], 3);
    for invalid in [0, 99] {
        let (status, body) = app
            .post(
                &format!("/submissions/{id}/report"),
                &teacher,
                json!({ "subgroup_number": invalid }),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/report"),
            &student,
            json!({ "subgroup_number": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let (status, other) = app
        .form_submission(&partner, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let (status, error) = app
        .post(
            &format!("/submissions/{id}/report"),
            &teacher,
            json!({ "subgroup_number": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        error.to_string().contains("Ya existe un informe"),
        "{error}"
    );
    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": "Grupo 1", "subgroup_count": 1, "group_type": "regular" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "No se puede bajar a 1 subgrupos: hay informes en los subgrupos 2, 3. Movelos primero desde cada entrega."
    );
    sqlx::query("UPDATE submissions SET subgroup_number = 30 WHERE id = ?1")
        .bind(other["id"].as_str().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": "Grupo renombrado", "subgroup_count": 4, "group_type": "regular" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/report"),
            &teacher,
            json!({ "group_id": group_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = app
        .post(
            "/submissions/no-existe/report",
            &teacher,
            json!({ "subgroup_number": 3 }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn moving_a_report_moves_its_members() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let mut ids = vec![];
    for email in [
        "socio@quantify.local",
        "pendiente@quantify.local",
        "destino@quantify.local",
    ] {
        let id = app.new_student(&teacher, email).await;
        app.enroll(&teacher, &course_id, &group_id, &id).await;
        ids.push(id);
    }
    let [partner_id, pending_id, target_id] = [&ids[0], &ids[1], &ids[2]];
    let board = format!("/academic/groups/{group_id}/subgroups");
    let usuals = json!({ "assignments": [
        { "user_id": student_id, "subgroup_number": 2 },
        { "user_id": partner_id, "subgroup_number": 2 },
        { "user_id": pending_id, "subgroup_number": 2 },
        { "user_id": target_id, "subgroup_number": 3 },
    ] });
    let (status, body) = app.post(&board, &teacher, usuals).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    let partner = app.login(("socio@quantify.local", "clave-segura")).await;
    let (status, _) = app
        .post(&format!("/submissions/{id}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);

    sqlx::query("UPDATE submissions SET submitted_at = ?1 WHERE id = ?2")
        .bind(chrono::Utc::now() - chrono::Duration::days(30))
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let report_uri = format!("/submissions/{id}/report");
    let (status, body) = app
        .post(&report_uri, &teacher, json!({ "subgroup_number": 3 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let exception = |user: &str| {
        context["courses"][0]["subgroup_assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["user_id"] == json!(user) && a["group_id"] == json!(group_id))
            .map(|a| a["subgroup_number"].clone())
    };
    assert_eq!(exception(&student_id), Some(json!(3)));
    assert_eq!(exception(partner_id), Some(json!(3)));
    assert_eq!(exception(pending_id), None);
    let invited = |email: &'static str| {
        let app = &app;
        let id = id.clone();
        async move {
            let session = app.login((email, "clave-segura")).await;
            let (_, invitations) = app.get("/submissions/invitations", Some(&session)).await;
            invitations.to_string().contains(&id)
        }
    };
    assert!(!invited("pendiente@quantify.local").await);
    assert!(invited("destino@quantify.local").await);
    let forced = json!({ "user_id": pending_id, "force_accept": true });
    let (status, body) = app
        .post(&format!("/submissions/{id}/members"), &teacher, forced)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["user_id"] == json!(pending_id) && a["subgroup_number"] == 3));

    let (status, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let other_id = other["id"].as_str().unwrap().to_string();
    let to_other = json!({ "group_id": other_id, "subgroup_number": 1 });
    let (status, body) = app.post(&report_uri, &teacher, to_other.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Agregá primero al grupo de destino"),
        "{body}"
    );
    let set_group = |group: Option<String>| {
        sqlx::query("UPDATE submissions SET group_id = ?1 WHERE id = ?2")
            .bind(group)
            .bind(id.clone())
            .execute(&app.pool)
    };
    set_group(None).await.unwrap();
    let (status, body) = app.post(&report_uri, &teacher, to_other.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "sin grupo: {body}");
    set_group(Some(group_id.clone())).await.unwrap();
    let outsider_id = app.new_student(&teacher, "otro@quantify.local").await;
    app.enroll(&teacher, &course_id, &other_id, &outsider_id)
        .await;
    let forced = json!({ "user_id": outsider_id, "force_accept": true });
    let (status, body) = app
        .post(&format!("/submissions/{id}/members"), &teacher, forced)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "Agregalo primero al grupo del informe.");
    let invite = json!({ "user_id": outsider_id });
    let (status, body) = app
        .post(&format!("/submissions/{id}/members"), &teacher, invite)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
         VALUES (?1, ?2, 'member', 'pending', ?3)",
    )
    .bind(&id)
    .bind(&outsider_id)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();
    let outsider = app.login(("otro@quantify.local", "clave-segura")).await;
    let (status, body) = app
        .post(&format!("/submissions/{id}/accept"), &outsider, json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("No sos del grupo"),
        "{body}"
    );
    app.post(
        &format!("/submissions/{id}/members/remove"),
        &teacher,
        json!({ "user_id": outsider_id }),
    )
    .await;

    for user in [&student_id, partner_id, pending_id] {
        app.enroll(&teacher, &course_id, &other_id, user).await;
    }
    let (status, elsewhere) = app
        .form_submission(&outsider, &course_id, &other_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{elsewhere}");
    let elsewhere_members = format!("/submissions/{}/members", elsewhere["id"].as_str().unwrap());
    let forced = json!({ "user_id": partner_id, "force_accept": true });
    let (status, body) = app.post(&elsewhere_members, &teacher, forced).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "otro grupo, mismo curso: {body}"
    );
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
         VALUES (?1, ?2, 'member', 'accepted', ?3, ?3)",
    )
    .bind(elsewhere["id"].as_str().unwrap())
    .bind(partner_id)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, body) = app.post(&report_uri, &teacher, to_other.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Ya están en otro informe"),
        "{body}"
    );
    let (status, body) = app
        .post(
            &format!("{elsewhere_members}/remove"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, moved) = app.post(&report_uri, &teacher, to_other).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["group_name"], "Grupo 2");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let left_behind: Vec<_> = context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["group_id"] == json!(group_id) && a["practice_id"] == "p1-partes")
        .collect();
    assert!(left_behind.is_empty(), "{left_behind:?}");
}

#[tokio::test]
async fn moving_a_legacy_report_to_another_course_moves_its_grade() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_a, group_a) = app.course_with_student(&teacher).await;
    let (course_b, group_b) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let mut items = Vec::new();
    for course in [&course_a, &course_b] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course, "kind": "informe", "name": "Informes", "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        let (status, item) = app
            .post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category["id"], "name": "Informe P1", "max_points": 10.0,
                        "weight_points": 5.0, "practice_id": "p1-partes" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
        items.push(item["id"].as_str().unwrap().to_string());
    }
    let points = |item: &str| {
        let (pool, item, user) = (&app.pool, item.to_string(), student_id.clone());
        async move {
            sqlx::query_as::<_, (f64, String)>(
                "SELECT raw_points, source FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
            )
            .bind(item)
            .bind(user)
            .fetch_optional(pool)
            .await
            .unwrap()
        }
    };

    let student = app.login(STUDENT).await;
    let (_, legacy) = app.form_submission(&student, &course_a, &group_a, 1).await;
    let legacy = legacy["id"].as_str().unwrap().to_string();
    let (status, body) = app
        .post(
            &format!("/submissions/{legacy}/review"),
            &teacher,
            json!({ "status": "aprobada", "teacher_comment": "", "score": 8.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(points(&items[0]).await, Some((8.0, "informe".into())));
    sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
        .bind(&legacy)
        .execute(&app.pool)
        .await
        .unwrap();

    let partner_id = app.new_student(&teacher, "socio@quantify.local").await;
    app.enroll(&teacher, &course_b, &group_b, &partner_id).await;
    let partner = app.login(("socio@quantify.local", "clave-segura")).await;
    let (_, other) = app.form_submission(&partner, &course_b, &group_b, 1).await;
    let other = other["id"].as_str().unwrap().to_string();
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
         VALUES (?1, ?2, 'member', 'accepted', ?3)",
    )
    .bind(&other)
    .bind(&student_id)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();
    let report_uri = format!("/submissions/{legacy}/report");
    let to_b = json!({ "group_id": group_b, "subgroup_number": 2 });
    let (status, body) = app.post(&report_uri, &teacher, to_b.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"], "el grupo no es del curso de la entrega");
    assert_eq!(points(&items[0]).await, Some((8.0, "informe".into())));

    sqlx::query("UPDATE submissions SET group_id = NULL WHERE id = ?1")
        .bind(&legacy)
        .execute(&app.pool)
        .await
        .unwrap();
    let admin = app.login(ADMIN).await;
    let (status, body) = app.post(&report_uri, &admin, to_b.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "Ya están en otro informe de esta práctica en el curso: Estudiante de prueba."
    );
    assert_eq!(points(&items[1]).await, None);

    sqlx::query("DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2")
        .bind(&other)
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app.post(&report_uri, &admin, to_b).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(points(&items[1]).await, Some((8.0, "informe".into())));
}

#[tokio::test]
async fn a_legacy_report_without_course_counts_for_its_group_course() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "socio@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let (_, legacy) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let legacy = legacy["id"].as_str().unwrap().to_string();
    sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
        .bind(&legacy)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
         VALUES (?1, ?2, 'member', 'accepted', ?3)",
    )
    .bind(&legacy)
    .bind(&partner_id)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();

    let partner = app.login(("socio@quantify.local", "clave-segura")).await;
    let (status, body) = app.submit_form(&partner, &course_id, &group_id, 2).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    sqlx::query("DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2")
        .bind(&legacy)
        .bind(&partner_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, own) = app
        .form_submission(&partner, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    let own = own["id"].as_str().unwrap().to_string();
    let (status, body) = app
        .post(
            &format!("/submissions/{legacy}/members"),
            &teacher,
            json!({ "user_id": partner_id, "force_accept": true }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "Ya está en otro informe de esta práctica en el curso."
    );
    let student_id: String = sqlx::query_scalar("SELECT id FROM users WHERE email = ?1")
        .bind(STUDENT.0)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let (status, body) = app
        .post(
            &format!("/submissions/{own}/members"),
            &teacher,
            json!({ "user_id": student_id, "force_accept": true }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn a_student_is_in_one_report_per_practice() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "socio@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let (status, first) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first = first["id"].as_str().unwrap().to_string();
    let partner = app.login(("socio@quantify.local", "clave-segura")).await;
    let members = format!("/submissions/{first}/members");
    let add = |force: bool| json!({ "user_id": partner_id, "force_accept": force });
    let (status, body) = app.post(&members, &teacher, add(false)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query(
        "UPDATE report_members SET invited_at = ?1 WHERE submission_id = ?2 AND user_id = ?3",
    )
    .bind(chrono::Utc::now() - chrono::Duration::days(30))
    .bind(&first)
    .bind(&partner_id)
    .execute(&app.pool)
    .await
    .unwrap();
    let invited = async || {
        let (_, invitations) = app.get("/submissions/invitations", Some(&partner)).await;
        invitations.to_string().contains(&first)
    };
    assert!(!invited().await, "la invitación vieja ya venció");
    app.post(&members, &teacher, add(false)).await;
    assert!(invited().await, "volver a invitar renueva el plazo");

    let (status, own) = app
        .form_submission(&partner, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert!(
        !invited().await,
        "entregar su propio informe borra la invitación al otro"
    );
    for force in [true, false] {
        let (status, body) = app.post(&members, &teacher, add(force)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(
            body["error"],
            "Ya está en otro informe de esta práctica en el curso."
        );
    }
    sqlx::query(
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
         VALUES (?1, ?2, 'member', 'pending', ?3)",
    )
    .bind(&first)
    .bind(&partner_id)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, body) = app
        .post(&format!("/submissions/{first}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "Ya estás en otro informe de esta práctica en el curso."
    );

    let third_id = app.new_student(&teacher, "tercero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &third_id).await;
    let own = own["id"].as_str().unwrap().to_string();
    for report in [&first, &own] {
        let invite = json!({ "user_id": third_id });
        let (status, body) = app
            .post(&format!("/submissions/{report}/members"), &teacher, invite)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let third = app.login(("tercero@quantify.local", "clave-segura")).await;
    let (status, body) = app
        .post(&format!("/submissions/{own}/accept"), &third, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, invitations) = app.get("/submissions/invitations", Some(&third)).await;
    assert!(!invitations.to_string().contains(&first), "{invitations}");

    let (status, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let other_id = other["id"].as_str().unwrap().to_string();
    let fourth_id = app.new_student(&teacher, "cuarto@quantify.local").await;
    for id in [&third_id, &fourth_id] {
        app.enroll(&teacher, &course_id, &other_id, id).await;
    }
    let usuals = json!({ "assignments": [
        { "user_id": third_id, "subgroup_number": 1 },
        { "user_id": fourth_id, "subgroup_number": 1 },
    ] });
    app.post(
        &format!("/academic/groups/{other_id}/subgroups"),
        &teacher,
        usuals,
    )
    .await;
    let fourth = app.login(("cuarto@quantify.local", "clave-segura")).await;
    let (status, there) = app.form_submission(&fourth, &course_id, &other_id, 1).await;
    assert_eq!(status, StatusCode::OK, "{there}");
    let (_, invitations) = app.get("/submissions/invitations", Some(&third)).await;
    assert!(
        !invitations
            .to_string()
            .contains(there["id"].as_str().unwrap()),
        "ya está en un informe de esta práctica en otro grupo: {invitations}"
    );
    sqlx::query("DELETE FROM submissions WHERE id = ?1")
        .bind(there["id"].as_str().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app.form_submission(&third, &course_id, &other_id, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("Ya estás en otro informe"),
        "{body}"
    );
}

#[tokio::test]
async fn staff_reports_are_not_bound_by_the_one_report_rule() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let mut ids = vec![];
    for n in [1, 2] {
        let (status, created) = app.submit_form(&teacher, &course_id, &group_id, n).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        ids.push(created["id"].as_str().unwrap().to_string());
    }
    let (status, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let other_id = other["id"].as_str().unwrap().to_string();
    let there_id = app.new_student(&teacher, "alla@quantify.local").await;
    app.enroll(&teacher, &course_id, &other_id, &there_id).await;
    let usual = json!({ "assignments": [{ "user_id": there_id, "subgroup_number": 1 }] });
    app.post(
        &format!("/academic/groups/{other_id}/subgroups"),
        &teacher,
        usual,
    )
    .await;
    let to_other = json!({ "group_id": other_id, "subgroup_number": 1 });
    let (status, moved) = app
        .post(
            &format!("/submissions/{}/report", ids[0]),
            &teacher,
            to_other,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["group_name"], "Grupo 2");
    let there = app.login(("alla@quantify.local", "clave-segura")).await;
    let (_, invitations) = app.get("/submissions/invitations", Some(&there)).await;
    assert_eq!(
        invitations,
        json!([]),
        "un informe del docente no invita al subgrupo"
    );
}

#[tokio::test]
async fn report_pins_leave_with_the_report() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let kept_id = app.new_student(&teacher, "propia@quantify.local").await;
    let pinned_id = app.new_student(&teacher, "fijada@quantify.local").await;
    for id in [&kept_id, &pinned_id] {
        app.enroll(&teacher, &course_id, &group_id, id).await;
    }
    let board = format!("/academic/groups/{group_id}/subgroups");
    let usuals = json!({ "assignments": [
        { "user_id": student_id, "subgroup_number": 2 },
        { "user_id": kept_id, "subgroup_number": 1 },
        { "user_id": pinned_id, "subgroup_number": 4 },
    ] });
    app.post(&board, &teacher, usuals).await;
    let by_teacher = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": kept_id, "subgroup_number": 2 }] });
    app.post(&board, &teacher, by_teacher).await;
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let report = created["id"].as_str().unwrap().to_string();
    let members = format!("/submissions/{report}/members");
    for id in [&kept_id, &pinned_id] {
        let (status, body) = app
            .post(
                &members,
                &teacher,
                json!({ "user_id": id, "force_accept": true }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let exception = async |user: &str| {
        let (_, context) = app.get("/academic/context", Some(&teacher)).await;
        context["courses"][0]["subgroup_assignments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["user_id"] == json!(user))
            .map(|a| a["subgroup_number"].as_i64().unwrap())
    };
    assert_eq!(exception(&pinned_id).await, Some(2));

    let (status, body) = app
        .post(
            &format!("{members}/remove"),
            &teacher,
            json!({ "user_id": kept_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        exception(&kept_id).await,
        Some(2),
        "la excepción era del docente"
    );
    let same = json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": pinned_id, "subgroup_number": 2 }] });
    let (status, body) = app.post(&board, &teacher, same).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = app
        .delete(&format!("/submissions/{report}"), &student)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(exception(&pinned_id).await, None, "el informe ya no existe");
    assert_eq!(exception(&kept_id).await, Some(2));
}

#[tokio::test]
async fn the_board_keeps_practices_already_handed_in() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let board = format!("/academic/groups/{group_id}/subgroups");
    let usual =
        |n: i64| json!({ "assignments": [{ "user_id": student_id, "subgroup_number": n }] });
    app.post(&board, &teacher, usual(2)).await;
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");

    let guest_id = app.new_student(&teacher, "invitado@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &guest_id).await;
    let guest_usual = json!({ "assignments": [{ "user_id": guest_id, "subgroup_number": 4 }] });
    app.post(&board, &teacher, guest_usual).await;
    let report = created["id"].as_str().unwrap();
    let invite = json!({ "user_id": guest_id });
    let (status, body) = app
        .post(&format!("/submissions/{report}/members"), &teacher, invite)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let guest = app.login(("invitado@quantify.local", "clave-segura")).await;
    let (status, body) = app
        .post(&format!("/submissions/{report}/accept"), &guest, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["user_id"] == json!(guest_id) && a["subgroup_number"] == 2));
    let remove = json!({ "user_id": guest_id });
    let (status, body) = app
        .post(
            &format!("/submissions/{report}/members/remove"),
            &teacher,
            remove,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["user_id"] != json!(guest_id)));

    let (status, body) = app.post(&board, &teacher, usual(1)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let assignments = context["courses"][0]["subgroup_assignments"]
        .as_array()
        .unwrap();
    assert!(assignments.iter().any(|a| a["user_id"] == json!(student_id)
        && a["practice_id"] == "p1-partes"
        && a["subgroup_number"] == 2));

    let in_practice = |n: Value| json!({ "practice_id": "p1-partes", "assignments": [{ "user_id": student_id, "subgroup_number": n }] });
    for n in [json!(4), Value::Null] {
        let (status, body) = app.post(&board, &teacher, in_practice(n)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            body["error"].as_str().unwrap().contains("ya entregó"),
            "{body}"
        );
    }
    let (status, body) = app.post(&board, &teacher, in_practice(json!(2))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_student_uploads_a_csv_submission() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let multipart = |csv: &str| {
        let boundary = "quantify-boundary";
        let fields = [
            ("course_id", course_id.as_str()),
            ("group_id", group_id.as_str()),
            ("practice_id", "p1-partes"),
            ("csv_text", csv),
        ];
        let body: String = fields
            .iter()
            .map(|(name, value)| {
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
            })
            .chain(std::iter::once(format!("--{boundary}--\r\n")))
            .collect();
        axum::http::Request::post("/submissions")
            .header(header::COOKIE, &student.cookie)
            .header("x-csrf-token", &student.csrf)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    };
    let response = app
        .app
        .clone()
        .oneshot(multipart("T1\n5.0\n5.2\n4.9"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = app.app.clone().oneshot(multipart("")).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let again = app
        .app
        .clone()
        .oneshot(multipart("T1\n5.0\n5.2\n4.9"))
        .await
        .unwrap();
    assert_eq!(
        again.status(),
        StatusCode::BAD_REQUEST,
        "ya está en un informe de esta práctica"
    );
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn is_valid_email_basic_cases() {
    assert!(is_valid_email("a@b.com"));
    assert!(!is_valid_email("ab.com"));
    assert!(!is_valid_email("a@bcom"));
    assert!(!is_valid_email("@b.com"));
}

#[test]
fn validate_password_length_rule() {
    assert!(validate_password("12345678").is_ok());
    assert!(validate_password("corta").is_err());
}

#[test]
fn required_checks_presence_and_blank() {
    assert!(required(Some("x".into()), "f").is_ok());
    assert!(required(None, "f").is_err());
    assert!(required(Some("   ".into()), "f").is_err());
}

#[test]
fn compute_csrf_is_deterministic() {
    let t1 = compute_csrf("token-abc", "secreto");
    let t2 = compute_csrf("token-abc", "secreto");
    assert_eq!(t1, t2);
}

#[test]
fn compute_csrf_changes_with_different_secret() {
    let t1 = compute_csrf("token-abc", "secreto-a");
    let t2 = compute_csrf("token-abc", "secreto-b");
    assert_ne!(t1, t2);
}

#[test]
fn compute_csrf_changes_with_different_session_token() {
    let t1 = compute_csrf("token-abc", "secreto");
    let t2 = compute_csrf("token-xyz", "secreto");
    assert_ne!(t1, t2);
}

#[test]
fn compute_csrf_output_is_valid_hex() {
    let token = compute_csrf("cualquier-sesion", "clave-secreta");
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(token.len(), 64);
}

#[tokio::test]
async fn a_course_manager_only_manages_students() {
    let app = TestApp::new().await;
    app.new_course(TEACHER.0).await;
    let teacher = app.login(TEACHER).await;
    let (status, users) = app.get("/users", Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(users
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["role"] == "estudiante"));

    let user = |role: &str| json!({ "email": "nuevo@quantify.local", "display_name": "Nuevo", "role": role, "password": "clave-segura" });
    for role in ["docente", "admin"] {
        let (status, _) = app.post("/users", &teacher, user(role)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{role}");
    }
    let id = app.new_student(&teacher, "nuevo@quantify.local").await;
    let (status, _) = app
        .post(&format!("/users/{id}"), &teacher, user("docente"))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let admin = app.login(ADMIN).await;
    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let (status, _) = app
        .post(
            &format!("/users/{teacher_id}"),
            &teacher,
            json!({ "email": TEACHER.0, "display_name": "Yo", "role": "admin" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            &format!("/users/{teacher_id}/password"),
            &teacher,
            json!({ "password": "otra-clave-segura" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_plain_teacher_works_only_inside_its_courses() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;

    let helper = app.user_id(&admin, "ayudante@quantify.local").await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    let staff = |user: &str| json!({ "user_id": user });
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            staff(&admin_id),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            staff(&helper),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let ayudante = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let (status, context) = app.get("/academic/context", Some(&ayudante)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(context.to_string().contains(&course_id));
    let (status, _) = app.get("/users", Some(&ayudante)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/academic/courses",
            &ayudante,
            json!({ "name": "X", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &ayudante,
            json!({ "name": "Grupo 9" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/instruments",
            &ayudante,
            json!({ "course_id": course_id, "name": "Regla", "kind": "analogico", "quantity": "longitud", "unit": "mm" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/practices",
            &ayudante,
            json!({ "name": "Nueva", "analysis_kind": "estadistico" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/remove"),
            &ayudante,
            json!({ "user_id": app.user_id(&admin, STUDENT.0).await }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, component) = app.grade_item(&teacher, &course_id).await;
    let (status, _) = app
        .post(
            "/grades/scores",
            &ayudante,
            json!({ "component_id": component["id"], "student_id": app.user_id(&admin, STUDENT.0).await, "raw_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_teacher_does_not_reach_other_courses() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let submission = created["id"].as_str().unwrap().to_string();

    app.new_user(&admin, "otro@quantify.local", "docente").await;
    let other_course = app.new_course("otro@quantify.local").await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;

    let (_, context) = app.get("/academic/context", Some(&other)).await;
    assert!(!context.to_string().contains(&course_id));
    assert!(context.to_string().contains(&other_course));
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}"),
            &other,
            json!({ "name": "Mío", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .get(&format!("/instruments?course_id={course_id}"), Some(&other))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .get(&format!("/submissions/{submission}"), Some(&other))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, list) = app.get("/submissions", Some(&other)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!list.to_string().contains(&submission));
    let (status, _) = app
        .post(
            &format!("/submissions/{submission}/review"),
            &other,
            json!({ "status": "aprobada", "teacher_comment": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, grades) = app.get("/grades", Some(&other)).await;
    assert!(!grades.to_string().contains(&course_id));

    let (status, list) = app.get("/submissions", Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(list.to_string().contains(&submission));
}

#[tokio::test]
async fn cross_course_references_are_rejected() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let other_course = app.new_course(TEACHER.0).await;
    let (_, other_group) = app
        .post(
            &format!("/academic/courses/{other_course}/groups"),
            &teacher,
            json!({ "name": "Grupo B" }),
        )
        .await;
    let other_group = other_group["id"].as_str().unwrap().to_string();

    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let submission = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{submission}/report"),
            &teacher,
            json!({ "group_id": other_group }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let instrument = |course: &str| json!({ "course_id": course, "name": "Regla", "kind": "analogico", "quantity": "longitud", "unit": "mm" });
    let (_, first) = app
        .post("/instruments", &teacher, instrument(&course_id))
        .await;
    let (_, second) = app
        .post("/instruments", &teacher, instrument(&course_id))
        .await;
    let scale = json!({ "label": "1 mm", "step": 1.0, "b_model": "resolucion", "unit": "mm" });
    let (status, created_scale) = app
        .post(
            &format!("/instruments/{}/scales", first["id"].as_str().unwrap()),
            &teacher,
            scale.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created_scale}");
    let path = format!(
        "/instruments/{}/scales/{}",
        second["id"].as_str().unwrap(),
        created_scale["id"].as_str().unwrap()
    );
    let (status, _) = app.post(&path, &teacher, scale).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app.delete(&path, &teacher).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_the_admin_edits_accounts_and_the_directory_shows_own_students() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let own = app.user_id(&admin, STUDENT.0).await;
    let unenrolled = app.new_student(&teacher, "sin-curso@quantify.local").await;

    let foreign = app.new_student(&admin, "ajeno@quantify.local").await;
    app.new_user(&admin, "otro@quantify.local", "docente").await;
    let other_course = app.new_course("otro@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{other_course}/members"),
            &admin,
            json!({ "user_id": foreign }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, users) = app.get("/users", Some(&teacher)).await;
    let listed = users.to_string();
    assert!(listed.contains(&own) && listed.contains(&unenrolled));
    assert!(!listed.contains(&foreign));
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["students"].to_string().contains(&foreign));

    let reset = json!({ "password": "otra-clave-segura" });
    let profile =
        json!({ "email": "mio@quantify.local", "display_name": "Mío", "role": "estudiante" });
    for id in [&own, &unenrolled, &foreign] {
        let (status, _) = app
            .post(&format!("/users/{id}/password"), &teacher, reset.clone())
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{id}");
        let (status, _) = app
            .post(&format!("/users/{id}"), &teacher, profile.clone())
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{id}");
    }
    let (status, _) = app
        .post(&format!("/users/{foreign}/password"), &admin, reset)
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_admin_reaches_a_submission_without_course() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    sqlx::query("UPDATE submissions SET course_id = NULL, group_id = NULL WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();

    let (status, _) = app.get(&format!("/submissions/{id}"), Some(&admin)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/review"),
            &admin,
            json!({ "status": "aprobada", "teacher_comment": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, answer) = app
        .post(
            &format!("/submissions/{id}/review"),
            &admin,
            json!({ "status": "aprobada", "teacher_comment": "", "score": 7.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "la entrega no pertenece a un curso: no se le pueden poner puntos"
    );
    let (status, _) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn staff_cannot_submit_with_a_group_of_another_course() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let other_course = app.new_course(TEACHER.0).await;
    let (_, other_group) = app
        .post(
            &format!("/academic/courses/{other_course}/groups"),
            &teacher,
            json!({ "name": "Grupo B" }),
        )
        .await;
    let other_group = other_group["id"].as_str().unwrap().to_string();

    let (status, body) = app.submit_form(&teacher, &course_id, &other_group, 1).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = app.submit_form(&teacher, &course_id, &group_id, 1).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices/remove"),
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app.submit_form(&teacher, &course_id, &group_id, 2).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn a_teacher_manages_one_course_and_is_plain_staff_in_another() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (managed, _) = app.course_with_student(&teacher).await;
    let (_, plain) = app
        .post(
            "/academic/courses",
            &admin,
            json!({ "name": "Física II", "term": "2026" }),
        )
        .await;
    let plain = plain["id"].as_str().unwrap().to_string();
    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let staff = |manager: bool| json!({ "user_id": teacher_id, "manager": manager });
    let (status, _) = app
        .post(
            &format!("/academic/courses/{plain}/staff"),
            &admin,
            staff(false),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let can_manage = |id: &str| {
        context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()["can_manage"]
            .clone()
    };
    assert_eq!(can_manage(&managed), json!(true));
    assert_eq!(can_manage(&plain), json!(false));
    assert_eq!(context["can_manage"], json!(true));

    let group = json!({ "name": "Grupo X" });
    let (status, _) = app
        .post(
            &format!("/academic/courses/{managed}/groups"),
            &teacher,
            group.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{plain}/groups"),
            &teacher,
            group.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    app.new_user(&admin, "colega@quantify.local", "docente")
        .await;
    let colleague = app.user_id(&admin, "colega@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{managed}/staff"),
            &teacher,
            json!({ "user_id": colleague, "manager": true }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{managed}/staff/remove"),
            &teacher,
            json!({ "user_id": teacher_id }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{managed}/staff"),
            &teacher,
            staff(false),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let still_manages = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == managed.as_str())
        .unwrap()["can_manage"]
        .clone();
    assert_eq!(still_manages, json!(true));

    let (status, _) = app
        .post(
            &format!("/academic/courses/{plain}/staff"),
            &admin,
            staff(true),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{plain}/groups"),
            &teacher,
            group,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_former_teacher_loses_its_courses_and_managers_find_all_students() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;

    let outsider = app.new_student(&admin, "otro-curso@quantify.local").await;
    app.new_user(&admin, "otro@quantify.local", "docente").await;
    let other_course = app.new_course("otro@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{other_course}/members"),
            &admin,
            json!({ "user_id": outsider }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert!(context["students"].to_string().contains(&outsider));
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/members"),
            &teacher,
            json!({ "user_id": outsider }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let profile =
        |role: &str| json!({ "email": TEACHER.0, "display_name": "Docente", "role": role });
    let (status, _) = app
        .post(
            &format!("/users/{teacher_id}"),
            &admin,
            profile("estudiante"),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(context["can_manage"], json!(false));
    assert!(context["teachers"].as_array().unwrap().is_empty());

    let (status, _) = app
        .post(&format!("/users/{teacher_id}"), &admin, profile("docente"))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(context["can_manage"], json!(false));
    assert!(!context.to_string().contains(&course_id));
}

#[tokio::test]
async fn staff_cannot_attach_students_of_other_courses() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let outsider = app.new_student(&admin, "ajeno@quantify.local").await;

    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_id}/members"),
            &teacher,
            json!({ "user_id": outsider }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "el estudiante no esta inscripto en el curso");
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members"),
            &teacher,
            json!({ "user_id": "no-existe" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        !crate::db::add_plain_course_staff(&app.pool, &course_id, &outsider)
            .await
            .unwrap()
    );
    let (_, component) = app.grade_item(&teacher, &course_id).await;
    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": component["id"], "student_id": outsider, "raw_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn missing_courses_and_submissions_are_not_found() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.new_course(TEACHER.0).await;
    let (status, _) = app
        .get("/submissions/no-existe/members", Some(&admin))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for (session, expected) in [
        (&admin, StatusCode::NOT_FOUND),
        (&teacher, StatusCode::FORBIDDEN),
    ] {
        let (status, _) = app
            .post(
                "/academic/courses/no-existe/groups",
                session,
                json!({ "name": "G" }),
            )
            .await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
async fn an_institute_manager_runs_its_courses_staff_and_practices() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let (status, institute) = app
        .post("/academic/institutes", &admin, json!({ "name": "Química" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{institute}");
    let institute = institute["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            "/academic/institutes",
            &admin,
            json!({ "name": " química " }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = app
        .post(
            "/academic/institutes/instituto",
            &admin,
            json!({ "name": "QUÍMICA" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let staff_url = format!("/academic/institutes/{institute}/staff");
    let (status, _) = app
        .post(
            &staff_url,
            &admin,
            json!({ "user_id": teacher_id, "manager": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let missing = json!({ "name": "X", "term": "2026", "institute_id": "no-existe" });
    let (status, _) = app.post("/academic/courses", &admin, missing).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let course = json!({ "name": "Química I", "term": "2026", "institute_id": "instituto" });
    let (status, _) = app.post("/academic/courses", &teacher, course).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, course) = app
        .post(
            "/academic/courses",
            &teacher,
            json!({ "name": "Química I", "term": "2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{course}");
    assert_eq!(course["institute_id"], institute.as_str());
    let course = course["id"].as_str().unwrap().to_string();
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let listed = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == course.as_str())
        .unwrap();
    assert_eq!(listed["can_manage"], true);
    let (status, group) = app
        .post(
            &format!("/academic/courses/{course}/groups"),
            &teacher,
            json!({ "name": "Grupo Q" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let student = app.new_student(&teacher, "quimica@quantify.local").await;
    app.enroll(&teacher, &course, group["id"].as_str().unwrap(), &student)
        .await;
    let (_, users) = app.get("/users", Some(&teacher)).await;
    assert!(users
        .as_array()
        .unwrap()
        .iter()
        .any(|u| u["id"] == student.as_str()));

    let colleague = app
        .new_user(&admin, "colega@quantify.local", "docente")
        .await;
    let course_staff = format!("/academic/courses/{course}/staff");
    let (status, _) = app
        .post(&course_staff, &teacher, json!({ "user_id": colleague }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &staff_url,
            &teacher,
            json!({ "user_id": colleague, "manager": true }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(&staff_url, &teacher, json!({ "user_id": colleague }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &course_staff,
            &teacher,
            json!({ "user_id": colleague, "manager": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, practice) = app
        .post(
            &format!("/practices?institute_id={institute}"),
            &teacher,
            json!({ "name": "Titulación", "analysis_kind": "estadistico" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{practice}");
    assert_eq!(practice["institute_id"], institute.as_str());
    let practice = practice["id"].as_str().unwrap().to_string();
    let colleague_session = app.login(("colega@quantify.local", "clave-segura")).await;
    let rename = json!({ "name": "Titulación ácido-base" });
    let (status, _) = app
        .post(
            &format!("/practices/{practice}"),
            &colleague_session,
            rename.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let other = app.new_user(&admin, "otro@quantify.local", "docente").await;
    let other_course = app.new_course("otro@quantify.local").await;
    let other_session = app.login(("otro@quantify.local", "clave-segura")).await;
    let (status, _) = app
        .post(
            &format!("/practices/{practice}"),
            &other_session,
            rename.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .delete(&format!("/practices/{practice}"), &other_session)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .get(
            &format!("/practices/{practice}/problems"),
            Some(&other_session),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, practices) = app.get("/practices", Some(&other_session)).await;
    assert!(practices
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["id"] != practice.as_str()));
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course}/practices"),
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(&course_staff, &teacher, json!({ "user_id": other }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{other_course}/groups"),
            &teacher,
            json!({ "name": "Grupo X" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = app
        .post(
            &format!("{staff_url}/remove"),
            &teacher,
            json!({ "user_id": colleague }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&colleague_session)).await;
    assert!(context["courses"].as_array().unwrap().is_empty());
    let (status, _) = app
        .post(
            &format!("{staff_url}/remove"),
            &teacher,
            json!({ "user_id": teacher_id }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = app
        .post(&staff_url, &admin, json!({ "user_id": other }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(&format!("/practices/{practice}"), &other_session, rename)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_practice_without_institute_is_only_for_the_admin() {
    let app = TestApp::new().await;
    let course = app.new_course(TEACHER.0).await;
    sqlx::query("UPDATE practices SET institute_id = NULL WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let teacher = app.login(TEACHER).await;
    let rename = json!({ "name": "Sin instituto" });
    let (status, _) = app
        .post("/practices/p1-partes", &teacher, rename.clone())
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .get("/practices/p1-partes/problems", Some(&teacher))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let admin = app.login(ADMIN).await;
    let (status, _) = app.post("/practices/p1-partes", &admin, rename).await;
    assert_eq!(status, StatusCode::OK);

    let enable = format!("/academic/courses/{course}/practices");
    let (status, body) = app
        .post(&enable, &admin, json!({ "practice_id": "no-existe" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        !body["error"].as_str().unwrap().contains("instituto"),
        "{body}"
    );
    sqlx::query("UPDATE courses SET institute_id = NULL WHERE id = ?1")
        .bind(&course)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app
        .post(&enable, &admin, json!({ "practice_id": "p1-partes" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"].as_str().unwrap().contains("instituto"),
        "{body}"
    );
    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let (status, body) = app
        .post(
            &format!("/academic/courses/{course}/staff/remove"),
            &admin,
            json!({ "user_id": teacher_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

impl TestApp {
    async fn import_ods(
        &self,
        session: &Session,
        course: &str,
        confirm: bool,
    ) -> (StatusCode, Value) {
        self.send_ods(session, course, confirm, None).await
    }

    async fn confirm_ods(
        &self,
        session: &Session,
        course: &str,
        preview: &Value,
    ) -> (StatusCode, Value) {
        let accepted: serde_json::Map<String, Value> = preview["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row.get("teacher"))
            .map(|t| {
                (
                    t["id"].as_str().unwrap().into(),
                    t["stops_managing"].clone(),
                )
            })
            .collect();
        self.send_ods(session, course, true, Some(json!(accepted).to_string()))
            .await
    }

    async fn send_ods(
        &self,
        session: &Session,
        course: &str,
        confirm: bool,
        accepted: Option<String>,
    ) -> (StatusCode, Value) {
        let boundary = "quantify-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"inscriptos.ods\"\r\n\
             Content-Type: application/vnd.oasis.opendocument.spreadsheet\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(include_bytes!("../../tests/fixtures/inscriptos.ods"));
        if let Some(accepted) = accepted {
            let part = format!(
                "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"accepted\"\r\n\r\n{accepted}"
            );
            body.extend_from_slice(part.as_bytes());
        }
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = axum::http::Request::post(format!(
            "/academic/courses/{course}/import?confirm={confirm}"
        ))
        .header(header::COOKIE, &session.cookie)
        .header("x-csrf-token", &session.csrf)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

fn import_statuses(report: &Value) -> Vec<(String, String)> {
    report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap().to_string(),
                r["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_course_manager_imports_the_enrolment_ods() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let course = app.new_course(TEACHER.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course}/groups"),
            &teacher,
            json!({ "name": "Grupo  Ñandu" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    for (email, document) in [(STUDENT.0, "67890123"), (TEACHER.0, "78901234")] {
        sqlx::query("UPDATE users SET document = ?2 WHERE email = ?1")
            .bind(email)
            .bind(document)
            .execute(&app.pool)
            .await
            .unwrap();
    }

    let student = app.login(STUDENT).await;
    let (status, _) = app.import_ods(&student, &course, false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, preview) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let expected = [
        ("Pérez González, María", "nuevo"),
        ("Rodríguez, Juan", "nuevo"),
        ("O'Neill Silva, Ana", "nuevo"),
        ("López Da Silva, Pedro", "nuevo"),
        ("Martínez, Lucía", "nuevo"),
        ("Martínez, Lucía", "aviso"),
        ("Sin Cédula, Alguien", "error"),
        ("Estudiante, De Prueba", "inscribir"),
        ("Docente, De Prueba", "aviso"),
        ("Suárez, Carla", "nuevo"),
        ("Rojas, Tomás", "aviso"),
        ("Rojas, Tomás", "aviso"),
        ("Docente, De Prueba", "aviso"),
    ]
    .map(|(n, s)| (n.to_string(), s.to_string()));
    assert_eq!(import_statuses(&preview), expected);
    assert!(preview["rows"][12]["message"]
        .as_str()
        .unwrap()
        .contains("personal"));
    assert_eq!(preview["applied"], false);
    assert_eq!(preview["groups_to_create"], json!(["G1", "G2", "GX"]));
    let count = |sql: &'static str| {
        let pool = app.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(
        count("SELECT COUNT(*) FROM users WHERE document = '12345678'").await,
        0
    );

    let (status, applied) = app.import_ods(&teacher, &course, true).await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(import_statuses(&applied), expected);
    assert_eq!(
        count("SELECT COUNT(*) FROM lab_groups WHERE name IN ('G1', 'G2', 'GX')").await,
        3
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM users WHERE document = '12345678' AND email IS NULL AND must_change_password = 1").await,
        1
    );
    let general: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM lab_groups WHERE course_id = ?1 AND name = 'General'",
    )
    .bind(&course)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(general, 0);
    app.login(STUDENT).await;

    let (_, again) = app.import_ods(&teacher, &course, true).await;
    let statuses: Vec<String> = import_statuses(&again)
        .into_iter()
        .map(|(_, s)| s)
        .collect();
    assert_eq!(
        statuses,
        [
            "ya_inscripto",
            "ya_inscripto",
            "ya_inscripto",
            "ya_inscripto",
            "ya_inscripto",
            "aviso",
            "error",
            "ya_inscripto",
            "aviso",
            "ya_inscripto",
            "aviso",
            "aviso",
            "aviso"
        ]
    );
    assert_eq!(again["groups_to_create"], json!([]));
    assert_eq!(
        count("SELECT COUNT(*) FROM users WHERE document IS NOT NULL").await,
        8
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id              JOIN users u ON u.id = gm.user_id WHERE g.name = 'Grupo  Ñandu' AND u.document = '89012345'"
        )
        .await,
        1
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM users WHERE username = document").await,
        0
    );

    let (status, group) = app
        .post(
            &format!("/academic/courses/{course}/groups"),
            &teacher,
            json!({ "name": "G9" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{}/members", group["id"].as_str().unwrap()),
            &teacher,
            json!({ "user_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, both) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(both["rows"][7]["status"], "ya_inscripto");
    let g1: String =
        sqlx::query_scalar("SELECT id FROM lab_groups WHERE course_id = ?1 AND name = 'G1'")
            .bind(&course)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    app.post(
        &format!("/academic/groups/{g1}/members/remove"),
        &teacher,
        json!({ "user_id": student_id }),
    )
    .await;
    let (_, moved) = app.import_ods(&teacher, &course, false).await;
    let row = &moved["rows"][7];
    assert_eq!(row["status"], "aviso");
    assert!(row["message"].as_str().unwrap().contains("G9"), "{row}");
}

#[tokio::test]
async fn an_imported_student_enters_with_the_document_and_picks_password_and_email() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    let (status, _) = app.import_ods(&teacher, &course, true).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, body) = app.try_login(("1.234.567-8", "12345678")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["must_change_password"], true);
    assert_eq!(body["user"]["email"], Value::Null);
    let admin = app.login(ADMIN).await;
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE document = '12345678'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let (status, edited) = app
        .post(
            &format!("/users/{id}"),
            &admin,
            json!({
                "email": "",
                "display_name": "Pérez González, María José",
                "role": "estudiante",
                "document": "1.234.567-8",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["email"], Value::Null);
    assert_eq!(edited["username"], id.as_str());
    let (status, _) = app
        .post(
            &format!("/users/{id}"),
            &admin,
            json!({
                "email": "",
                "display_name": "Pérez González, María José",
                "role": "estudiante",
                "document": "",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let session = app.login(("12345678", "12345678")).await;
    let hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE document = '12345678'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(hash, "");
    let (status, _) = app.get("/academic/context", Some(&session)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.get("/auth/me", Some(&session)).await;
    assert_eq!(status, StatusCode::OK);

    let first = |email: &str, password: &str| json!({ "email": email, "new_password": password });
    let former = app.new_student(&admin, "antes@quantify.local").await;
    let clear = |role: &str, document: Option<&str>| {
        let mut body = json!({ "email": "", "display_name": "Antes", "role": role });
        if let Some(document) = document {
            body["document"] = json!(document);
        }
        body
    };
    for body in [
        clear("estudiante", None),
        clear("docente", Some("9.876.543-2")),
        clear("estudiante", Some("9.876.543-2")),
    ] {
        let (status, _) = app.post(&format!("/users/{former}"), &admin, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, cleared) = app
        .post(&format!("/users/{id}"), &admin, clear("estudiante", None))
        .await;
    assert_eq!(status, StatusCode::OK, "{cleared}");
    assert_eq!(cleared["username"], id.as_str());
    let (status, _) = app
        .post(
            "/auth/first-login",
            &session,
            first(TEACHER.0, "clave-nueva-1"),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = app
        .post(
            &format!("/users/{id}/password"),
            &admin,
            json!({ "password": "reseteada-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let session = app.login(("12345678", "reseteada-1")).await;
    let (status, _) = app
        .post(
            &format!("/users/{id}"),
            &admin,
            json!({ "email": "", "display_name": "X", "role": "estudiante", "document": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    for password in ["corta", "12345678", "1.234.567-8"] {
        let (status, _) = app
            .post(
                "/auth/first-login",
                &session,
                first("maria@quantify.local", password),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{password}");
    }
    let (status, me) = app
        .post(
            "/auth/first-login",
            &session,
            first("maria@quantify.local", "clave-nueva-1"),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["must_change_password"], false);
    let (status, _) = app
        .post(
            "/auth/password",
            &session,
            json!({ "current_password": "clave-nueva-1", "new_password": "1.234.567-8" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            "/auth/first-login",
            &session,
            first("otra@quantify.local", "clave-nueva-2"),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = app.get("/academic/context", Some(&session)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = app.try_login(("12345678", "12345678")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    app.login(("1.234.567-8", "clave-nueva-1")).await;
    app.login(("maria@quantify.local", "clave-nueva-1")).await;
}

#[tokio::test]
async fn document_logins_share_the_attempt_limit() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    app.import_ods(&teacher, &course, true).await;
    let formats = [
        "12345678",
        "1.234.567-8",
        "1234567-8",
        "1 234 567 8",
        "1.234.5678",
    ];
    for (i, login) in formats
        .iter()
        .cycle()
        .take(crate::db::MAX_LOGIN_ATTEMPTS as usize)
        .enumerate()
    {
        let (status, _, _) = app.try_login((login, &format!("mala-{i}"))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = app.try_login(("12.345.678", "12345678")).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn an_account_without_document_is_not_duplicated_by_the_import() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    let maria = app.new_student(&admin, "maria@quantify.local").await;
    let edit = |document: &str| {
        json!({
            "email": "maria@quantify.local",
            "display_name": "Maria Perez",
            "role": "estudiante",
            "document": document,
        })
    };
    let (status, _) = app.post(&format!("/users/{maria}"), &admin, edit("")).await;
    assert_eq!(status, StatusCode::OK);

    let colleague = app
        .new_user(&admin, "ana.silva@quantify.local", "docente")
        .await;
    let (status, _) = app
        .post(
            &format!("/users/{colleague}"),
            &admin,
            json!({ "email": "ana.silva@quantify.local", "display_name": "Ana Silva", "role": "docente" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, preview) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(preview["rows"][0]["status"], "aviso");
    assert_eq!(preview["rows"][2]["status"], "aviso", "{preview}");
    assert_eq!(
        preview["rows"][2]["message"],
        "puede ser la cuenta sin cédula de Ana Silva (ana.silva@quantify.local): si es la misma persona, pedile al admin que le cargue la cédula y volvé a importar; si no, creá la cuenta a mano y pedile al admin que le cargue la cédula"
    );
    assert!(
        preview["rows"][0]["message"]
            .as_str()
            .unwrap()
            .contains("maria@quantify.local"),
        "{preview}"
    );

    let (status, _) = app
        .post(&format!("/users/{maria}"), &admin, edit("12"))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, user) = app
        .post(&format!("/users/{maria}"), &admin, edit("1.234.567-8"))
        .await;
    assert_eq!(status, StatusCode::OK, "{user}");
    assert_eq!(user["document"], "12345678");
    let other = app.new_student(&admin, "otra@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/users/{other}"),
            &admin,
            json!({
                "email": "otra@quantify.local",
                "display_name": "Otra",
                "role": "estudiante",
                "document": "12345678",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (_, preview) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(preview["rows"][0]["status"], "inscribir");
}

#[tokio::test]
async fn documents_stay_with_the_admin_and_never_shadow_a_username() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    app.import_ods(&teacher, &course, true).await;

    let documents = |context: &Value| {
        context["students"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s.get("document").is_some())
            .count()
    };
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    assert_eq!(documents(&context), 0);
    let (_, context) = app.get("/academic/context", Some(&admin)).await;
    assert!(documents(&context) > 0);

    let legacy = app.new_student(&admin, "legado@quantify.local").await;
    sqlx::query("UPDATE users SET username = '99887766' WHERE id = ?1")
        .bind(&legacy)
        .execute(&app.pool)
        .await
        .unwrap();
    let other = app.new_student(&admin, "otro@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/users/{other}"),
            &admin,
            json!({
                "email": "otro@quantify.local",
                "display_name": "Otro",
                "role": "estudiante",
                "document": "9.988.776-6",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    sqlx::query("UPDATE users SET username = '23456789' WHERE id = ?1")
        .bind(&legacy)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE document = '23456789'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, preview) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(preview["rows"][1]["status"], "aviso");
    assert!(
        preview["rows"][1]["message"]
            .as_str()
            .unwrap()
            .contains("usuario de otra cuenta"),
        "{preview}"
    );

    sqlx::query("UPDATE users SET document = '23456789' WHERE email = 'otro@quantify.local'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _, body) = app.try_login(("23456789", "clave-segura")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["id"], legacy.as_str());
}

#[tokio::test]
async fn a_course_manager_unenrolls_a_student_without_work() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let leaving = app.new_student(&teacher, "baja@quantify.local").await;
    let graded = app.new_student(&teacher, "nota@quantify.local").await;
    for user in [&leaving, &graded] {
        app.enroll(&teacher, &course_id, &group_id, user).await;
    }
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let submission = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{submission}/members"),
            &teacher,
            json!({ "user_id": leaving }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, component) = app.grade_item(&teacher, &course_id).await;
    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": component["id"], "student_id": graded, "raw_points": 7.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let uri = format!("/academic/courses/{course_id}/members/remove");
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper_id = app.user_id(&admin, "ayudante@quantify.local").await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/staff"),
            &teacher,
            json!({ "user_id": helper_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let (status, _) = app.post(&uri, &helper, json!({ "user_id": leaving })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
        .bind(&submission)
        .execute(&app.pool)
        .await
        .unwrap();
    let student_id = app.user_id(&admin, STUDENT.0).await;
    sqlx::query("DELETE FROM report_members WHERE submission_id = ?1 AND user_id = ?2")
        .bind(&submission)
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    for user in [&student_id, &graded] {
        let (status, body) = app.post(&uri, &teacher, json!({ "user_id": user })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.to_string().contains("entregas o notas"), "{body}");
    }

    sqlx::query("UPDATE submissions SET course_id = ?2, group_id = NULL WHERE id = ?1")
        .bind(&submission)
        .bind(&course_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, other_group) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo viejo" }),
        )
        .await;
    sqlx::query(
        "INSERT INTO practice_subgroup_assignments (course_id, practice_id, group_id, user_id, \
         subgroup_number, self_assigned, created_at, updated_at) \
         VALUES (?1, 'p1-partes', ?2, ?3, 1, TRUE, ?4, ?4)",
    )
    .bind(&course_id)
    .bind(other_group["id"].as_str().unwrap())
    .bind(&leaving)
    .bind(chrono::Utc::now())
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, body) = app
        .post(&uri, &teacher, json!({ "user_id": leaving }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (enrolled, groups, invitations, pins): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM course_members WHERE course_id = ?1 AND user_id = ?2), \
         (SELECT COUNT(*) FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
          WHERE g.course_id = ?1 AND gm.user_id = ?2), \
         (SELECT COUNT(*) FROM report_members WHERE user_id = ?2), \
         (SELECT COUNT(*) FROM practice_subgroup_assignments WHERE course_id = ?1 AND user_id = ?2)",
    )
    .bind(&course_id)
    .bind(&leaving)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!((enrolled, groups, invitations, pins), (0, 0, 0, 0));
    let (status, _) = app
        .post(&uri, &teacher, json!({ "user_id": leaving }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": component["id"], "student_id": graded, "raw_points": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app.post(&uri, &teacher, json!({ "user_id": graded })).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    sqlx::query("INSERT INTO course_members (course_id, user_id, created_at) VALUES (?1, ?2, ?3)")
        .bind(&course_id)
        .bind(&helper_id)
        .bind(chrono::Utc::now())
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app
        .post(&uri, &teacher, json!({ "user_id": helper_id }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!db::is_course_member(&app.pool, &course_id, &helper_id)
        .await
        .unwrap());

    sqlx::query("DELETE FROM course_members WHERE course_id = ?1 AND user_id = ?2")
        .bind(&course_id)
        .bind(&student_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app
        .post(&uri, &teacher, json!({ "user_id": student_id }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn general_holds_only_students_without_another_group() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    let (_, group) = app
        .post(
            &format!("/academic/courses/{course}/groups"),
            &teacher,
            json!({ "name": "G1" }),
        )
        .await;
    let group = group["id"].as_str().unwrap().to_string();
    let student = app.new_student(&teacher, "solo@quantify.local").await;
    let groups_of = |user: &str| {
        let pool = app.pool.clone();
        let user = user.to_string();
        let course = course.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT g.name FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
                 WHERE g.course_id = ?1 AND gm.user_id = ?2 ORDER BY g.name",
            )
            .bind(course)
            .bind(user)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    let member = json!({ "user_id": student });
    app.post(
        &format!("/academic/courses/{course}/members"),
        &teacher,
        member.clone(),
    )
    .await;
    assert_eq!(groups_of(&student).await, ["General"]);
    app.post(
        &format!("/academic/groups/{group}/members"),
        &teacher,
        member.clone(),
    )
    .await;
    assert_eq!(groups_of(&student).await, ["G1"]);
    let general_id: String =
        sqlx::query_scalar("SELECT id FROM lab_groups WHERE course_id = ?1 AND name = 'General'")
            .bind(&course)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let (status, body) = app
        .post(
            &format!("/academic/groups/{general_id}/members"),
            &teacher,
            member.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(groups_of(&student).await, ["G1"]);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course}/groups"),
            &teacher,
            json!({ "name": " GENERÁL " }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = app
        .post(
            &format!("/academic/groups/{general_id}"),
            &teacher,
            json!({ "name": "General", "subgroup_count": 6, "group_type": "regular" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for (id, name) in [(&general_id, "Sin grupo"), (&group, "General")] {
        let (status, _) = app
            .post(
                &format!("/academic/groups/{id}"),
                &teacher,
                json!({ "name": name, "subgroup_count": 4, "group_type": "regular" }),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
    }
    app.post(
        &format!("/academic/courses/{course}/members"),
        &teacher,
        member.clone(),
    )
    .await;
    assert_eq!(groups_of(&student).await, ["G1"]);
    app.post(
        &format!("/academic/groups/{group}/members/remove"),
        &teacher,
        member,
    )
    .await;
    assert_eq!(groups_of(&student).await, ["General"]);
    let general: String =
        sqlx::query_scalar("SELECT id FROM lab_groups WHERE course_id = ?1 AND name = 'General'")
            .bind(&course)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let (status, body) = app
        .post(
            &format!("/academic/groups/{general}/members/remove"),
            &teacher,
            json!({ "user_id": student }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(groups_of(&student).await, ["General"]);

    app.import_ods(&teacher, &course, true).await;
    let maria: String = sqlx::query_scalar("SELECT id FROM users WHERE document = '12345678'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(groups_of(&maria).await, ["G1"]);

    let solo = app.login(("solo@quantify.local", "clave-segura")).await;
    let (_, context) = app.get("/academic/context", Some(&solo)).await;
    let names: Vec<&str> = context["courses"][0]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["General"]);
}

impl TestApp {
    async fn login_from(&self, ip: [u8; 4], (email, password): (&str, &str)) -> StatusCode {
        let mut request = axum::http::Request::post("/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": password }).to_string(),
            ))
            .unwrap();
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                ip, 4000,
            ))));
        self.app.clone().oneshot(request).await.unwrap().status()
    }
}

#[tokio::test]
async fn one_address_cannot_sweep_documents() {
    let app = TestApp::new().await;
    for i in 0..crate::db::MAX_LOGIN_ATTEMPTS_PER_IP {
        let document = format!("{}", 30_000_000 + u32::from(i));
        let status = app.login_from([10, 0, 0, 1], (&document, &document)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(
        app.login_from([10, 0, 0, 1], TEACHER).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(app.login_from([10, 0, 0, 2], TEACHER).await, StatusCode::OK);
    for _ in 0..crate::db::MAX_LOGIN_ATTEMPTS {
        app.login_from([10, 0, 0, 2], ("ip:10.0.0.3", "x")).await;
    }
    assert_eq!(app.login_from([10, 0, 0, 3], TEACHER).await, StatusCode::OK);
}

#[tokio::test]
async fn the_initial_password_expires_and_the_admin_resets_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    app.import_ods(&teacher, &course, true).await;
    let intruder = app.login(("12345678", "12345678")).await;
    sqlx::query("UPDATE users SET initial_password_until = '2020-01-01T00:00:00Z' WHERE document = '12345678'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _, _) = app.try_login(("12345678", "12345678")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let admin = app.login(ADMIN).await;
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE document = '12345678'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let (status, _) = app
        .post(
            &format!("/users/{id}/password"),
            &admin,
            json!({ "password": "provisoria-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            "/auth/first-login",
            &intruder,
            json!({ "email": "intruso@quantify.local", "new_password": "clave-intrusa-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, body) = app.try_login(("1.234.567-8", "provisoria-1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["must_change_password"], true);
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    let (status, _) = app
        .post(
            &format!("/users/{admin_id}/password"),
            &admin,
            json!({ "password": "admin-nueva-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.get("/auth/me", Some(&admin)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_client_ip_comes_from_the_trusted_proxy_or_the_socket() {
    let state = |trust_proxy: bool| {
        let dir = tempfile::tempdir().unwrap();
        let pool = sqlx::SqlitePool::connect_lazy("sqlite::memory:").unwrap();
        let mut app = (*test_state(pool, &dir)).clone();
        app.trust_proxy = trust_proxy;
        Arc::new(app)
    };
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-for", "1.1.1.1, 9.9.9.9".parse().unwrap());
    let socket = || {
        Some(axum::Extension(axum::extract::ConnectInfo(
            std::net::SocketAddr::from(([10, 0, 0, 7], 4000)),
        )))
    };
    let ip = |trust, headers: &HeaderMap| super::auth::client_ip(&state(trust), headers, socket());
    assert_eq!(ip(true, &headers).as_deref(), Some("9.9.9.9"));
    assert_eq!(ip(false, &headers).as_deref(), Some("10.0.0.7"));
    assert_eq!(ip(true, &HeaderMap::new()).as_deref(), Some("10.0.0.7"));
}

#[tokio::test]
async fn a_student_keeps_the_group_of_a_report_after_leaving_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (status, body) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 2" }),
        )
        .await;
    let member = json!({ "user_id": app.user_id(&teacher, STUDENT.0).await });
    app.post(
        &format!("/academic/groups/{}/members", other["id"].as_str().unwrap()),
        &teacher,
        member.clone(),
    )
    .await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/members/remove"),
            &teacher,
            member,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&student)).await;
    let course = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == course_id.as_str())
        .unwrap();
    let names: Vec<&str> = course["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Grupo 1", "Grupo 2"]);
}

#[tokio::test]
async fn only_a_student_enters_with_the_initial_password() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    app.import_ods(&teacher, &course, true).await;
    assert_eq!(
        app.login_from([10, 0, 0, 9], ("1.234.567-8", "1.234.567-8"))
            .await,
        StatusCode::OK
    );
    let admin = app.login(ADMIN).await;
    let id: String = sqlx::query_scalar("SELECT id FROM users WHERE document = '12345678'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let promote =
        json!({ "email": "maria@quantify.local", "display_name": "María", "role": "docente" });
    let (status, _) = app
        .post(&format!("/users/{id}"), &admin, promote.clone())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    app.post(
        &format!("/users/{id}/password"),
        &admin,
        json!({ "password": "provisoria-1" }),
    )
    .await;
    let (status, body) = app.post(&format!("/users/{id}"), &admin, promote).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query(
        "UPDATE users SET role = 'docente', password_hash = '' WHERE document = '12345678'",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        app.login_from([10, 0, 0, 9], ("1.234.567-8", "1.234.567-8"))
            .await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn parallel_logins_count_before_the_password_check() {
    let app = TestApp::new().await;
    let statuses = futures_util::future::join_all((0..50u32).map(|i| {
        let app = &app;
        async move {
            let document = format!("{}", 40_000_000 + i);
            app.login_from([10, 0, 0, 7], (&document, &document)).await
        }
    }))
    .await;
    let limited = statuses
        .iter()
        .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!(
        limited,
        50 - usize::from(crate::db::MAX_LOGIN_ATTEMPTS_PER_IP)
    );
}

#[tokio::test]
async fn a_correct_login_does_not_count_against_the_address() {
    let app = TestApp::new().await;
    for i in 0..crate::db::MAX_LOGIN_ATTEMPTS_PER_IP - 2 {
        let document = format!("{}", 50_000_000 + u32::from(i));
        app.login_from([10, 0, 0, 8], (&document, &document)).await;
    }
    assert_eq!(app.login_from([10, 0, 0, 8], TEACHER).await, StatusCode::OK);
    app.login_from([10, 0, 0, 8], ("59999999", "59999999"))
        .await;
    assert_eq!(app.login_from([10, 0, 0, 8], TEACHER).await, StatusCode::OK);
}

#[tokio::test]
async fn a_student_only_sees_the_practices_of_their_courses() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let listed = |practices: &Value| {
        practices
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let (_, practices) = app.get("/practices", Some(&student)).await;
    assert!(listed(&practices).contains(&"p1-partes".to_string()));
    assert!(!listed(&practices).contains(&"p3-relajacion".to_string()));
    let (_, context) = app.get("/academic/context", Some(&student)).await;
    assert!(!listed(&context["practices"]).contains(&"p3-relajacion".to_string()));
    let (status, _) = app
        .get("/practices/p3-relajacion/definition", Some(&student))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app
        .post(
            "/practices/p3-relajacion/analyze-preview",
            &student,
            json!({ "measurements": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let set_active = |active: bool| {
        let pool = app.pool.clone();
        let course_id = course_id.clone();
        async move {
            sqlx::query("UPDATE courses SET active = ?2 WHERE id = ?1")
                .bind(course_id)
                .bind(active)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    set_active(false).await;
    let (_, practices) = app.get("/practices", Some(&student)).await;
    assert!(!listed(&practices).contains(&"p1-partes".to_string()));
    let (status, _) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    set_active(true).await;

    let (status, body) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let partner_id = app.new_student(&teacher, "invitado@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let (status, _) = app
        .post(
            &format!("/submissions/{}/members", body["id"].as_str().unwrap()),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let partner = app.login(("invitado@quantify.local", "clave-segura")).await;
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/practices/remove"),
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .get("/practices/p1-partes/definition", Some(&partner))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_institute_manager_duplicates_a_course_without_its_students() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (source, group) = app.course_with_student(&teacher).await;
    let pool = &app.pool;
    let exec = |sql: &'static str| async move {
        sqlx::query(sql).execute(pool).await.unwrap();
    };
    sqlx::query(
        "UPDATE lab_groups SET subgroup_count = 6, group_type = 'recuperacion', \
         weekday = 2, start_time = '08:00', end_time = '11:00' WHERE id = ?1",
    )
    .bind(&group)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO subgroup_names (group_id, number, name, updated_at) \
         VALUES (?1, 1, 'Mesa A', 'x')",
    )
    .bind(&group)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
         VALUES ('inst-orig', ?1, 'Tester', 'digital', 'V', 'V', 'x')",
    )
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    exec(
        "INSERT INTO instruments (id, course_id, name, kind, quantity, unit, created_at) \
         SELECT 'inst-2', course_id, 'Regla', 'analogico', 'L', 'mm', 'x' FROM instruments \
         WHERE id = 'inst-orig'",
    )
    .await;
    exec(
        "INSERT INTO instrument_scales (id, instrument_id, label, full_scale, step, appreciation, \
         internal_res, internal_res_u, b_model, spec_pct_reading, spec_step_coeff, spec_fixed, \
         u_cal_pct, u_cal_fixed, unit, position, created_at) VALUES \
         ('esc-1', 'inst-orig', '20 V', 20, 0.01, NULL, 10000000, 1000, 'fabricante', \
         0.5, 2, 0.003, 0.5, 0.02, 'V', 0, 'x'), \
         ('esc-2', 'inst-orig', '200 V', 200, 0.1, NULL, 10000000, NULL, 'fabricante', \
         0.8, 3, NULL, 0.1, 0, 'V', 1, 'x'), \
         ('esc-3', 'inst-2', '30 cm', 300, 1, 0.5, NULL, NULL, 'apreciacion', \
         NULL, NULL, NULL, 0, 0.25, 'mm', 0, 'x')",
    )
    .await;
    let student = app.login(STUDENT).await;
    let (status, submission) = app.form_submission(&student, &source, &group, 1).await;
    assert_eq!(status, StatusCode::OK, "{submission}");
    exec("UPDATE course_practices SET enabled = 0").await;
    exec(
        "INSERT INTO practices (id, name, description, status) \
         VALUES ('vieja', 'Vieja', '', 'archivada'), ('nueva', 'Nueva', '', 'publicada')",
    )
    .await;
    sqlx::query(
        "INSERT INTO course_practices (course_id, practice_id, enabled, created_at) \
         VALUES (?1, 'vieja', 1, 'x'), (?1, 'nueva', 1, 'x')",
    )
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, \
         position, created_at) VALUES ('parciales', ?1, 'parcial', 'Parciales', 1, 40, 3, 'x')",
    )
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    exec(
        "INSERT INTO grade_components (id, category_id, name, max_points, weight_points, \
         position, created_at) VALUES ('nota', 'parciales', 'P1', 10, NULL, 1, 'x')",
    )
    .await;
    exec(
        "INSERT INTO grade_scores (component_id, student_id, raw_points, updated_at) \
         SELECT 'nota', user_id, 8, 'x' FROM course_members",
    )
    .await;
    sqlx::query(
        "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, \
         position, created_at) VALUES ('informes', ?1, 'informe', 'Informes', 1, 20, 4, 'x')",
    )
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    exec(
        "INSERT INTO grade_components (id, category_id, name, max_points, weight_points, \
         position, created_at, practice_id) VALUES \
         ('i1', 'informes', 'I1', 10, NULL, 1, 'x', 'p1-partes'), \
         ('i2', 'informes', 'I2', 10, NULL, 2, 'x', 'vieja'), \
         ('i3', 'informes', 'I3', 10, NULL, 3, 'x', 'nueva')",
    )
    .await;
    sqlx::query(
        "UPDATE courses SET active = 0, submission_edit_hours = 7, \
         acceptance_window_hours = 9, u_sig_figs = '1', notation = 'decimal', \
         results_published = 1 WHERE id = ?1",
    )
    .bind(&source)
    .execute(pool)
    .await
    .unwrap();
    exec("UPDATE grade_categories SET min_pct = 45 WHERE id = 'parciales'").await;
    for (uri, items) in [
        (
            "scale",
            json!([{ "label": "Aprueba", "min_pct": 60.0, "passing": true },
                   { "label": "Reprueba", "min_pct": 0.0, "passing": false }]),
        ),
        (
            "outcomes",
            json!([{ "label": "Exonera", "min_pct": 85.0 }, { "label": "Reprueba", "min_pct": 0.0 }]),
        ),
    ] {
        let (status, saved) = app
            .put(
                &format!("/grades/courses/{source}/{uri}"),
                &teacher,
                json!({ "items": items }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
    }

    let url = format!("/academic/courses/{source}/duplicate");
    let body = json!({ "name": " Física ", "term": " 2027 " });
    let (status, _) = app.post(&url, &teacher, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    app.new_user(&admin, "plano@quantify.local", "docente")
        .await;
    let plain = app.login(("plano@quantify.local", "clave-segura")).await;
    let (status, _) = app.post(&url, &plain, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/academic/courses/no-existe/duplicate",
            &plain,
            body.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.post(&url, &student, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app
        .post(
            "/academic/courses/no-existe/duplicate",
            &admin,
            body.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for blank in [
        json!({ "name": " ", "term": "2027" }),
        json!({ "name": "F", "term": "" }),
    ] {
        let (status, _) = app.post(&url, &admin, blank).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    let (status, copy) = app.post(&url, &admin, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    assert_eq!(copy["name"], "Física");
    assert_eq!(copy["term"], "2027");
    assert_eq!(copy["active"], true);
    assert_eq!(copy["submission_edit_hours"], 7.0);
    assert_eq!(copy["acceptance_window_hours"], 9.0);
    assert_eq!(copy["u_sig_figs"], "1");
    assert_eq!(copy["notation"], "decimal");
    assert_eq!(copy["institute_id"], "instituto");
    assert_eq!(copy["results_published"], false);
    let copy = copy["id"].as_str().unwrap().to_string();
    let copied_book = app.gradebook(&admin, &copy).await;
    let source_book = app.gradebook(&admin, &source).await;
    assert_eq!(copied_book["scale"], source_book["scale"]);
    assert_eq!(copied_book["scale"][0]["label"], "Aprueba");
    assert_eq!(copied_book["outcomes"], source_book["outcomes"]);
    assert_eq!(copied_book["outcomes"][0]["label"], "Exonera");
    let min_pcts = |book: &Value| {
        book["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["name"].clone(), c["min_pct"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(min_pcts(&copied_book), min_pcts(&source_book));
    assert!(min_pcts(&copied_book).contains(&(json!("Parciales"), json!(45.0))));
    for table in ["grade_scale", "course_outcomes"] {
        let copied_ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM {table} WHERE course_id = ?1"
        )))
        .bind(&copy)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(copied_ids.len(), 2, "{table}");
        assert!(
            copied_ids.iter().all(
                |id| uuid::Uuid::parse_str(id).is_ok_and(|u| u.hyphenated().to_string() == *id)
            ),
            "{table} {copied_ids:?}"
        );
    }

    let rows = |sql: &'static str, course: String| async move {
        sqlx::query_as::<_, (String, i64, String)>(sql)
            .bind(course)
            .fetch_all(pool)
            .await
            .unwrap()
    };
    let groups = "SELECT name, subgroup_count, group_type || ' ' || COALESCE(weekday, '-') \
         || ' ' || COALESCE(start_time, '-') || ' ' || COALESCE(end_time, '-') FROM lab_groups \
         WHERE course_id = ?1 ORDER BY name";
    let copied = rows(groups, copy.clone()).await;
    assert_eq!(copied, rows(groups, source.clone()).await);
    assert_eq!(copied.iter().filter(|g| g.0 == "General").count(), 1);
    assert!(copied.contains(&("Grupo 1".into(), 6, "recuperacion 2 08:00 11:00".into())));
    let practices = "SELECT practice_id, enabled, '' FROM course_practices WHERE course_id = ?1 \
         ORDER BY practice_id";
    assert_eq!(
        rows(practices, copy.clone()).await,
        vec![
            ("nueva".into(), 1, "".into()),
            ("p1-partes".into(), 0, "".into())
        ]
    );
    let staff =
        "SELECT user_id, manager, '' FROM course_staff WHERE course_id = ?1 ORDER BY user_id";
    let copied_staff = rows(staff, copy.clone()).await;
    assert_eq!(copied_staff, rows(staff, source.clone()).await);
    assert!(copied_staff.iter().any(|s| s.1 == 1));

    let catalog = |course: String| async move {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT i.id, s.id, json_object('instrument', json_object('name', i.name, \
             'kind', i.kind, 'quantity', i.quantity, 'unit', i.unit), 'label', s.label, \
             'full_scale', s.full_scale, 'step', s.step, 'appreciation', s.appreciation, \
             'internal_res', s.internal_res, 'internal_res_u', s.internal_res_u, \
             'b_model', s.b_model, 'spec_pct_reading', s.spec_pct_reading, \
             'spec_step_coeff', s.spec_step_coeff, 'spec_fixed', s.spec_fixed, \
             'u_cal_pct', s.u_cal_pct, 'u_cal_fixed', s.u_cal_fixed, 'unit', s.unit, \
             'position', s.position) AS data FROM instruments i \
             JOIN instrument_scales s ON s.instrument_id = i.id WHERE i.course_id = ?1 \
             ORDER BY data",
        )
        .bind(course)
        .fetch_all(pool)
        .await
        .unwrap()
    };
    let (original, copied) = (catalog(source.clone()).await, catalog(copy.clone()).await);
    assert_eq!(original.len(), 3);
    let data =
        |rows: &[(String, String, String)]| rows.iter().map(|r| r.2.clone()).collect::<Vec<_>>();
    assert_eq!(data(&copied), data(&original));
    assert!(copied
        .iter()
        .all(|c| original.iter().all(|o| o.0 != c.0 && o.1 != c.1)));
    let copied_instruments: std::collections::HashSet<_> = copied.iter().map(|c| &c.0).collect();
    assert_eq!(copied_instruments.len(), 2);

    let count = |sql: &'static str| {
        let copy = copy.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .bind(copy)
                .fetch_one(pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(
        count("SELECT COUNT(*) FROM course_members WHERE course_id = ?1").await,
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM group_members m JOIN lab_groups g ON g.id = m.group_id \
         WHERE g.course_id = ?1"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM subgroup_names n JOIN lab_groups g ON g.id = n.group_id \
         WHERE g.course_id = ?1"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM grade_components c JOIN grade_categories k ON k.id = c.category_id \
         WHERE k.course_id = ?1 AND k.kind = 'parcial' AND k.name = 'Parciales' AND k.equal_items = 1 \
         AND k.total_points = 40 AND k.position = 3 AND c.name = 'P1' AND c.max_points = 10 \
         AND c.id <> 'nota' AND k.id <> 'parciales'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM grade_components c JOIN grade_categories k ON k.id = c.category_id \
         WHERE k.course_id = ?1 AND k.kind = 'informe' AND ((c.name = 'I3' AND \
         c.practice_id = 'nueva') OR (c.name IN ('I1', 'I2') AND c.practice_id IS NULL))"
        )
        .await,
        3
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM practice_subgroup_assignments WHERE course_id = ?1").await,
        0
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM submissions WHERE course_id = ?1").await,
        0
    );
    assert_eq!(
        count(
            "SELECT COUNT(*) FROM grade_scores s JOIN grade_components c ON c.id = s.component_id \
         JOIN grade_categories k ON k.id = c.category_id WHERE k.course_id = ?1"
        )
        .await,
        0
    );
    let source_count = |sql: &'static str| {
        let source = source.clone();
        async move {
            sqlx::query_scalar::<_, i64>(sql)
                .bind(source)
                .fetch_one(pool)
                .await
                .unwrap()
        }
    };
    for sql in [
        "SELECT COUNT(*) FROM practice_subgroup_assignments WHERE course_id = ?1",
        "SELECT COUNT(*) FROM submissions WHERE course_id = ?1",
        "SELECT COUNT(*) FROM grade_scores s JOIN grade_components c ON c.id = s.component_id \
         JOIN grade_categories k ON k.id = c.category_id WHERE k.course_id = ?1",
        "SELECT COUNT(*) FROM course_members WHERE course_id = ?1",
    ] {
        assert!(source_count(sql).await > 0, "{sql}");
    }

    let manager_id = app.user_id(&admin, "plano@quantify.local").await;
    let (status, _) = app
        .post(
            "/academic/institutes/instituto/staff",
            &admin,
            json!({ "user_id": manager_id, "manager": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            "/academic/courses/no-existe/duplicate",
            &plain,
            body.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, again) = app.post(&url, &plain, body).await;
    assert_eq!(status, StatusCode::OK, "{again}");
}

#[tokio::test]
async fn duplicate_course_rejects_a_former_institute_manager() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let source = app.new_course(TEACHER.0).await;
    let manager_id = app.new_user(&admin, "jefe@quantify.local", "docente").await;
    sqlx::query("UPDATE institute_staff SET manager = 1 WHERE user_id = ?1")
        .bind(&manager_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let manager = db::AuthUser {
        id: manager_id.clone(),
        username: "jefe".into(),
        email: None,
        display_name: "Jefe".into(),
        role: db::Role::Docente,
        document: None,
    };
    let copy = db::duplicate_course(&app.pool, &manager, &source, "Copia", "2027")
        .await
        .unwrap();
    assert!(copy.is_some());
    sqlx::query("UPDATE institute_staff SET manager = 0 WHERE user_id = ?1")
        .bind(&manager_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let denied = db::duplicate_course(&app.pool, &manager, &source, "Copia", "2028")
        .await
        .unwrap();
    assert!(denied.is_none());
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(after, before);
}

#[tokio::test]
async fn an_admin_duplicating_a_missing_course_gets_nothing() {
    let app = TestApp::new().await;
    let admin = db::AuthUser {
        id: "admin".into(),
        username: "admin".into(),
        email: None,
        display_name: "Admin".into(),
        role: db::Role::Admin,
        document: None,
    };
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let copy = db::duplicate_course(&app.pool, &admin, "no-existe", "Copia", "2027")
        .await
        .unwrap();
    assert!(copy.is_none());
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM courses")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(after, before);
}

#[tokio::test]
async fn duplicating_a_course_without_general_keeps_its_groups() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let (status, course) = app
        .post(
            "/academic/courses",
            &admin,
            json!({ "name": "Vacío", "term": "2026", "institute_id": "instituto" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{course}");
    let source = course["id"].as_str().unwrap();
    let (status, group) = app
        .post(
            &format!("/academic/courses/{source}/groups"),
            &admin,
            json!({ "name": "Martes", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{group}");
    let (status, copy) = app
        .post(
            &format!("/academic/courses/{source}/duplicate"),
            &admin,
            json!({ "name": "Vacío", "term": "2027" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM lab_groups WHERE course_id = ?1")
        .bind(copy["id"].as_str().unwrap())
        .fetch_all(&app.pool)
        .await
        .unwrap();
    assert_eq!(names, vec!["Martes".to_string()]);
}

#[tokio::test]
async fn a_manager_sets_the_k_of_the_practice_its_parts_and_given_quantities() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let (status, old) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{old}");
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let k = |k: f64| json!({ "expansion": { "mode": "k", "k": k } });
    let uri = "/practices/p1-partes/expansion";

    let (status, _) = app.post(uri, &helper, k(3.0)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for invalid in [
        k(0.5),
        k(4.5),
        json!({ "expansion": { "mode": "t", "k": 2 } }),
    ] {
        let (status, body) = app.post(uri, &teacher, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let changes = |body: Value| -> Vec<String> {
        serde_json::from_value(body["changes"].clone()).unwrap_or_default()
    };
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    assert!(changes(draft).is_empty());
    let without_mode = json!({ "expansion": { "k": 3 } });
    let (status, body) = app.post(uri, &teacher, without_mode).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    assert!(
        changes(draft).contains(&"Cambia la incertidumbre expandida (k = 2 → k = 3)".to_string())
    );

    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(definition["expansion"]["k"], json!(3.0));
    let part = &definition["parts"][0];
    let part_uri = format!(
        "/practices/p1-partes/parts/{}/expansion",
        part["id"].as_str().unwrap()
    );
    let (status, _) = app.post(&part_uri, &helper, k(1.5)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.post(&part_uri, &teacher, k(5.0)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = app
        .post(
            "/practices/p1-partes/parts/nada/expansion",
            &teacher,
            k(1.5),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = app.post(&part_uri, &teacher, k(1.5)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    let part_change = format!(
        "Cambia la incertidumbre expandida de la parte {} (k = 2 → k = 1,5)",
        part["title"].as_str().unwrap()
    );
    assert!(changes(draft).contains(&part_change));
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(definition["parts"][0]["expansion"]["k"], json!(1.5));
    let (status, _) = app
        .post(&part_uri, &teacher, json!({ "expansion": null }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert!(definition["parts"][0]["expansion"].is_null());

    let (status, body) = app.post(&part_uri, &teacher, k(1.5)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    let (status, body) = app
        .post(
            "/practices/p1-partes/versions",
            &teacher,
            json!({ "expected_fingerprint": draft["fingerprint"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["new_version"], json!(true), "{body}");
    let other_id = app.new_student(&teacher, "otro@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &other_id).await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;
    let (status, new) = app.form_submission(&other, &course_id, &group_id, 2).await;
    assert_eq!(status, StatusCode::OK, "{new}");
    let part_id = part["id"].as_str().unwrap();
    let ks = |submission: Value, session: Session| {
        let app = &app;
        async move {
            let (status, analysis) = app
                .post(
                    "/practices/p1-partes/analyze-preview",
                    &session,
                    json!({
                        "measurements": measurements_input(&submission["measurements"]),
                        "submission_id": submission["id"],
                    }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{analysis}");
            let part = analysis["parts"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["part_id"] == part_id)
                .unwrap()
                .clone();
            (analysis["k"].clone(), part["analysis"]["k"].clone())
        }
    };
    assert_eq!(ks(old, student).await, (json!(2.0), json!(2.0)));
    assert_eq!(ks(new, other).await, (json!(3.0), json!(1.5)));

    let mut length = definition["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "L")
        .unwrap()
        .clone();
    let quantity_uri = format!(
        "/practices/p1-partes/quantities/{}",
        length["id"].as_str().unwrap()
    );
    length["given_k"] = json!(5.0);
    let (status, _) = app.post(&quantity_uri, &helper, length.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = app.post(&quantity_uri, &teacher, length.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    length["given_k"] = json!(1.0);
    let (status, body) = app.post(&quantity_uri, &teacher, length.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["given_k"], json!(1.0));
    let (status, analysis) = app
        .post(
            "/practices/p1-partes/analyze-preview",
            &teacher,
            json!({
                "draft": true,
                "measurements": [{ "quantity_id": length["id"], "values": [1.0], "given_u": 2.0 }],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{analysis}");
    let l = analysis["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "L")
        .unwrap();
    assert_eq!(
        (
            l["result"]["u_c"].clone(),
            l["result"]["u_expanded"].clone()
        ),
        (json!(2.0), json!(6.0))
    );

    let given = |given_k: f64| {
        json!({
            "symbol": "D", "name": "Diámetro", "unit": "m", "repeated": false, "quantity": null, "is_given": true,
            "has_uncertainty": true, "given_k": given_k,
        })
    };
    let (status, _) = app
        .post("/practices/p1-partes/quantities", &teacher, given(5.0))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, created) = app
        .post("/practices/p1-partes/quantities", &teacher, given(1.5))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["given_k"], json!(1.5));
    let (_, analysis) = app
        .post(
            "/practices/p1-partes/analyze-preview",
            &teacher,
            json!({
                "draft": true,
                "measurements": [{ "quantity_id": created["id"], "values": [1.0], "given_u": 3.0 }],
            }),
        )
        .await;
    let d = analysis["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "D")
        .unwrap();
    assert_eq!(d["result"]["u_c"], json!(2.0), "{d}");
}

#[tokio::test]
async fn a_manager_sets_student_t_and_the_parts_inherit_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let uri = "/practices/p1-partes/expansion";
    for (invalid, error) in [
        (
            json!({ "expansion": { "mode": "t", "confidence": 97 } }),
            "68,27 %",
        ),
        (
            json!({ "expansion": { "mode": "t", "confidence": 95, "k": 2 } }),
            "no se indica factor k",
        ),
        (
            json!({ "expansion": { "mode": "x", "k": 2 } }),
            "con un factor k o con t de Student",
        ),
    ] {
        let (status, body) = app.post(uri, &teacher, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains(error), "{body}");
    }
    let t95 = json!({ "expansion": { "mode": "t", "confidence": 95 } });
    let (status, body) = app.post(uri, &teacher, t95).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    let changes: Vec<String> = serde_json::from_value(draft["changes"].clone()).unwrap();
    assert!(
        changes.contains(&"Cambia la incertidumbre expandida (k = 2 → t 95 %)".to_string()),
        "{changes:?}"
    );
    let (status, body) = app
        .post(
            "/practices/p1-partes/versions",
            &teacher,
            json!({ "expected_fingerprint": draft["fingerprint"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["new_version"], json!(true), "{body}");

    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(
        definition["expansion"],
        json!({ "mode": "t", "confidence": 95.0 })
    );
    assert!(definition["parts"][0]["expansion"].is_null());
    let (status, analysis) = app
        .post(
            "/practices/p1-partes/analyze-preview",
            &teacher,
            json!({ "draft": true, "measurements": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{analysis}");
    for part in analysis["parts"].as_array().unwrap() {
        assert_eq!(part["analysis"]["confidence"], json!(95.0), "{part}");
    }

    let part_uri = format!(
        "/practices/p1-partes/parts/{}/expansion",
        definition["parts"][0]["id"].as_str().unwrap()
    );
    let (status, body) = app
        .post(
            &part_uri,
            &teacher,
            json!({ "expansion": { "mode": "t", "confidence": 97 } }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = app
        .post(
            &part_uri,
            &teacher,
            json!({ "expansion": { "mode": "t", "confidence": 99 } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(
        definition["parts"][0]["expansion"],
        json!({ "mode": "t", "confidence": 99.0 })
    );
    let (status, body) = app
        .post(&part_uri, &teacher, json!({ "expansion": null }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = app
        .post(
            uri,
            &teacher,
            json!({ "expansion": { "mode": "t", "confidence": 99 } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    let changes: Vec<String> = serde_json::from_value(draft["changes"].clone()).unwrap();
    assert_eq!(
        changes,
        vec!["Cambia la incertidumbre expandida (t 95 % → t 99 %)".to_string()]
    );
    let (status, body) = app
        .post(
            "/practices/p1-partes/versions",
            &teacher,
            json!({ "expected_fingerprint": draft["fingerprint"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["new_version"], json!(true), "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(
        definition["expansion"],
        json!({ "mode": "t", "confidence": 99.0 })
    );
    assert!(definition["parts"][0]["expansion"].is_null());
}

#[tokio::test]
async fn a_manager_sets_the_significance_tails_and_u_tolerance() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let uri = "/practices/p1-partes/compatibility";
    for alpha in [json!(2), json!(0), json!("5")] {
        let (status, body) = app
            .post(
                uri,
                &teacher,
                json!({ "compatibility": { "alpha": alpha } }),
            )
            .await;
        assert!(status.is_client_error(), "{alpha}: {body}");
    }
    let (status, body) = app
        .post(
            uri,
            &teacher,
            json!({ "compatibility": { "alpha": 5, "alhpa": 1 } }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = app
        .post(uri, &teacher, json!({ "compatibility": { "alpha": 3 } }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        json!("La significación tiene que ser 1 %, 5 % o 10 %.")
    );
    let (status, body) = app
        .post(uri, &teacher, json!({ "compatibility": { "alpha": 1 } }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(definition["compatibility"]["alpha"], json!(1.0));

    let g1 = definition["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["symbol"] == "g1")
        .unwrap()
        .clone();
    assert_eq!(g1["tails"], json!("dos"));
    let result_uri = format!(
        "/practices/p1-partes/results/{}",
        g1["id"].as_str().unwrap()
    );
    let edit = |extra: Value| {
        let mut body = json!({
            "symbol": g1["symbol"], "name": g1["name"], "unit": g1["unit"], "formula": g1["formula"],
            "is_final": g1["is_final"], "has_uncertainty": g1["has_uncertainty"],
        });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body
    };
    for invalid in [json!({ "tails": "ambas" }), json!({ "tolerance_u": -1 })] {
        let (status, body) = app.post(&result_uri, &teacher, edit(invalid)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (status, body) = app
        .post(&result_uri, &teacher, edit(json!({ "tails": "mayor " })))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["tails"], json!("mayor"));

    let tolerance_uri = format!("{result_uri}/tolerance");
    let g1_of = |definition: &Value| {
        definition["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["symbol"] == "g1")
            .unwrap()
            .clone()
    };
    let (status, body) = app
        .post(&tolerance_uri, &teacher, json!({ "tolerance_u": -2 }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], json!(crate::practices::TOLERANCE_U_ERROR));
    for invalid in [json!({ "toleranceU": 3 }), json!({})] {
        let (status, _) = app.post(&tolerance_uri, &teacher, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, body) = app
        .post(
            &tolerance_uri,
            &teacher,
            json!({ "tolerance": 1, "tolerance_u": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let g1 = g1_of(&definition);
    assert_eq!(
        (&g1["tails"], &g1["tolerance"], &g1["tolerance_u"]),
        (&json!("mayor"), &json!(1.0), &json!(4.0))
    );
    let (status, body) = app
        .post(
            &tolerance_uri,
            &teacher,
            json!({ "tolerance": 2, "tolerance_u": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let g1 = g1_of(&definition);
    assert_eq!(
        (&g1["tolerance"], &g1["tolerance_u"]),
        (&json!(2.0), &Value::Null)
    );
    let (status, body) = app
        .post(&tolerance_uri, &teacher, json!({ "tolerance_u": 3 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(
        (
            &g1_of(&definition)["tolerance"],
            &g1_of(&definition)["tolerance_u"]
        ),
        (&json!(2.0), &json!(3.0))
    );
    let (status, body) = app
        .post(
            &tolerance_uri,
            &teacher,
            json!({ "tolerance": null, "tolerance_u": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let g1 = g1_of(&definition);
    assert_eq!(
        (&g1["tolerance"], &g1["tolerance_u"]),
        (&Value::Null, &Value::Null)
    );

    let (status, body) = app
        .post(&result_uri, &teacher, edit(json!({ "tails": "menor " })))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["tails"], json!("menor"));

    for invalid in [
        json!({}),
        json!({ "alpha": 1 }),
        json!({ "compatibility": { "alpha": 1 }, "extra": true }),
    ] {
        let (status, body) = app.post(uri, &teacher, invalid.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}: {body}");
    }
    for invalid in [
        json!({}),
        json!({ "expansion": { "mode": "k", "k": 3 }, "extra": true }),
    ] {
        let (status, body) = app
            .post("/practices/p1-partes/expansion", &teacher, invalid.clone())
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}: {body}");
    }
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert_eq!(definition["compatibility"]["alpha"], json!(1.0));

    let (status, _) = app
        .post(uri, &teacher, json!({ "compatibility": null }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert!(definition["compatibility"].is_null());
}

#[tokio::test]
async fn only_staff_see_the_compatibility_verdict() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let section = definition["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["quantities"].as_array().unwrap().contains(&json!("T1")))
        .unwrap()["id"]
        .clone();
    let (status, body) = app
        .post(
            "/practices/p1-partes/results",
            &teacher,
            json!({ "symbol": "T_t", "name": "T teórico", "unit": "s", "formula": "5", "compare_with": "T1", "section_id": section }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    let (status, body) = app
        .post(
            "/practices/p1-partes/versions",
            &teacher,
            json!({ "expected_fingerprint": draft["fingerprint"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            json!({ "status": "aprobada", "teacher_comment": "", "results_visible": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let preview = json!({
        "measurements": measurements_input(&created["measurements"]),
        "submission_id": id,
    });
    for (session, staff) in [(&teacher, true), (&student, false)] {
        let (status, detail) = app.get(&format!("/submissions/{id}"), Some(session)).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert!(detail["analysis"].is_object(), "{detail}");
        assert_eq!(
            compatibility_sections(&detail["analysis"]),
            staff as usize,
            "{detail}"
        );
        let (status, analysis) = app
            .post(
                "/practices/p1-partes/analyze-preview",
                session,
                preview.clone(),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{analysis}");
        assert_eq!(
            compatibility_sections(&analysis),
            staff as usize,
            "{analysis}"
        );
    }
}

fn compatibility_sections(analysis: &serde_json::Value) -> usize {
    std::iter::once(analysis)
        .chain(
            analysis["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| &p["analysis"]),
        )
        .filter(|a| a.get("compatibility").is_some())
        .count()
}

#[tokio::test]
async fn course_managers_load_reference_values_by_level() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let (course, group) = app.course_with_student(&teacher).await;
    let result: String = sqlx::query_scalar(
        "SELECT id FROM practice_results WHERE practice_id = 'p1-partes' ORDER BY position LIMIT 1",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let url = format!("/academic/courses/{course}/practices/p1-partes/references");
    let (status, body) = app.get(&url, Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({ "show_reference": false, "references": [] }));

    let (status, first) = app
        .post(
            &url,
            &teacher,
            json!({ "result_id": result, "value": 9.8, "u_expanded": 0.1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["k"], 2.0);
    assert_eq!(first["group_id"], Value::Null);
    let (status, again) = app
        .post(
            &url,
            &teacher,
            json!({ "result_id": result, "value": 9.7, "k": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["value"], 9.7);
    assert_eq!(again["u_expanded"], Value::Null);
    assert_eq!(again["k"], 2.0);
    for k in [0.5, 4.5] {
        let (status, body) = app
            .post(
                &url,
                &teacher,
                json!({ "result_id": result, "value": 9.7, "k": k }),
            )
            .await;
        assert_eq!(
            (status, &body["k"]),
            (StatusCode::OK, &json!(2.0)),
            "{body}"
        );
    }
    let (status, _) = app
        .post(
            &url,
            &teacher,
            json!({ "result_id": result, "group_id": group, "value": 9.6 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, sub) = app
        .post(
            &url,
            &teacher,
            json!({ "result_id": result, "group_id": group, "subgroup_number": 2,
                    "value": 9.5, "u_expanded": 0.2, "k": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{sub}");

    let other_course = app.new_course(TEACHER.0).await;
    let (_, other_group) = app
        .post(
            &format!("/academic/courses/{other_course}/groups"),
            &teacher,
            json!({ "name": "Otro" }),
        )
        .await;
    for invalid in [
        json!({ "result_id": result, "value": 1, "u_expanded": -0.1 }),
        json!({ "result_id": result, "value": 1, "u_expanded": 0.1, "k": 0.5 }),
        json!({ "result_id": result, "value": 1, "u_expanded": 0.1, "k": 4.5 }),
        json!({ "result_id": "nada", "value": 1 }),
        json!({ "result_id": result, "value": 1, "group_id": other_group["id"] }),
        json!({ "result_id": result, "value": 1, "group_id": group, "subgroup_number": 5 }),
        json!({ "result_id": result, "value": 1, "group_id": group, "subgroup_number": 0 }),
        json!({ "result_id": result, "value": 1, "subgroup_number": 1 }),
    ] {
        let (status, body) = app.post(&url, &teacher, invalid.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid} {body}");
    }
    let infinite = db::upsert_reference(
        &app.pool,
        &course,
        "p1-partes",
        db::UpsertReference {
            result_id: result.clone(),
            group_id: None,
            subgroup_number: None,
            value: f64::INFINITY,
            u_expanded: None,
            k: None,
        },
    )
    .await;
    assert!(infinite.is_err());

    app.new_user(&admin, "plano@quantify.local", "docente")
        .await;
    let plain = app.login(("plano@quantify.local", "clave-segura")).await;
    let student = app.login(STUDENT).await;
    let show_url = format!("/academic/courses/{course}/practices/p1-partes/show-reference");
    let delete_url = format!("{url}/{}", sub["id"].as_str().unwrap());
    for session in [&plain, &student] {
        assert_eq!(app.get(&url, Some(session)).await.0, StatusCode::FORBIDDEN);
        let body = json!({ "result_id": result, "value": 1 });
        assert_eq!(app.post(&url, session, body).await.0, StatusCode::FORBIDDEN);
        assert_eq!(
            app.post(&show_url, session, json!({ "show": true }))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            app.delete(&delete_url, session).await.0,
            StatusCode::FORBIDDEN
        );
    }
    let missing = format!("/academic/courses/{course}/practices/nada/references");
    assert_eq!(
        app.get(&missing, Some(&teacher)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.post(
            &missing,
            &teacher,
            json!({ "result_id": result, "value": 1 })
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.post(
            &format!("/academic/courses/{course}/practices/nada/show-reference"),
            &teacher,
            json!({ "show": true }),
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.delete(&format!("{url}/no-existe"), &teacher).await.0,
        StatusCode::NOT_FOUND
    );

    let (status, _) = app.post(&show_url, &teacher, json!({ "show": true })).await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = app.get(&url, Some(&teacher)).await;
    assert_eq!(body["show_reference"], true);
    assert_eq!(body["references"].as_array().unwrap().len(), 3);

    let value = |refs: std::collections::HashMap<String, db::Reference>| refs[&result].value;
    let resolve = |in_group: bool, n: Option<i64>| {
        let (pool, course, group) = (app.pool.clone(), course.clone(), group.clone());
        async move {
            let g = in_group.then_some(group.as_str());
            db::resolve_references(&pool, &course, "p1-partes", g, n)
                .await
                .unwrap()
        }
    };
    assert_eq!(value(resolve(true, Some(2)).await), 9.5);
    assert_eq!(value(resolve(true, Some(1)).await), 9.6);
    assert_eq!(value(resolve(true, None).await), 9.6);
    assert_eq!(value(resolve(false, None).await), 9.7);

    let (status, copy) = app
        .post(
            &format!("/academic/courses/{course}/duplicate"),
            &admin,
            json!({ "name": "Copia", "term": "2027" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let copy_id = copy["id"].as_str().unwrap();
    let (_, copied) = app
        .get(
            &format!("/academic/courses/{copy_id}/practices/p1-partes/references"),
            Some(&admin),
        )
        .await;
    assert_eq!(copied["show_reference"], true);
    let copied = copied["references"].as_array().unwrap();
    let new_group: String =
        sqlx::query_scalar("SELECT id FROM lab_groups WHERE course_id = ?1 AND name = 'Grupo 1'")
            .bind(copy_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let levels: Vec<_> = copied
        .iter()
        .map(|r| {
            (
                r["group_id"].clone(),
                r["subgroup_number"].clone(),
                r["value"].clone(),
            )
        })
        .collect();
    assert_eq!(
        levels,
        vec![
            (Value::Null, Value::Null, json!(9.7)),
            (json!(new_group), Value::Null, json!(9.6)),
            (json!(new_group), json!(2), json!(9.5)),
        ]
    );
    assert_eq!(copied[0]["k"], 2.0);
    assert_eq!(copied[2]["k"], 4.0);
    assert!(copied
        .iter()
        .all(|c| c["id"] != first["id"] && c["id"] != sub["id"]));

    let (status, _) = app.delete(&delete_url, &teacher).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        app.delete(&delete_url, &teacher).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = app
        .post(
            &url,
            &teacher,
            json!({ "result_id": result, "group_id": group, "subgroup_number": 3, "value": 9.4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(resolve(true, Some(3)).await), 9.4);
    for count in [2, 4] {
        let (status, body) = app
            .post(
                &format!("/academic/groups/{group}"),
                &teacher,
                json!({ "name": "Grupo 1", "subgroup_count": count, "group_type": "regular" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(value(resolve(true, Some(3)).await), 9.6);
    sqlx::query("DELETE FROM lab_groups WHERE id = ?1")
        .bind(&group)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, body) = app.get(&url, Some(&teacher)).await;
    let left = body["references"].as_array().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["group_id"], Value::Null);
}

#[tokio::test]
async fn reference_values_follow_their_result_and_need_an_enabled_practice() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course, _) = app.course_with_student(&teacher).await;
    let url = format!("/academic/courses/{course}/practices/p1-partes/references");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let result = |symbol: &str| {
        definition["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["symbol"] == symbol)
            .unwrap()
            .clone()
    };
    let q = result("Q");
    let q_id = q["id"].as_str().unwrap().to_string();
    for (id, value) in [
        (q_id.clone(), 3.0),
        (result("g1")["id"].as_str().unwrap().into(), 9.8),
    ] {
        let (status, body) = app
            .post(&url, &teacher, json!({ "result_id": id, "value": value }))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let result_uri = format!("/practices/p1-partes/results/{q_id}");
    let (status, body) = app
        .post(
            &result_uri,
            &teacher,
            json!({
                "symbol": "Qf", "name": q["name"], "unit": q["unit"], "formula": q["formula"],
                "is_final": q["is_final"], "has_uncertainty": q["has_uncertainty"],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let published = crate::practices::current_version(&app.pool, "p1-partes")
        .await
        .unwrap()
        .unwrap()
        .definition;
    let published_q = published.results.iter().find(|r| r.id == q_id).unwrap();
    assert_eq!(published_q.symbol, "Q");
    let resolved = db::resolve_references(&app.pool, &course, "p1-partes", None, None)
        .await
        .unwrap();
    assert_eq!(resolved[&published_q.id].value, 3.0);
    let listed_q = |body: &Value| {
        body["references"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["result_id"] == json!(q_id))
            .cloned()
    };
    let (_, body) = app.get(&url, Some(&teacher)).await;
    assert_eq!(body["references"].as_array().unwrap().len(), 2);
    assert_eq!(listed_q(&body).unwrap()["result_symbol"], "Qf");

    let (status, body) = app.delete(&result_uri, &teacher).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = app.get(&url, Some(&teacher)).await;
    assert_eq!(body["references"].as_array().unwrap().len(), 2);
    let q_reference = listed_q(&body).unwrap();
    assert_eq!(q_reference["result_symbol"], "Q");
    assert_eq!(q_reference["result_name"], q["name"]);
    assert_eq!(q_reference["result_unit"], q["unit"]);
    let (status, body) = app
        .post(&url, &teacher, json!({ "result_id": q_id, "value": 4 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], q_reference["id"]);
    let resolved = db::resolve_references(&app.pool, &course, "p1-partes", None, None)
        .await
        .unwrap();
    assert_eq!(resolved[&q_id].value, 4.0);

    sqlx::query(
        "INSERT INTO reference_values (id, course_id, practice_id, result_id, value) \
         VALUES ('huerfana', ?1, 'p1-partes', 'fantasma', 1)",
    )
    .bind(&course)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO practice_versions (id, practice_id, number, definition_json, published_at) \
         VALUES ('vieja', 'p1-partes', -1, ?1, '2026-01-01T00:00:00Z')",
    )
    .bind(
        json!({ "results": [{ "id": "viejo", "symbol": "V", "name": "Viejo", "unit": "m" }] })
            .to_string(),
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO reference_values (id, course_id, practice_id, result_id, value) \
         VALUES ('de-version-vieja', ?1, 'p1-partes', 'viejo', 2)",
    )
    .bind(&course)
    .execute(&app.pool)
    .await
    .unwrap();
    let (_, body) = app.get(&url, Some(&teacher)).await;
    let listed = body["references"].as_array().unwrap();
    assert_eq!(listed.len(), 4, "{body}");
    let orphan = |id: &str| listed.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(orphan("huerfana")["orphan"], true);
    assert_eq!(orphan("huerfana")["result_symbol"], "");
    assert_eq!(orphan("huerfana")["result_name"], "Resultado borrado");
    assert_eq!(orphan("huerfana")["result_unit"], "");
    let old = orphan("de-version-vieja");
    assert_eq!(
        (&old["orphan"], &old["result_symbol"]),
        (&json!(true), &json!("V"))
    );
    assert_eq!(
        (&old["result_name"], &old["result_unit"]),
        (&json!("Viejo"), &json!("m"))
    );
    assert_eq!(orphan(q_reference["id"].as_str().unwrap())["orphan"], false);
    for id in ["huerfana", "de-version-vieja"] {
        assert_eq!(
            app.delete(&format!("{url}/{id}"), &teacher).await.0,
            StatusCode::OK
        );
    }
    let (_, body) = app.get(&url, Some(&teacher)).await;
    assert_eq!(body["references"].as_array().unwrap().len(), 2);

    let admin = app.login(ADMIN).await;
    let helper = app
        .new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let (status, body) = app
        .post(
            &format!("/academic/courses/{course}/staff"),
            &teacher,
            json!({ "user_id": helper, "manager": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let (status, body) = app.get(&url, Some(&helper)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["references"].as_array().unwrap().len(), 2);
    let (status, _) = app
        .post(&url, &helper, json!({ "result_id": q_id, "value": 5 }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, copy) = app
        .post(
            &format!("/academic/courses/{course}/duplicate"),
            &admin,
            json!({ "name": "Copia", "term": "2027" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let copied: Vec<String> = sqlx::query_scalar(
        "SELECT result_id FROM reference_values WHERE course_id = ?1 ORDER BY result_id",
    )
    .bind(copy["id"].as_str().unwrap())
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(copied.len(), 2);
    assert!(copied.contains(&q_id));
    assert!(!copied.contains(&"fantasma".to_string()));

    let q_url = format!("{url}/{}", q_reference["id"].as_str().unwrap());
    assert_eq!(app.delete(&q_url, &teacher).await.0, StatusCode::OK);
    let (_, body) = app.get(&url, Some(&teacher)).await;
    let listed = body["references"].as_array().unwrap();
    assert_eq!(listed.len(), 1);
    let g1_reference = format!("{url}/{}", listed[0]["id"].as_str().unwrap());

    let (status, _) = app
        .post(
            &format!("/academic/courses/{course}/practices/remove"),
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(&url, &teacher, json!({ "result_id": q_id, "value": 9.8 }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(app.get(&url, Some(&teacher)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        app.delete(&g1_reference, &teacher).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course}/practices/p1-partes/show-reference"),
            &teacher,
            json!({ "show": true }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_submission_compares_with_its_most_specific_reference() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course, group) = app.course_with_student(&teacher).await;
    let g1: String = sqlx::query_scalar(
        "SELECT id FROM practice_results WHERE practice_id = 'p1-partes' AND symbol = 'g1'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let url = format!("/academic/courses/{course}/practices/p1-partes/references");
    for body in [
        json!({ "result_id": g1, "value": 1.0 }),
        json!({ "result_id": g1, "group_id": group, "subgroup_number": 2, "value": 2.0 }),
        json!({ "result_id": g1, "group_id": group, "subgroup_number": 1, "value": 9.8, "u_expanded": 0.2 }),
    ] {
        let (status, body) = app.post(&url, &teacher, body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let student = app.login(STUDENT).await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    let quantity = |symbol: &str| {
        definition["quantities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["symbol"] == symbol)
            .unwrap()["id"]
            .clone()
    };
    let (status, created) = app
        .post(
            "/submissions/form",
            &student,
            json!({
                "course_id": course,
                "group_id": group,
                "practice_id": "p1-partes",
                "measurements": [
                    { "quantity_id": quantity("T1"), "values": [2.0, 2.01, 1.99] },
                    { "quantity_id": quantity("L"), "values": [1.0] }
                ],
                "subgroup_number": 1,
                "student_results": [],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    db::save_student_results(
        &app.pool,
        &id,
        &[db::StudentResultInput {
            symbol: "g1".into(),
            value: 9.9,
            u_expanded: Some(0.3),
        }],
        false,
    )
    .await
    .unwrap();

    let detail_url = format!("/submissions/{id}");
    let (status, detail) = app.get(&detail_url, Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let reference = &detail["references"]["g1"];
    assert_eq!(reference["level"], "subgrupo", "{reference}");
    assert_eq!(
        (&reference["value"], &reference["k"]),
        (&json!(9.8), &json!(2.0))
    );
    let derived = detail["analysis"]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["analysis"]["derived"].as_array().unwrap())
        .find(|d| d["symbol"] == "g1")
        .unwrap()
        .clone();
    let app_row = &reference["app"];
    assert_eq!(app_row["value"], derived["value"]);
    let value = derived["value"].as_f64().unwrap();
    let deviation = app_row["deviation_pct"].as_f64().unwrap();
    assert!((deviation - (value - 9.8) / 9.8 * 100.0).abs() < 1e-9);
    assert_eq!(app_row["compatibility"]["tails"], "dos");
    assert!(app_row["compatibility"].get("with").is_none());
    let student_row = &reference["student"];
    assert_eq!(
        (&student_row["value"], &student_row["u_expanded"]),
        (&json!(9.9), &json!(0.3))
    );
    assert!(student_row["compatibility"]["compatible"].is_boolean());

    let has_references = |detail: &Value| {
        detail["references"]
            .as_object()
            .is_some_and(|r| r.contains_key("g1"))
    };
    let show_url = format!("/academic/courses/{course}/practices/p1-partes/show-reference");
    let review = |visible: bool| json!({ "status": "aprobada", "teacher_comment": "", "results_visible": visible });
    for (show, visible, seen) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let (status, body) = app.post(&show_url, &teacher, json!({ "show": show })).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _) = app
            .post(
                &format!("/submissions/{id}/review"),
                &teacher,
                review(visible),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let (_, detail) = app.get(&detail_url, Some(&student)).await;
        assert_eq!(has_references(&detail), seen, "{show} {visible} {detail}");
        assert_eq!(detail["show_reference"], show);
        let (_, detail) = app.get(&detail_url, Some(&teacher)).await;
        assert!(has_references(&detail));
    }
    sqlx::query("UPDATE submissions SET course_id = NULL WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, detail) = app.get(&detail_url, Some(&student)).await;
    assert_eq!(detail["show_reference"], true, "{detail}");
    assert!(has_references(&detail), "{detail}");
    assert_eq!(detail["course_id"], course.as_str());
    let (_, detail) = app.get(&detail_url, Some(&teacher)).await;
    assert!(has_references(&detail), "{detail}");
    sqlx::query("UPDATE course_practices SET enabled = FALSE WHERE course_id = ?1")
        .bind(&course)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, detail) = app.get(&detail_url, Some(&student)).await;
    assert!(!has_references(&detail), "{detail}");
    assert_eq!(detail["show_reference"], false);
    let (_, detail) = app.get(&detail_url, Some(&teacher)).await;
    assert!(!has_references(&detail), "{detail}");
    assert!(
        db::resolve_references(&app.pool, &course, "p1-partes", Some(&group), Some(1))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_manager_turns_the_weighted_regression_on_and_off() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let uri = "/practices/fluidos-1/regression";
    let on = json!({ "regression": { "weighted": true } });
    let (status, _) = app.post(uri, &helper, on.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for invalid in [
        json!({ "regression": { "weighted": "si" } }),
        json!({ "regression": { "weighted": true, "otro": 1 } }),
        json!({}),
    ] {
        let (status, body) = app.post(uri, &teacher, invalid).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            body["error"]
                .as_str()
                .unwrap()
                .starts_with("Cuerpo inválido: "),
            "{body}"
        );
    }
    let (status, _) = app
        .post(
            "/practices/fluidos-1/parts/nada/regression",
            &teacher,
            on.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, partes) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    let part_uri = format!(
        "/practices/p1-partes/parts/{}/regression",
        partes["parts"][0]["id"].as_str().unwrap()
    );
    for not_regression in ["/practices/p1-partes/regression", part_uri.as_str()] {
        let (status, body) = app.post(not_regression, &teacher, on.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{not_regression}");
        assert_eq!(
            body["error"],
            json!("El ajuste ponderado solo se puede elegir en una regresión lineal.")
        );
        let on_part = not_regression == part_uri;
        for (common, ok) in [
            (json!(null), true),
            (json!({ "weighted": false }), !on_part),
        ] {
            let (status, body) = app
                .post(not_regression, &teacher, json!({ "regression": common }))
                .await;
            let expected = if ok {
                StatusCode::OK
            } else {
                StatusCode::BAD_REQUEST
            };
            assert_eq!(status, expected, "{not_regression}: {body}");
        }
    }
    let (_, after) = app
        .get("/practices/p1-partes/definition", Some(&teacher))
        .await;
    assert!(after.get("regression").is_none(), "{after}");
    assert!(after["parts"][0].get("regression").is_none(), "{after}");
    let (_, draft) = app
        .get("/practices/p1-partes/draft-changes", Some(&teacher))
        .await;
    assert_eq!(draft["kind"], json!("none"), "{draft}");
    let off = json!({ "regression": { "weighted": false } });
    let (status, body) = app.post(uri, &teacher, off).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, definition) = app
        .get("/practices/fluidos-1/definition", Some(&teacher))
        .await;
    assert!(definition.get("regression").is_none(), "{definition}");
    let (_, draft) = app
        .get("/practices/fluidos-1/draft-changes", Some(&teacher))
        .await;
    assert_eq!(draft["kind"], json!("none"), "{draft}");
    let (status, body) = app.post(uri, &teacher, on).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/fluidos-1/draft-changes", Some(&teacher))
        .await;
    assert_eq!(draft["kind"], json!("structural"), "{draft}");
    assert_eq!(
        draft["changes"],
        json!(["Cambia la regresión (común → ponderada)"])
    );

    let (_, definition) = app
        .get("/practices/fluidos-1/definition", Some(&teacher))
        .await;
    assert_eq!(definition["regression"], json!({ "weighted": true }));
    let measurements = fluidos_1_measurements(&definition);
    let (app, teacher) = (&app, &teacher);
    let weighted = move |measurements: Value| async move {
        let (status, analysis) = app
            .post(
                "/practices/fluidos-1/analyze-preview",
                teacher,
                json!({ "draft": true, "measurements": measurements }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{analysis}");
        analysis["regression"]["weighted"].clone()
    };
    assert_eq!(weighted(measurements.clone()).await, json!(true));

    let (status, body) = app.post(uri, teacher, json!({ "regression": null })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(weighted(measurements).await.is_null());
    let (_, draft) = app
        .get("/practices/fluidos-1/draft-changes", Some(teacher))
        .await;
    assert_eq!(draft["kind"], json!("none"), "{draft}");
}

async fn submission_weighted(app: &TestApp, (session, created): &(Session, Value)) -> Value {
    let (status, analysis) = app
        .post(
            "/practices/fluidos-1/analyze-preview",
            session,
            json!({
                "measurements": created["measurements"],
                "submission_id": created["id"],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{analysis}");
    assert!(analysis["regression"].is_object(), "{analysis}");
    analysis["regression"]["weighted"].clone()
}

fn fluidos_1_measurements(definition: &Value) -> Value {
    let id = |s: &str| {
        definition["quantities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["symbol"] == s)
            .unwrap()["id"]
            .clone()
    };
    let m = |s: &str, values: Value, given_u: Value, point_replicas: Value| json!({ "quantity_id": id(s), "values": values, "given_u": given_u, "point_replicas": point_replicas });
    json!([
        m("h", json!([0.30, 0.20, 0.10]), json!(1e-3), Value::Null),
        m(
            "V",
            json!([]),
            Value::Null,
            json!([[1e-4, 1.1e-4], [1e-4, 1.1e-4], [1e-4, 1.1e-4]])
        ),
        m(
            "t",
            json!([]),
            Value::Null,
            json!([[10.0, 10.4], [15.0, 15.6], [30.0, 31.0]])
        ),
        m("R", json!([5e-4]), json!(1e-6), Value::Null),
        m("L", json!([0.10]), json!(1e-4), Value::Null),
        m("g", json!([9.8]), json!(0.01), Value::Null),
        m("rho", json!([1000.0]), Value::Null, Value::Null),
        m("Temp", json!([20.0]), Value::Null, Value::Null),
    ])
}

#[tokio::test]
async fn a_published_weighted_regression_stays_with_the_submissions_made_under_it() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let (status, body) = app
        .post(
            &format!("/academic/courses/{course_id}/practices"),
            &teacher,
            json!({ "practice_id": "fluidos-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let publish = |regression: Value| {
        let (app, teacher) = (&app, &teacher);
        async move {
            let (status, body) = app
                .post(
                    "/practices/fluidos-1/regression",
                    teacher,
                    json!({ "regression": regression }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (_, draft) = app
                .get("/practices/fluidos-1/draft-changes", Some(teacher))
                .await;
            let (status, body) = app
                .post(
                    "/practices/fluidos-1/versions",
                    teacher,
                    json!({ "expected_fingerprint": draft["fingerprint"] }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["new_version"], json!(true), "{body}");
        }
    };
    let submit = |session: Session, subgroup: i64| {
        let (app, course_id, group_id) = (&app, &course_id, &group_id);
        async move {
            let (status, body) = app
                .post(
                    &format!("/academic/groups/{group_id}/practice-subgroup"),
                    &session,
                    json!({ "practice_id": "fluidos-1", "subgroup_number": subgroup }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (_, definition) = app
                .get("/practices/fluidos-1/definition", Some(&session))
                .await;
            let measurements = fluidos_1_measurements(&definition);
            let (status, created) = app
                .post(
                    "/submissions/form",
                    &session,
                    json!({
                        "course_id": course_id,
                        "group_id": group_id,
                        "practice_id": "fluidos-1",
                        "measurements": measurements,
                        "subgroup_number": subgroup,
                        "student_results": [],
                    }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{created}");
            (
                session,
                json!({ "id": created["id"], "measurements": measurements }),
            )
        }
    };
    publish(json!({ "weighted": true })).await;
    let first = submit(app.login(STUDENT).await, 1).await;
    assert_eq!(submission_weighted(&app, &first).await, json!(true));

    publish(Value::Null).await;
    let other_id = app.new_student(&teacher, "otro@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &other_id).await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;
    let second = submit(other, 2).await;
    assert!(submission_weighted(&app, &second).await.is_null());
    assert_eq!(submission_weighted(&app, &first).await, json!(true));
}

#[tokio::test]
async fn a_part_keeps_its_weighted_fit_until_its_kind_changes_explicitly() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    sqlx::query("UPDATE practices SET status = 'borrador' WHERE id = 'fluidos-1'")
        .execute(&app.pool)
        .await
        .unwrap();
    let mut ids = Vec::new();
    for title in ["A", "B", "C"] {
        let (status, part) = app
            .post(
                "/practices/fluidos-1/parts",
                &teacher,
                json!({ "title": title }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{part}");
        ids.push(part["id"].as_str().unwrap().to_string());
    }
    let (a, b, c) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
    let kind_of = |part: String, kind: &'static str| {
        let (app, teacher) = (&app, &teacher);
        async move {
            let (status, body) = app
                .post(
                    &format!("/practices/fluidos-1/parts/{part}/analysis-kind"),
                    teacher,
                    json!({ "analysis_kind": kind }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    let regression_of_a = || async {
        let (_, def) = app
            .get("/practices/fluidos-1/definition", Some(&teacher))
            .await;
        def["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == a.as_str())
            .unwrap()["regression"]
            .clone()
    };
    let weigh_a = || async {
        let (status, body) = app
            .post(
                &format!("/practices/fluidos-1/parts/{a}/regression"),
                &teacher,
                json!({ "regression": { "weighted": true } }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(regression_of_a().await, json!({ "weighted": true }));
    };

    weigh_a().await;
    for up in [true, false] {
        let (status, body) = app
            .post(
                &format!("/practices/fluidos-1/parts/{b}/move"),
                &teacher,
                json!({ "up": up }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));

    let (status, section) = app
        .post(
            "/practices/fluidos-1/sections",
            &teacher,
            json!({ "title": "Serie" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{section}");
    let section = section["id"].as_str().unwrap().to_string();
    let (_, def) = app
        .get("/practices/fluidos-1/definition", Some(&teacher))
        .await;
    for q in def["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| q["per_point"] == true && q["is_given"] == false)
    {
        let (status, body) = app
            .post(
                &format!(
                    "/practices/fluidos-1/quantities/{}/section",
                    q["id"].as_str().unwrap()
                ),
                &teacher,
                json!({ "section_id": section }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let section_in = |part: Option<&str>| {
        let (app, teacher, uri) = (
            &app,
            &teacher,
            format!("/practices/fluidos-1/sections/{section}"),
        );
        let part = part.map(str::to_string);
        async move {
            let (status, body) = app
                .post(&uri, teacher, json!({ "title": "Serie", "part_id": part }))
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    section_in(Some(&a)).await;
    weigh_a().await;
    for part in [None, Some(b.as_str()), None, Some(a.as_str())] {
        section_in(part).await;
    }
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));

    section_in(Some(b.as_str())).await;
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));
    kind_of(c.clone(), "estadistico").await;
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));
    let (status, body) = app
        .delete(&format!("/practices/fluidos-1/parts/{c}"), &teacher)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));
    section_in(None).await;
    kind_of(a.clone(), "regresion_lineal").await;
    section_in(Some(a.as_str())).await;
    let (_, def) = app
        .get("/practices/fluidos-1/definition", Some(&teacher))
        .await;
    let part_a = def["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == a.as_str())
        .unwrap();
    assert_eq!(part_a["effective_kind"], json!("regresion_lineal"), "{def}");
    assert_eq!(part_a["regression"], json!({ "weighted": true }));
    section_in(None).await;
    kind_of(b.clone(), "regresion_lineal").await;
    assert_eq!(regression_of_a().await, json!({ "weighted": true }));
    section_in(Some(b.as_str())).await;
    kind_of(a.clone(), "estadistico").await;
    assert!(regression_of_a().await.is_null());
}

#[tokio::test]
async fn a_new_series_part_is_compared_with_the_published_series_fit() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let new_part = |title: &'static str| {
        let (app, teacher) = (&app, &teacher);
        async move {
            let (status, part) = app
                .post(
                    "/practices/fluidos-1/parts",
                    teacher,
                    json!({ "title": title }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{part}");
            part["id"].as_str().unwrap().to_string()
        }
    };
    let a = new_part("A").await;
    let (status, section) = app
        .post(
            "/practices/fluidos-1/sections",
            &teacher,
            json!({ "title": "Serie" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{section}");
    let section = section["id"].as_str().unwrap().to_string();
    let (_, def) = app
        .get("/practices/fluidos-1/definition", Some(&teacher))
        .await;
    for q in def["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|q| q["per_point"] == true && q["is_given"] == false)
    {
        let (status, body) = app
            .post(
                &format!(
                    "/practices/fluidos-1/quantities/{}/section",
                    q["id"].as_str().unwrap()
                ),
                &teacher,
                json!({ "section_id": section }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let section_in = |part: &str| {
        let (app, teacher) = (&app, &teacher);
        let (uri, part) = (
            format!("/practices/fluidos-1/sections/{section}"),
            part.to_string(),
        );
        async move {
            let (status, body) = app
                .post(&uri, teacher, json!({ "title": "Serie", "part_id": part }))
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    section_in(&a).await;
    let (status, body) = app
        .post(
            &format!("/practices/fluidos-1/parts/{a}/regression"),
            &teacher,
            json!({ "regression": { "weighted": true } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, draft) = app
        .get("/practices/fluidos-1/draft-changes", Some(&teacher))
        .await;
    let (status, body) = app
        .post(
            "/practices/fluidos-1/versions",
            &teacher,
            json!({ "expected_fingerprint": draft["fingerprint"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let b = new_part("B").await;
    section_in(&b).await;
    let (_, draft) = app
        .get("/practices/fluidos-1/draft-changes", Some(&teacher))
        .await;
    let changes = draft["changes"].as_array().unwrap();
    assert!(
        changes.iter().any(|c| c == "Se agrega la parte B"),
        "{draft}"
    );
    let regression: Vec<&Value> = changes
        .iter()
        .filter(|c| c.as_str().unwrap().starts_with("Cambia la regresión"))
        .collect();
    assert_eq!(
        regression,
        [&json!(
            "Cambia la regresión de la parte B (ponderada → común)"
        )],
        "{draft}"
    );
}

impl TestApp {
    async fn upload(
        &self,
        session: &Session,
        practice: &str,
        name: &str,
        content: &[u8],
    ) -> (StatusCode, Value) {
        self.upload_to(
            session,
            &format!("/practices/{practice}/files"),
            name,
            content,
        )
        .await
    }

    async fn upload_to(
        &self,
        session: &Session,
        uri: &str,
        name: &str,
        content: &[u8],
    ) -> (StatusCode, Value) {
        let boundary = "quantify-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
             Content-Type: application/pdf\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let request = axum::http::Request::post(uri)
            .header(header::COOKIE, &session.cookie)
            .header("x-csrf-token", &session.csrf)
            .header(
                header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn download(&self, session: &Session, file_id: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let request = axum::http::Request::get(format!("/files/{file_id}"))
            .header(header::COOKIE, &session.cookie)
            .body(Body::empty())
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, headers, bytes.to_vec())
    }

    fn stored(&self, file_id: &str) -> std::path::PathBuf {
        self._dir.path().join("files").join(file_id)
    }

    fn stored_count(&self) -> usize {
        std::fs::read_dir(self._dir.path().join("files"))
            .map(|dir| dir.count())
            .unwrap_or(0)
    }
}

#[tokio::test]
async fn a_manager_uploads_lists_downloads_and_deletes_practice_files() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (status, file) = app
        .upload(&teacher, "p1-partes", "Guía.PDF", b"%PDF-1.4 guia")
        .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert_eq!(file["original_name"], "Guía.PDF");
    assert_eq!(file["ext"], "pdf");
    assert_eq!(file["size"], 13);
    let id = file["id"].as_str().unwrap().to_string();
    assert!(app.stored(&id).exists());

    let (status, listed) = app.get("/practices/p1-partes/files", Some(&teacher)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], id.as_str());
    assert!(listed[0].get("owner_id").is_none());

    let (status, headers, body) = app.download(&teacher, &id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"%PDF-1.4 guia");
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"Gu_a.PDF\"; filename*=UTF-8''Gu%C3%ADa.PDF"
    );

    let uri = format!("/practices/p1-partes/files/{id}");
    assert_eq!(app.delete(&uri, &teacher).await.0, StatusCode::OK);
    assert!(!app.stored(&id).exists());
    let (_, listed) = app.get("/practices/p1-partes/files", Some(&teacher)).await;
    assert_eq!(listed, json!([]));
    assert_eq!(app.delete(&uri, &teacher).await.0, StatusCode::NOT_FOUND);
    assert_eq!(app.download(&teacher, &id).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn practice_files_reject_bad_extensions_and_large_uploads() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let long = format!("{}.pdf", "a".repeat(252));
    for name in ["virus.exe", "sin-extension", "../.pdf", long.as_str()] {
        let (status, body) = app.upload(&teacher, "p1-partes", name, b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}: {body}");
    }
    let exact = vec![b'a'; crate::files::MAX_FILE_SIZE];
    let (status, body) = app.upload(&teacher, "p1-partes", "datos.CSV", &exact).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let big = vec![b'a'; crate::files::MAX_FILE_SIZE + 1];
    let (status, _) = app.upload(&teacher, "p1-partes", "datos.csv", &big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let huge = vec![b'a'; crate::files::MAX_FILE_SIZE + 128 * 1024];
    let (status, _) = app.upload(&teacher, "p1-partes", "datos.csv", &huge).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(app.stored_count(), 1);
    let (_, listed) = app.get("/practices/p1-partes/files", Some(&teacher)).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(
        app.upload(&teacher, "no-existe", "a.pdf", b"x").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn practice_files_follow_the_practice_visibility() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (_, file) = app.upload(&teacher, "p1-partes", "guia.pdf", b"guia").await;
    let id = file["id"].as_str().unwrap().to_string();
    let (_, other) = app
        .upload(&teacher, "p3-relajacion", "otra.pdf", b"otra")
        .await;
    let other = other["id"].as_str().unwrap().to_string();

    let student = app.login(STUDENT).await;
    let (status, listed) = app.get("/practices/p1-partes/files", Some(&student)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["id"], id.as_str());
    let (status, _, body) = app.download(&student, &id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"guia");
    assert_eq!(
        app.upload(&student, "p1-partes", "a.pdf", b"x").await.0,
        StatusCode::FORBIDDEN
    );
    let uri = format!("/practices/p1-partes/files/{id}");
    assert_eq!(app.delete(&uri, &student).await.0, StatusCode::FORBIDDEN);
    let (status, _) = app
        .get("/practices/p3-relajacion/files", Some(&student))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.download(&student, &other).await.0,
        StatusCode::NOT_FOUND
    );

    app.new_user(&admin, "ayudante@quantify.local", "docente")
        .await;
    let helper = app.login(("ayudante@quantify.local", "clave-segura")).await;
    let (status, _) = app.get("/practices/p1-partes/files", Some(&helper)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        app.upload(&helper, "p1-partes", "a.pdf", b"x").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(app.delete(&uri, &helper).await.0, StatusCode::FORBIDDEN);
    let wrong_owner = format!("/practices/p3-relajacion/files/{id}");
    assert_eq!(
        app.delete(&wrong_owner, &teacher).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(app.stored(&id).exists());
}

#[tokio::test]
async fn unsafe_file_names_download_with_a_safe_content_disposition() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (status, file) = app
        .upload(&teacher, "p1-partes", "dir/Año ñ.txt", b"hola")
        .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    assert_eq!(file["original_name"], "Año ñ.txt");
    sqlx::query("UPDATE files SET original_name = ?1")
        .bind("a\"b\r\nSet-Cookie: x=1;\u{7}ñ.txt")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, headers, _) = app.download(&teacher, file["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"a_b__Set-Cookie: x=1;__.txt\"; \
         filename*=UTF-8''a%22b%0D%0ASet-Cookie%3A%20x%3D1%3B%07%C3%B1.txt"
    );
    assert!(headers.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn deleting_a_practice_deletes_its_files() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (status, practice) = app
        .post(
            "/practices",
            &teacher,
            json!({ "name": "Con guía", "analysis_kind": "estadistico" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{practice}");
    let practice = practice["id"].as_str().unwrap().to_string();
    let (status, file) = app.upload(&teacher, &practice, "guia.pdf", b"guia").await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let id = file["id"].as_str().unwrap().to_string();
    assert!(app.stored(&id).exists());
    let (status, body) = app
        .delete(&format!("/practices/{practice}"), &teacher)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!app.stored(&id).exists());
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM files")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn a_file_owned_by_something_else_is_not_downloadable() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (_, file) = app.upload(&teacher, "p1-partes", "guia.pdf", b"x").await;
    let id = file["id"].as_str().unwrap();
    for (kind, owner) in [("submission", "no-existe"), ("otra-cosa", "p1-partes")] {
        sqlx::query("UPDATE files SET owner_kind = ?1, owner_id = ?2 WHERE id = ?3")
            .bind(kind)
            .bind(owner)
            .bind(id)
            .execute(&app.pool)
            .await
            .unwrap();
        for session in [&teacher, &admin] {
            let (status, _, body) = app.download(session, id).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{kind}");
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["error"], "archivo no encontrado", "{kind}");
        }
    }
}

impl TestApp {
    async fn submission_with_files(&self) -> (Session, Session, String) {
        let teacher = self.login(TEACHER).await;
        let (course_id, group_id) = self.course_with_student(&teacher).await;
        let student = self.login(STUDENT).await;
        let (status, created) = self
            .form_submission(&student, &course_id, &group_id, 1)
            .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        (
            teacher,
            student,
            created["id"].as_str().unwrap().to_string(),
        )
    }

    async fn member(
        &self,
        teacher: &Session,
        submission: &str,
        email: &str,
        status: &str,
    ) -> Session {
        let user = self.new_student(teacher, email).await;
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
             VALUES (?1, ?2, 'member', ?3, ?4)",
        )
        .bind(submission)
        .bind(&user)
        .bind(status)
        .bind(chrono::Utc::now())
        .execute(&self.pool)
        .await
        .unwrap();
        self.login((email, "clave-segura")).await
    }
}

#[tokio::test]
async fn submission_members_attach_and_staff_only_read() {
    let app = TestApp::new().await;
    let (teacher, student, id) = app.submission_with_files().await;
    let partner = app
        .member(&teacher, &id, "companero@quantify.local", "accepted")
        .await;
    let uri = format!("/submissions/{id}/files");
    let (status, file) = app
        .upload_to(&student, &uri, "Informe.pdf", b"%PDF informe")
        .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let fid = file["id"].as_str().unwrap().to_string();
    assert!(app.stored(&fid).exists());

    for session in [&student, &partner, &teacher] {
        let (status, listed) = app.get(&uri, Some(session)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(listed[0]["id"], fid.as_str());
        let (status, _, body) = app.download(session, &fid).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"%PDF informe");
    }
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(detail["can_attach"], true);
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert_eq!(detail["can_attach"], false);

    let (status, body) = app.upload_to(&teacher, &uri, "a.pdf", b"x").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let file_uri = format!("{uri}/{fid}");
    assert_eq!(
        app.delete(&file_uri, &teacher).await.0,
        StatusCode::FORBIDDEN
    );
    assert!(app.stored(&fid).exists());

    let (status, body) = app.upload_to(&partner, &uri, "virus.exe", b"x").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"]
        .as_str()
        .unwrap()
        .starts_with("tipo de archivo"));
    let big = vec![b'a'; crate::files::MAX_FILE_SIZE + 1];
    let (status, body) = app.upload_to(&partner, &uri, "datos.csv", &big).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["error"], "el archivo supera los 10 MB");

    assert_eq!(app.delete(&file_uri, &partner).await.0, StatusCode::OK);
    assert!(!app.stored(&fid).exists());
    assert_eq!(
        app.delete(&file_uri, &partner).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(app.get(&uri, Some(&student)).await.1, json!([]));
}

#[tokio::test]
async fn staff_responses_never_offer_to_attach() {
    let app = TestApp::new().await;
    let (teacher, _, id) = app.submission_with_files().await;
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            json!({ "status": "pendiente" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_attach"], false);
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/report"),
            &teacher,
            json!({ "subgroup_number": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_attach"], false);
}

#[tokio::test]
async fn a_submission_without_course_follows_its_group_course() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    sqlx::query("UPDATE submissions SET course_id = NULL")
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(detail["can_attach"], true);
    sqlx::query("UPDATE courses SET active = 0")
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(detail["can_attach"], false);
    assert_eq!(detail["course_active"], false);
    let (status, body) = app
        .upload_to(&student, &format!("/submissions/{id}/files"), "a.pdf", b"x")
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn strangers_and_pending_invitees_cannot_touch_submission_files() {
    let app = TestApp::new().await;
    let (teacher, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}/files");
    let (_, file) = app.upload_to(&student, &uri, "informe.pdf", b"x").await;
    let fid = file["id"].as_str().unwrap().to_string();
    let invited = app
        .member(&teacher, &id, "invitado@quantify.local", "pending")
        .await;
    app.new_student(&teacher, "ajeno@quantify.local").await;
    let stranger = app.login(("ajeno@quantify.local", "clave-segura")).await;
    for session in [&invited, &stranger] {
        let detail = app
            .get(&format!("/submissions/{id}"), Some(session))
            .await
            .0;
        assert_eq!(app.get(&uri, Some(session)).await.0, detail);
        assert_eq!(app.upload_to(session, &uri, "a.pdf", b"x").await.0, detail);
        let file_uri = format!("{uri}/{fid}");
        assert_eq!(app.delete(&file_uri, session).await.0, detail);
        assert_eq!(app.download(session, &fid).await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        app.get(&uri, Some(&student))
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn reviewed_published_or_archived_submissions_keep_their_files_read_only() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}/files");
    let (_, file) = app.upload_to(&student, &uri, "informe.pdf", b"x").await;
    let fid = file["id"].as_str().unwrap().to_string();
    let file_uri = format!("{uri}/{fid}");
    let set = |sql: &'static str| {
        let pool = app.pool.clone();
        async move { sqlx::query(sql).execute(&pool).await.unwrap() }
    };
    let (submitted_at,): (String,) = sqlx::query_as("SELECT submitted_at FROM submissions")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    for (change, expected) in [
        (
            "UPDATE submissions SET status = 'observada'",
            "ya fue corregida",
        ),
        (
            "UPDATE submissions SET results_visible_to_student = 1",
            "con los resultados habilitados por el docente",
        ),
        ("UPDATE courses SET active = 0", "archivado"),
        (
            "UPDATE submissions SET entry_mode = 'csv'",
            "Las entregas por CSV no se pueden modificar.",
        ),
        (
            "UPDATE submissions SET submitted_at = '2000-01-01T00:00:00Z'",
            "El plazo de edición venció",
        ),
    ] {
        sqlx::query("UPDATE submissions SET status = 'pendiente', results_visible_to_student = 0, entry_mode = 'form', submitted_at = ?1")
        .bind(&submitted_at)
        .execute(&app.pool)
        .await
        .unwrap();
        set(change).await;
        let (status, body) = app.upload_to(&student, &uri, "otro.pdf", b"y").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{change}: {body}");
        assert!(body["error"].as_str().unwrap().contains(expected), "{body}");
        let (status, body) = app.delete(&file_uri, &student).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{change}: {body}");
        assert!(body["error"].as_str().unwrap().contains(expected), "{body}");
        let (status, listed) = app.get(&uri, Some(&student)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(app.download(&student, &fid).await.0, StatusCode::OK);
        let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
        assert_eq!(detail["can_attach"], false, "{change}");
        set("UPDATE courses SET active = 1").await;
    }
    assert!(app.stored(&fid).exists());
    assert_eq!(app.stored_count(), 1);
}

#[tokio::test]
async fn the_eleventh_file_is_rejected() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(detail["can_attach"], true);
    let uri = format!("/submissions/{id}/files");
    for n in 0..crate::submissions::MAX_SUBMISSION_FILES {
        let (status, body) = app
            .upload_to(&student, &uri, &format!("hoja{n}.csv"), b"a,b")
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (first, second) = tokio::join!(
        app.upload_to(&student, &uri, "once.pdf", b"x"),
        app.upload_to(&student, &uri, "doce.pdf", b"x"),
    );
    for (status, body) in [first, second] {
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(
            body["error"],
            "La entrega ya tiene 10 adjuntos: borrá alguno para subir otro."
        );
    }
    let big = vec![b'a'; crate::files::MAX_FILE_SIZE + 1];
    let (status, body) = app.upload_to(&student, &uri, "grande.pdf", &big).await;
    assert!(
        [StatusCode::BAD_REQUEST, StatusCode::PAYLOAD_TOO_LARGE].contains(&status),
        "{status}: {body}"
    );
    assert_eq!(app.stored_count(), 10);
}

#[tokio::test]
async fn removed_members_and_missing_submissions_are_refused() {
    let app = TestApp::new().await;
    let (teacher, _, id) = app.submission_with_files().await;
    let partner = app
        .member(&teacher, &id, "companero@quantify.local", "accepted")
        .await;
    let uri = format!("/submissions/{id}/files");
    let (_, file) = app.upload_to(&partner, &uri, "informe.pdf", b"x").await;
    let fid = file["id"].as_str().unwrap().to_string();
    sqlx::query("DELETE FROM report_members WHERE user_id = (SELECT id FROM users WHERE email = 'companero@quantify.local')")
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(
        app.upload_to(&partner, &uri, "otro.pdf", b"y").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.delete(&format!("{uri}/{fid}"), &partner).await.0,
        StatusCode::FORBIDDEN
    );
    assert!(app.stored(&fid).exists());
    assert_eq!(app.stored_count(), 1);

    let admin = app.login(ADMIN).await;
    let (status, body) = app.get("/submissions/no-existe/files", Some(&admin)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "entrega no encontrada");
}

#[tokio::test]
async fn concurrent_uploads_never_pass_the_limit() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}/files");
    for n in 0..crate::submissions::MAX_SUBMISSION_FILES - 1 {
        app.upload_to(&student, &uri, &format!("a{n}.pdf"), b"x")
            .await;
    }
    let (first, second) = tokio::join!(
        app.upload_to(&student, &uri, "b.pdf", b"x"),
        app.upload_to(&student, &uri, "c.pdf", b"x"),
    );
    let mut statuses = [first.0, second.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::BAD_REQUEST]);
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM files")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 10);
    assert_eq!(app.stored_count(), 10);
}

#[tokio::test]
async fn a_submission_reviewed_before_the_delete_keeps_its_row_and_files() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}/files");
    let (_, file) = app.upload_to(&student, &uri, "informe.pdf", b"x").await;
    let fid = file["id"].as_str().unwrap().to_string();
    sqlx::query("UPDATE submissions SET status = 'aprobada' WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let err = db::delete_submission(&app.pool, app._dir.path(), &id, None, None)
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "No podés cancelar una entrega que ya fue corregida."
    );
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions WHERE id = ?1")
        .bind(&id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    assert!(app.stored(&fid).exists());
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM files")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn a_submission_reviewed_before_the_edit_keeps_its_measurements() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let (_, before) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    let input: Vec<crate::computation::MeasurementInput> =
        serde_json::from_value(measurements_input(&before["measurements"])).unwrap();
    sqlx::query("UPDATE submissions SET status = 'aprobada' WHERE id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let err = crate::computation::update_form_submission(&app.pool, &id, &input, None, None, false)
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "No podés modificar una entrega que ya fue corregida."
    );
    let (_, after) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(after["measurements"], before["measurements"]);
}

#[tokio::test]
async fn csv_submissions_cannot_be_edited_or_cancelled() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    sqlx::query("UPDATE submissions SET entry_mode = 'csv'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app.delete(&format!("/submissions/{id}"), &student).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "Las entregas por CSV no se pueden cancelar.");
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body["error"],
        "Las entregas por CSV no se pueden modificar."
    );
}

#[tokio::test]
async fn cancelling_with_other_attachments_than_the_ones_shown_is_a_conflict() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let (_, file) = app
        .upload_to(
            &student,
            &format!("/submissions/{id}/files"),
            "informe.pdf",
            b"x",
        )
        .await;
    let fid = file["id"].as_str().unwrap().to_string();
    let uri = format!("/submissions/{id}");
    for stale in ["", "otro-id", &format!("{fid},otro-id")] {
        let (status, body) = app
            .delete(&format!("{uri}?attachments={stale}"), &student)
            .await;
        assert_eq!(status, StatusCode::CONFLICT, "{stale}: {body}");
        assert_eq!(
            body["error"],
            "Cambiaron los adjuntos de la entrega; volvé a intentarlo."
        );
    }
    assert!(app.stored(&fid).exists());
    assert_eq!(app.get(&uri, Some(&student)).await.0, StatusCode::OK);
    let (status, body) = app
        .delete(&format!("{uri}?attachments={fid}"), &student)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!app.stored(&fid).exists());
}

#[tokio::test]
async fn editing_a_submission_that_vanished_is_not_found() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let (_, before) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    let input: Vec<crate::computation::MeasurementInput> =
        serde_json::from_value(measurements_input(&before["measurements"])).unwrap();
    db::delete_submission(&app.pool, app._dir.path(), &id, None, None)
        .await
        .unwrap();
    let err = crate::computation::update_form_submission(&app.pool, &id, &input, None, None, false)
        .await
        .unwrap_err();
    assert_eq!(
        submissions::submission_write_error(err).status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn cancelling_a_submission_deletes_its_files() {
    let app = TestApp::new().await;
    let (_, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}/files");
    let (_, file) = app.upload_to(&student, &uri, "informe.pdf", b"x").await;
    let fid = file["id"].as_str().unwrap().to_string();
    assert!(app.stored(&fid).exists());
    let (status, body) = app.delete(&format!("/submissions/{id}"), &student).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!app.stored(&fid).exists());
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM files")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn a_student_without_the_course_or_practice_cannot_cancel() {
    let lose = [
        "UPDATE course_practices SET enabled = 0 WHERE practice_id = 'p1-partes'",
        "DELETE FROM course_members WHERE user_id = (SELECT id FROM users WHERE email = 'estudiante@quantify.local')",
        "UPDATE practices SET status = 'archivada' WHERE id = 'p1-partes'",
    ];
    for sql in lose {
        let app = TestApp::new().await;
        let (teacher, student, id) = app.submission_with_files().await;
        let uri = format!("/submissions/{id}");
        let (_, file) = app
            .upload_to(&student, &format!("{uri}/files"), "informe.pdf", b"x")
            .await;
        let fid = file["id"].as_str().unwrap();
        let (_, before) = app.get(&uri, Some(&teacher)).await;
        assert!(!before["measurements"].as_array().unwrap().is_empty());
        let changed = sqlx::query(sql).execute(&app.pool).await.unwrap();
        assert!(changed.rows_affected() > 0, "{sql}");

        let (status, body) = app.delete(&uri, &student).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{sql}: {body}");
        assert_eq!(
            body["error"],
            "No podés cancelar esta entrega porque ya no tenés disponible el curso o la práctica, y perderías de vista tus datos. Consultá con tu docente."
        );
        let (status, after) = app.get(&uri, Some(&teacher)).await;
        assert_eq!(status, StatusCode::OK, "{sql}");
        assert_eq!(after["measurements"], before["measurements"], "{sql}");
        let (_, files) = app.get(&format!("{uri}/files"), Some(&teacher)).await;
        assert_eq!(files[0]["id"], fid, "{sql}");
        assert!(app.stored(fid).exists(), "{sql}");

        if sql.contains("enabled") {
            let course = before["course_id"].as_str().unwrap();
            let (status, body) = app
                .post(
                    &format!("/academic/courses/{course}/practices"),
                    &teacher,
                    json!({ "practice_id": "p1-partes" }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = app.delete(&uri, &student).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    }
}

#[tokio::test]
async fn a_student_out_of_the_group_but_still_enrolled_can_cancel() {
    let app = TestApp::new().await;
    let (teacher, student, id) = app.submission_with_files().await;
    let uri = format!("/submissions/{id}");
    let (_, detail) = app.get(&uri, Some(&student)).await;
    let user = app.user_id(&teacher, STUDENT.0).await;
    let (status, body) = app
        .post(
            &format!(
                "/academic/groups/{}/members/remove",
                detail["group_id"].as_str().unwrap()
            ),
            &teacher,
            json!({ "user_id": user }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = app.delete(&uri, &student).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn course_staff_can_delete_a_submission_of_a_disabled_practice() {
    let app = TestApp::new().await;
    let (teacher, _, id) = app.submission_with_files().await;
    sqlx::query("UPDATE course_practices SET enabled = 0 WHERE practice_id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, body) = app.delete(&format!("/submissions/{id}"), &teacher).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

const OTHER_GROUP_REPORTED: &str = "No podés cancelar esta entrega: ahora estás en otro grupo y tu subgrupo ya tiene un informe de esta práctica, así que no podrías volver a entregar. Consultá con tu docente.";
const OTHER_GROUP_LATE: &str = "No podés cancelar esta entrega: ahora estás en otro grupo y el plazo para entregar esta práctica ya venció, así que no podrías volver a entregar. Consultá con tu docente.";
const NEW_SUBGROUP_REPORTED: &str = "No podés cancelar esta entrega: tu subgrupo cambió y el nuevo ya tiene un informe de esta práctica, así que no podrías volver a entregar. Consultá con tu docente.";
const MATE: &str = "socio@quantify.local";
const MATE_OTHER_GROUP_REPORTED: &str = "No podés cancelar esta entrega: socio@quantify.local está ahora en otro grupo y su subgrupo ya tiene un informe de esta práctica, así que no podría volver a entregar. Consultá con tu docente.";
const MATE_OTHER_GROUP_LATE: &str = "No podés cancelar esta entrega: socio@quantify.local está ahora en otro grupo y el plazo para entregar esta práctica ya venció, así que no podría volver a entregar. Consultá con tu docente.";
const MATE_NEW_SUBGROUP_REPORTED: &str = "No podés cancelar esta entrega: socio@quantify.local cambió de subgrupo y el nuevo ya tiene un informe de esta práctica, así que no podría volver a entregar. Consultá con tu docente.";

struct Moved {
    app: TestApp,
    teacher: Session,
    student: Session,
    student_id: String,
    course_id: String,
    old_group: String,
    uri: String,
    file: String,
}

impl Moved {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let (teacher, student, id) = app.submission_with_files().await;
        let uri = format!("/submissions/{id}");
        let (_, file) = app
            .upload_to(&student, &format!("{uri}/files"), "informe.pdf", b"x")
            .await;
        let (_, detail) = app.get(&uri, Some(&student)).await;
        let text = |value: &Value| value.as_str().unwrap().to_string();
        let student_id = app.user_id(&teacher, STUDENT.0).await;
        Self {
            student_id,
            course_id: text(&detail["course_id"]),
            old_group: text(&detail["group_id"]),
            file: text(&file["id"]),
            app,
            teacher,
            student,
            uri,
        }
    }

    async fn post(&self, uri: &str, session: &Session, body: Value) -> Value {
        let (status, answer) = self.app.post(uri, session, body).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {answer}");
        answer
    }

    async fn new_mate(&self) -> String {
        let id = self.app.new_student(&self.teacher, MATE).await;
        self.app
            .enroll(&self.teacher, &self.course_id, &self.old_group, &id)
            .await;
        id
    }

    async fn add_member(&self, user_id: &str, force_accept: bool) {
        self.post(
            &format!("{}/members", self.uri),
            &self.teacher,
            json!({ "user_id": user_id, "force_accept": force_accept }),
        )
        .await;
    }

    async fn with_moving_mate() -> Self {
        let mut moved = Self::new().await;
        let mate = moved.new_mate().await;
        moved.add_member(&mate, true).await;
        moved.student_id = mate;
        moved
    }

    async fn join(&self, name: &str) -> String {
        let group = self
            .post(
                &format!("/academic/courses/{}/groups", self.course_id),
                &self.teacher,
                json!({ "name": name, "subgroup_count": 4 }),
            )
            .await;
        let id = group["id"].as_str().unwrap().to_string();
        self.post(
            &format!("/academic/groups/{id}/members"),
            &self.teacher,
            json!({ "user_id": self.student_id }),
        )
        .await;
        id
    }

    async fn leave_old_group(&self) {
        self.post(
            &format!("/academic/groups/{}/members/remove", self.old_group),
            &self.teacher,
            json!({ "user_id": self.student_id }),
        )
        .await;
    }

    async fn pick_first_subgroup(&self, group_id: &str) {
        self.post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &self.student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    }

    async fn assign_first_subgroup(&self, group_id: &str, practice_id: Value) {
        self.assign_subgroup(group_id, practice_id, json!(1)).await;
    }

    async fn usual_subgroup(&self, number: Value) {
        self.assign_subgroup(&self.old_group, Value::Null, number)
            .await;
    }

    async fn assign_subgroup(&self, group_id: &str, practice_id: Value, number: Value) {
        self.post(
            &format!("/academic/groups/{group_id}/subgroups"),
            &self.teacher,
            json!({
                "practice_id": practice_id,
                "assignments": [{ "user_id": self.student_id, "subgroup_number": number }],
            }),
        )
        .await;
    }

    async fn due(&self, group_id: &str, days_from_today: i64) {
        let due =
            crate::courses::today_uy(chrono::Utc::now()) + chrono::Duration::days(days_from_today);
        self.post(
            &format!("/academic/groups/{group_id}/practices/p1-partes/dates"),
            &self.teacher,
            json!({ "due_date": due.to_string() }),
        )
        .await;
    }

    async fn report_by_someone_else(&self, group_id: &str) {
        self.report_in_subgroup(group_id, 1).await;
    }

    async fn report_in_subgroup(&self, group_id: &str, number: i64) {
        let email = "otro@quantify.local";
        let other = self.app.new_student(&self.teacher, email).await;
        self.app
            .enroll(&self.teacher, &self.course_id, group_id, &other)
            .await;
        let session = self.app.login((email, "clave-segura")).await;
        let (status, body) = self
            .app
            .form_submission(&session, &self.course_id, group_id, number)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn exec(&self, sql: &'static str, binds: &[&str]) {
        let mut query = sqlx::query(sql);
        for bind in binds {
            query = query.bind(bind.to_string());
        }
        let done = query.execute(&self.app.pool).await.unwrap();
        assert!(done.rows_affected() > 0, "{sql}");
    }

    async fn refused(&self, message: &str) {
        let (_, before) = self.app.get(&self.uri, Some(&self.teacher)).await;
        assert!(!before["measurements"].as_array().unwrap().is_empty());
        let (status, body) = self.app.delete(&self.uri, &self.student).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], message);
        let (status, after) = self.app.get(&self.uri, Some(&self.teacher)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(after["measurements"], before["measurements"]);
        assert_eq!(after["members"], before["members"]);
        let (_, files) = self
            .app
            .get(&format!("{}/files", self.uri), Some(&self.teacher))
            .await;
        assert_eq!(files[0]["id"], self.file.as_str());
        assert!(self.app.stored(&self.file).exists());
    }

    async fn cancelled_by(&self, session: &Session) {
        let (status, body) = self.app.delete(&self.uri, session).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test]
async fn a_moved_student_can_cancel_if_they_picked_a_subgroup_that_already_has_a_report() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.pick_first_subgroup(&group).await;
    moved.leave_old_group().await;
    moved.report_by_someone_else(&group).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_moved_student_cannot_cancel_if_their_usual_subgroup_already_has_a_report() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.leave_old_group().await;
    moved.report_by_someone_else(&group).await;
    moved.assign_first_subgroup(&group, Value::Null).await;
    moved.refused(OTHER_GROUP_REPORTED).await;
}

#[tokio::test]
async fn a_moved_student_cannot_cancel_a_pick_that_their_usual_subgroup_locks() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.pick_first_subgroup(&group).await;
    moved.leave_old_group().await;
    moved.report_by_someone_else(&group).await;
    moved
        .exec(
            "UPDATE group_members SET subgroup_number = 2 WHERE group_id = ?1 AND user_id = ?2",
            &[&group, &moved.student_id],
        )
        .await;
    moved.refused(OTHER_GROUP_REPORTED).await;
}

#[tokio::test]
async fn a_moved_student_cannot_cancel_if_the_subgroup_the_teacher_assigned_has_a_report() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.leave_old_group().await;
    moved.report_by_someone_else(&group).await;
    moved
        .assign_first_subgroup(&group, json!("p1-partes"))
        .await;
    moved.refused(OTHER_GROUP_REPORTED).await;
    moved
        .exec(
            "DELETE FROM practice_subgroup_assignments WHERE group_id = ?1 AND user_id = ?2",
            &[&group, &moved.student_id],
        )
        .await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_moved_student_cannot_cancel_if_the_new_group_is_past_due() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.leave_old_group().await;
    moved.due(&group, -1).await;
    moved.refused(OTHER_GROUP_LATE).await;
    moved.due(&group, 0).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn cancelling_looks_at_the_default_group_before_the_first_one() {
    let moved = Moved::new().await;
    let first = moved.join("Grupo 2").await;
    let default = moved.join("Grupo 3").await;
    moved.leave_old_group().await;
    moved.due(&first, -1).await;
    moved.refused(OTHER_GROUP_LATE).await;
    moved
        .exec(
            "UPDATE users SET default_group_id = ?1 WHERE id = ?2",
            &[&default, &moved.student_id],
        )
        .await;
    moved.due(&first, 0).await;
    moved.due(&default, -1).await;
    moved.refused(OTHER_GROUP_LATE).await;
    moved.due(&first, -1).await;
    moved.due(&default, 0).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_still_in_the_submission_group_cancels_even_if_another_group_is_past_due() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 0").await;
    moved.due(&group, -1).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_without_any_group_can_cancel() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.due(&group, -1).await;
    moved
        .exec(
            "DELETE FROM group_members WHERE user_id = ?1",
            &[&moved.student_id],
        )
        .await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn staff_cancel_even_if_their_own_group_has_a_report() {
    let moved = Moved::new().await;
    let group = moved.join("Grupo 2").await;
    moved.report_by_someone_else(&group).await;
    moved
        .exec(
            "INSERT INTO group_members (group_id, user_id, subgroup_number, created_at) SELECT ?1, id, 1, '2026-01-01T00:00:00Z' FROM users WHERE email = ?2",
            &[&group, TEACHER.0],
        )
        .await;
    moved.cancelled_by(&moved.teacher).await;
}

#[tokio::test]
async fn a_student_cannot_cancel_if_their_new_subgroup_in_the_same_group_has_a_report() {
    let moved = Moved::new().await;
    moved.usual_subgroup(json!(1)).await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.usual_subgroup(json!(2)).await;
    moved.refused(NEW_SUBGROUP_REPORTED).await;
    moved.cancelled_by(&moved.teacher).await;
}

#[tokio::test]
async fn a_student_can_cancel_if_their_new_subgroup_in_the_same_group_has_no_report() {
    let moved = Moved::new().await;
    moved.usual_subgroup(json!(1)).await;
    moved.report_in_subgroup(&moved.old_group, 3).await;
    moved.usual_subgroup(json!(2)).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_who_picked_their_subgroup_can_cancel_even_if_others_have_reports() {
    let moved = Moved::new().await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_with_the_same_usual_subgroup_can_cancel() {
    let moved = Moved::new().await;
    moved.usual_subgroup(json!(1)).await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_whose_usual_subgroup_was_cleared_can_cancel() {
    let moved = Moved::new().await;
    moved.usual_subgroup(json!(1)).await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.usual_subgroup(Value::Null).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_student_cannot_cancel_if_a_teammates_new_subgroup_has_a_report() {
    let moved = Moved::with_moving_mate().await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.usual_subgroup(json!(2)).await;
    moved.refused(MATE_NEW_SUBGROUP_REPORTED).await;
    moved.cancelled_by(&moved.teacher).await;
}

#[tokio::test]
async fn a_student_cannot_cancel_if_a_teammates_subgroup_in_another_group_has_a_report() {
    let moved = Moved::with_moving_mate().await;
    let group = moved.join("Grupo 2").await;
    moved.leave_old_group().await;
    moved.report_by_someone_else(&group).await;
    moved.assign_first_subgroup(&group, Value::Null).await;
    moved.refused(MATE_OTHER_GROUP_REPORTED).await;
}

#[tokio::test]
async fn a_student_cannot_cancel_if_a_teammates_new_group_is_past_due() {
    let moved = Moved::with_moving_mate().await;
    let group = moved.join("Grupo 2").await;
    moved.leave_old_group().await;
    moved.due(&group, -1).await;
    moved.refused(MATE_OTHER_GROUP_LATE).await;
}

#[tokio::test]
async fn the_reason_of_who_cancels_goes_before_the_teammates() {
    let mut moved = Moved::with_moving_mate().await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.usual_subgroup(json!(2)).await;
    moved.refused(MATE_NEW_SUBGROUP_REPORTED).await;
    moved.student_id = moved.app.user_id(&moved.teacher, STUDENT.0).await;
    moved.usual_subgroup(json!(1)).await;
    moved.usual_subgroup(json!(2)).await;
    moved.refused(NEW_SUBGROUP_REPORTED).await;
}

#[tokio::test]
async fn a_student_can_cancel_if_a_teammates_new_subgroup_has_no_report() {
    let moved = Moved::with_moving_mate().await;
    moved.report_in_subgroup(&moved.old_group, 3).await;
    moved.usual_subgroup(json!(2)).await;
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_pending_invitee_does_not_stop_the_cancel() {
    let mut moved = Moved::new().await;
    moved.report_in_subgroup(&moved.old_group, 2).await;
    moved.student_id = moved.new_mate().await;
    moved.usual_subgroup(json!(2)).await;
    moved.add_member(&moved.student_id, false).await;
    let (_, detail) = moved.app.get(&moved.uri, Some(&moved.teacher)).await;
    assert!(detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["user_id"] == json!(moved.student_id) && m["status"] == "pending"));
    moved.cancelled_by(&moved.student).await;
}

#[tokio::test]
async fn a_file_row_needs_its_practice_to_exist() {
    let app = TestApp::new().await;
    let file = |owner: &str| crate::files::StoredFile {
        id: uuid::Uuid::new_v4().to_string(),
        owner_kind: "practice".into(),
        owner_id: owner.into(),
        original_name: "guia.pdf".into(),
        ext: "pdf".into(),
        size: 1,
        created_at: chrono::Utc::now(),
    };
    let (admin,): (String,) = sqlx::query_as("SELECT id FROM users WHERE role = 'admin'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert!(!crate::files::insert(&app.pool, &file("no-existe"), &admin)
        .await
        .unwrap());
    assert!(crate::files::insert(&app.pool, &file("p1-partes"), &admin)
        .await
        .unwrap());
}

#[tokio::test]
async fn duplicating_a_practice_copies_its_files() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    let (_, kept) = app.upload(&teacher, "p1-partes", "guia.pdf", b"guia").await;
    let (_, lost) = app.upload(&teacher, "p1-partes", "perdida.pdf", b"x").await;
    std::fs::remove_file(app.stored(lost["id"].as_str().unwrap())).unwrap();
    let (status, copy) = app
        .post(
            "/practices/p1-partes/duplicate",
            &teacher,
            json!({ "name": "Copia con guía" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let copy = copy["id"].as_str().unwrap();
    let (status, listed) = app
        .get(&format!("/practices/{copy}/files"), Some(&teacher))
        .await;
    assert_eq!(status, StatusCode::OK);
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["original_name"], "guia.pdf");
    let copied = listed[0]["id"].as_str().unwrap();
    assert_ne!(copied, kept["id"].as_str().unwrap());
    let (status, _, body) = app.download(&teacher, copied).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"guia");
    let (_, original) = app.get("/practices/p1-partes/files", Some(&teacher)).await;
    assert_eq!(original.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_failed_file_copy_still_returns_the_duplicate() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    app.upload(&teacher, "p1-partes", "guia.pdf", b"guia").await;
    sqlx::query(
        "CREATE TRIGGER no_files BEFORE INSERT ON files BEGIN SELECT RAISE(ABORT, 'sin espacio'); END",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, copy) = app
        .post("/practices/p1-partes/duplicate", &teacher, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let (status, listed) = app
        .get(
            &format!("/practices/{}/files", copy["id"].as_str().unwrap()),
            Some(&teacher),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed, json!([]));
    assert_eq!(app.stored_count(), 1);
}

#[tokio::test]
async fn a_failed_copy_does_not_stop_the_other_files() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    app.upload(&teacher, "p1-partes", "a-mala.pdf", b"mala")
        .await;
    app.upload(&teacher, "p1-partes", "b-buena.pdf", b"buena")
        .await;
    sqlx::query(
        "CREATE TRIGGER no_mala BEFORE INSERT ON files WHEN NEW.original_name = 'a-mala.pdf' \
         BEGIN SELECT RAISE(ABORT, 'sin espacio'); END",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, copy) = app
        .post("/practices/p1-partes/duplicate", &teacher, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let (_, listed) = app
        .get(
            &format!("/practices/{}/files", copy["id"].as_str().unwrap()),
            Some(&teacher),
        )
        .await;
    let listed = listed.as_array().unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0]["original_name"], "b-buena.pdf");
    assert_eq!(app.stored_count(), 3);
}

#[tokio::test]
async fn practice_files_need_a_file_name_and_an_existing_practice() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    app.course_with_student(&teacher).await;
    for name in ["", "dir/"] {
        let (status, body) = app.upload(&teacher, "p1-partes", name, b"x").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], "falta el archivo");
    }
    let (status, _) = app.get("/practices/no-existe/files", Some(&admin)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn grade_points_below_a_hundredth_are_rejected() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (status, answer) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "otro", "name": "Mínima", "equal_items": true, "total_points": 0.009 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "con items iguales el total tiene que ser al menos 0,01"
    );
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "otro", "name": "Mínima", "equal_items": false }),
        )
        .await;
    let item = |max: f64, weight: f64| json!({ "category_id": category["id"], "name": "Única", "max_points": max, "weight_points": weight });
    for (body, message) in [
        (
            item(0.009, 1.0),
            "el item necesita nombre y una escala de al menos 0,01",
        ),
        (
            item(10.0, 0.009),
            "el aporte del item tiene que ser al menos 0,01",
        ),
    ] {
        let (status, answer) = app.post("/grades/components", &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"], message);
    }
    let (status, created) = app
        .post("/grades/components", &teacher, item(0.01, 0.01))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let (status, _) = app
        .put(
            &format!("/grades/components/{}", created["id"].as_str().unwrap()),
            &teacher,
            json!({ "name": "Única", "max_points": 10.0, "weight_points": 0.001 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_tiny_score_keeps_a_positive_percentage() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "otro", "name": "Mínima", "equal_items": false }),
        )
        .await;
    let (_, item) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "Única", "max_points": 10.0, "weight_points": 0.01 }),
        )
        .await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, _) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": item["id"], "student_id": student_id, "raw_points": 0.0000001 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let book = app.gradebook(&teacher, &course_id).await;
    let summary = &book["students"][0];
    let category_pct = summary["totals_by_category"][0]["pct"].as_f64().unwrap();
    let total_pct = summary["total_pct"].as_f64().unwrap();
    assert!(category_pct > 0.0, "{summary}");
    assert_eq!(total_pct, category_pct, "{summary}");
}

#[tokio::test]
async fn grade_writes_return_effective_values_and_keep_comments() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "pregunta", "name": "Preguntas", "equal_items": true, "total_points": 30.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(category["total_points"], 30.0, "{category}");
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["categories"][0]["total_points"], 30.0, "{book}");
    assert_eq!(
        book["students"][0]["totals_by_category"][0]["possible"],
        0.0
    );
    assert_eq!(
        book["students"][0]["totals_by_category"][0]["pct"],
        Value::Null
    );
    assert_eq!(category["items"], json!([]));
    let category_id = category["id"].as_str().unwrap().to_string();
    let item = json!({ "category_id": category_id, "name": "P", "max_points": 10.0 });
    let (_, first) = app.post("/grades/components", &teacher, item.clone()).await;
    assert_eq!(first["weight_points"], 30.0, "{first}");
    let (_, second) = app.post("/grades/components", &teacher, item).await;
    assert_eq!(second["weight_points"], 15.0, "{second}");
    let (status, updated) = app
        .put(
            &format!("/grades/components/{}", second["id"].as_str().unwrap()),
            &teacher,
            json!({ "name": "P2", "max_points": 5.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["weight_points"], 15.0, "{updated}");
    let (_, updated) = app
        .put(
            &format!("/grades/categories/{category_id}"),
            &teacher,
            json!({ "kind": "pregunta", "name": "Preguntas", "equal_items": true, "total_points": 20.0 }),
        )
        .await;
    assert_eq!(updated["total_points"], 20.0, "{updated}");
    assert_eq!(updated["items"][0]["weight_points"], 10.0);
    assert_eq!(updated["items"][1]["weight_points"], 10.0);
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(
        book["categories"][0]["total_points"],
        updated["total_points"]
    );
    assert_eq!(book["categories"][0]["items"], updated["items"]);

    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let score = json!({ "component_id": first["id"], "student_id": student_id, "raw_points": 7.0 });
    let with_comment = |comment: Value| {
        let mut body = score.clone();
        body["comment"] = comment;
        body
    };
    for (body, expected) in [
        (with_comment(json!("muy bien")), json!("muy bien")),
        (score.clone(), json!("muy bien")),
        (with_comment(Value::Null), Value::Null),
    ] {
        let (status, _) = app.post("/grades/scores", &teacher, body).await;
        assert_eq!(status, StatusCode::OK);
        let book = app.gradebook(&teacher, &course_id).await;
        assert_eq!(
            book["students"][0]["scores"][0]["comment"], expected,
            "{book}"
        );
    }
}

#[tokio::test]
async fn equal_item_shares_below_a_hundredth_are_rejected() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let category = |equal: bool, total: f64| json!({ "course_id": course_id, "kind": "pregunta", "name": "Preguntas", "equal_items": equal, "total_points": total });
    let (_, equal) = app
        .post("/grades/categories", &teacher, category(true, 0.02))
        .await;
    let equal_id = equal["id"].as_str().unwrap().to_string();
    let item = |category_id: &str| json!({ "category_id": category_id, "name": "P", "max_points": 10.0, "weight_points": 1.0 });
    for _ in 0..2 {
        let (status, _) = app
            .post("/grades/components", &teacher, item(&equal_id))
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let message = "con items iguales cada item aportaria menos de 0,01";
    let (status, answer) = app
        .post("/grades/components", &teacher, item(&equal_id))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], message);
    let mut fields = category(true, 0.01);
    fields.as_object_mut().unwrap().remove("course_id");
    let (status, answer) = app
        .put(
            &format!("/grades/categories/{equal_id}"),
            &teacher,
            fields.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], message);

    let (_, unequal) = app
        .post("/grades/categories", &teacher, category(false, 0.0))
        .await;
    let unequal_id = unequal["id"].as_str().unwrap().to_string();
    for _ in 0..2 {
        let (status, _) = app
            .post("/grades/components", &teacher, item(&unequal_id))
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, answer) = app
        .put(
            &format!("/grades/categories/{unequal_id}"),
            &teacher,
            fields,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], message);
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["categories"][1]["equal_items"], false, "{book}");
}

#[tokio::test]
async fn a_share_of_exactly_a_hundredth_survives_rounding() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "pregunta", "name": "Preguntas", "equal_items": true, "total_points": 0.29 }),
        )
        .await;
    let category_id = category["id"].as_str().unwrap().to_string();
    for _ in 0..29 {
        let (status, answer) = app
            .post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category_id, "name": "P", "max_points": 10.0 }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    let (status, updated) = app
        .put(
            &format!("/grades/categories/{category_id}"),
            &teacher,
            json!({ "kind": "pregunta", "name": "Preguntas", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let item = &updated["items"][0];
    let (status, answer) = app
        .put(
            &format!("/grades/components/{}", item["id"].as_str().unwrap()),
            &teacher,
            json!({ "name": "P", "max_points": 10.0, "weight_points": item["weight_points"] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn staff_set_due_dates_and_late_students_cannot_submit() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student = app.login(STUDENT).await;
    let dates_uri = format!("/academic/groups/{group_id}/practice-dates");
    let set_uri = format!("/academic/groups/{group_id}/practices/p1-partes/dates");
    let week_uri = format!("/academic/courses/{course_id}/practices/p1-partes/week");
    let dates = |uri: String| {
        let app = &app;
        let teacher = &teacher;
        async move {
            let (status, list) = app.get(&uri, Some(teacher)).await;
            assert_eq!(status, StatusCode::OK, "{list}");
            list.as_array()
                .unwrap()
                .iter()
                .find(|d| d["practice_id"] == "p1-partes")
                .unwrap()
                .clone()
        }
    };

    let none = dates(dates_uri.clone()).await;
    assert!(none["session_date"].is_null() && none["due_date"].is_null());
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    let edit = json!({ "measurements": measurements_input(&created["measurements"]) });

    sqlx::query("UPDATE lab_groups SET weekday = 3 WHERE id = ?1")
        .bind(&group_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, other) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo Lunes", "weekday": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    let other_uri = format!(
        "/academic/groups/{}/practice-dates",
        other["id"].as_str().unwrap()
    );
    let (status, _) = app
        .post(&week_uri, &teacher, json!({ "week": "2026-03-04" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let computed = dates(dates_uri.clone()).await;
    assert_eq!(computed["session_date"], "2026-03-04");
    assert_eq!(computed["due_date"], "2026-03-11");
    assert_eq!(computed["session_overridden"], false);
    let (_, context) = app.get("/academic/context", Some(&student)).await;
    let group = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["groups"].as_array().unwrap())
        .find(|g| g["id"] == group_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(group["due_dates"]["p1-partes"], "2026-03-11");
    let course = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == course_id.as_str())
        .unwrap();
    assert_eq!(course["practice_weeks"]["p1-partes"], "2026-03-02");
    let set_status = |status: &'static str| {
        let pool = app.pool.clone();
        async move {
            sqlx::query("UPDATE practices SET status = ?1 WHERE id = 'p1-partes'")
                .bind(status)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    set_status("archivada").await;
    let due_dates_seen = |session| {
        let app = &app;
        let group_id = group_id.clone();
        async move {
            let (_, context) = app.get("/academic/context", Some(session)).await;
            context["courses"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|c| c["groups"].as_array().unwrap())
                .find(|g| g["id"] == group_id.as_str())
                .unwrap()["due_dates"]
                .clone()
        }
    };
    assert!(due_dates_seen(&student).await.get("p1-partes").is_none());
    assert_eq!(due_dates_seen(&teacher).await["p1-partes"], "2026-03-11");
    set_status("publicada").await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/members"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let late = "El plazo de entrega de esta práctica venció el 11/03/2026.";
    let (status, error) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late);
    let (status, error) = app.submit_form(&student, &course_id, &group_id, 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late);
    let (status, edited) = app
        .post(&format!("/submissions/{id}/edit"), &teacher, edit.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");

    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "session_date": "2026-03-06" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let moved = dates(dates_uri.clone()).await;
    assert_eq!(moved["session_date"], "2026-03-06");
    assert_eq!(moved["due_date"], "2026-03-13");
    assert_eq!(moved["session_overridden"], true);
    assert_eq!(moved["due_overridden"], false);

    let (status, _) = app
        .post(&week_uri, &teacher, json!({ "week": "2026-03-20" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let kept = dates(dates_uri.clone()).await;
    assert_eq!(kept["session_date"], "2026-03-06");
    assert_eq!(kept["due_date"], "2026-03-13");
    let recomputed = dates(other_uri.clone()).await;
    assert_eq!(recomputed["session_date"], "2026-03-16");
    assert_eq!(recomputed["due_date"], "2026-03-23");

    let today = db::today_uy(chrono::Utc::now());
    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "due_date": today.to_string() }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let wins = dates(dates_uri.clone()).await;
    assert_eq!(wins["session_date"], "2026-03-06");
    assert_eq!(wins["due_date"], today.to_string());
    let (status, edited) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let files_uri = format!("/submissions/{id}/files");
    let (status, file) = app
        .upload_to(&student, &files_uri, "informe.pdf", b"%PDF a tiempo")
        .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let file_id = file["id"].as_str().unwrap().to_string();
    let (_, on_time) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(on_time["can_edit"], true, "{on_time}");
    assert!(on_time["late"].is_null(), "{on_time}");
    let until: chrono::DateTime<chrono::Utc> =
        serde_json::from_value(on_time["editable_until"].clone()).unwrap();
    assert!(until <= db::due_deadline(today), "{on_time}");
    let yesterday = today.pred_opt().unwrap();
    let (status, _) = app
        .post(
            &set_uri,
            &teacher,
            json!({ "due_date": yesterday.to_string() }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, error) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(
        error["error"],
        format!(
            "El plazo de entrega de esta práctica venció el {}.",
            yesterday.format("%d/%m/%Y")
        )
    );
    let late_message = error["error"].clone();
    let toggle_practice = |enabled: bool| {
        let pool = app.pool.clone();
        let course_id = course_id.clone();
        async move {
            sqlx::query(
                "UPDATE course_practices SET enabled = ?2 \
                 WHERE course_id = ?1 AND practice_id = 'p1-partes'",
            )
            .bind(course_id)
            .bind(enabled)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    toggle_practice(false).await;
    let (status, error) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let disabled_row = dates(dates_uri.clone()).await;
    assert_eq!(disabled_row["enabled"], false, "{disabled_row}");
    let (status, body) = app
        .post(&set_uri, &teacher, json!({ "due_date": today.to_string() }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, edited) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (status, body) = app
        .post(
            &set_uri,
            &teacher,
            json!({ "due_date": yesterday.to_string() }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = app
        .post(&week_uri, &teacher, json!({ "week": "2026-03-16" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    toggle_practice(true).await;
    let (_, late_detail) = app.get(&format!("/submissions/{id}"), Some(&student)).await;
    assert_eq!(late_detail["can_edit"], false, "{late_detail}");
    assert_eq!(late_detail["can_attach"], false, "{late_detail}");
    assert_eq!(late_detail["late"], late_message, "{late_detail}");
    let (status, invited) = app
        .get(
            &format!(
                "/submissions/existing?practice_id=p1-partes&group_id={group_id}&subgroup_number=1"
            ),
            Some(&partner),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{invited}");
    assert_eq!(invited["can_accept"], false, "{invited}");
    assert_eq!(invited["late"], late_message, "{invited}");
    let (status, fresh) = app
        .get(
            &format!("/submissions/existing?practice_id=p1-partes&group_id={group_id}"),
            Some(&student),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{fresh}");
    assert!(fresh["submission_id"].is_null(), "{fresh}");
    assert_eq!(fresh["late"], late_message, "{fresh}");
    assert_eq!(fresh["due_date"], yesterday.to_string(), "{fresh}");
    let (status, pending) = app.get("/submissions/invitations", Some(&partner)).await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    let pending = pending
        .as_array()
        .unwrap()
        .iter()
        .find(|inv| inv["submission_id"] == id.as_str())
        .unwrap_or_else(|| panic!("{pending}"))
        .clone();
    assert_eq!(pending["late"], late_message, "{pending}");
    let (status, error) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let (status, existing) = app
        .get(
            &format!(
                "/submissions/existing?practice_id=p1-partes&group_id={group_id}&subgroup_number=1"
            ),
            Some(&student),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{existing}");
    assert!(existing.to_string().contains(&id), "{existing}");
    let (status, error) = app
        .post(&format!("/submissions/{id}/accept"), &partner, json!({}))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let (status, error) = app.delete(&format!("/submissions/{id}"), &student).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let measurements: Vec<crate::computation::MeasurementInput> =
        serde_json::from_value(edit["measurements"].clone()).unwrap();
    let late =
        crate::computation::update_form_submission(&app.pool, &id, &measurements, None, None, true)
            .await
            .unwrap_err();
    assert_eq!(late.to_string(), late_message.as_str().unwrap());
    let results_uri = format!("/submissions/{id}/student-results");
    let (status, error) = app
        .post(&results_uri, &student, json!({ "results": [] }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let (status, body) = app
        .post(&results_uri, &teacher, json!({ "results": [] }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, error) = app
        .upload_to(&student, &files_uri, "tarde.pdf", b"%PDF tarde")
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);
    let (status, error) = app
        .delete(&format!("{files_uri}/{file_id}"), &student)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], late_message);

    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "session_date": null }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let only_due = dates(dates_uri.clone()).await;
    assert_eq!(only_due["session_date"], "2026-03-18");
    assert_eq!(only_due["due_date"], yesterday.to_string());
    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "due_date": null }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM group_practice_dates")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let (status, _) = app.post(&week_uri, &teacher, json!({ "week": null })).await;
    assert_eq!(status, StatusCode::OK);
    let (status, edited) = app
        .post(&format!("/submissions/{id}/edit"), &student, edit.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");

    let (status, _) = app
        .post(&week_uri, &teacher, json!({ "week": "2026-03-02" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "due_date": "2026-03-05" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, context) = app.get("/academic/context", Some(&teacher)).await;
    let group_name = context["courses"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["groups"].as_array().unwrap())
        .find(|g| g["id"] == group_id.as_str())
        .unwrap()["name"]
        .as_str()
        .unwrap()
        .to_string();
    let pushed = format!(
        "Con este cambio, la fecha de entrega del grupo {group_name} quedaría antes de su clase. \
         Ajustá primero las fechas de ese grupo."
    );
    let (status, error) = app
        .post(&week_uri, &teacher, json!({ "week": "2026-03-09" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], pushed);
    let (status, error) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": group_name, "subgroup_count": 4, "group_type": "regular", "weekday": 7 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], pushed);
    let kept = dates(dates_uri.clone()).await;
    assert_eq!(kept["session_date"], "2026-03-04");
    assert_eq!(kept["due_date"], "2026-03-05");
    let practices_uri = format!("/academic/courses/{course_id}/practices");
    let (status, _) = app
        .post(
            &format!("{practices_uri}/remove"),
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, error) = app
        .post(
            &format!("/academic/groups/{group_id}"),
            &teacher,
            json!({ "name": group_name, "subgroup_count": 4, "group_type": "regular", "weekday": 7 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(error["error"], pushed);
    let (status, _) = app
        .post(
            &practices_uri,
            &teacher,
            json!({ "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE group_practice_dates SET due_date = '2026-03-01' WHERE group_id = ?1")
        .bind(&group_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, edited) = app
        .post(
            &format!("/academic/groups/{}", other["id"].as_str().unwrap()),
            &teacher,
            json!({ "name": "Grupo Lunes", "subgroup_count": 4, "group_type": "regular", "weekday": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "due_date": "2026-03-05" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(&set_uri, &teacher, json!({ "due_date": null }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.post(&week_uri, &teacher, json!({ "week": null })).await;
    assert_eq!(status, StatusCode::OK);
    let (status, error) = app
        .post(
            &set_uri,
            &teacher,
            json!({ "session_date": "2026-03-10", "due_date": "2026-03-09" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert_eq!(
        error["error"],
        "La fecha de entrega no puede ser anterior a la fecha de clase."
    );
    for (uri, body) in [
        (&set_uri, json!({ "due_date": "2026-02-30" })),
        (&set_uri, json!({ "session_date": "06/03/2026" })),
        (&week_uri, json!({ "week": "2026-3-4" })),
    ] {
        let (status, error) = app.post(uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert!(
            error["error"].as_str().unwrap().contains("AAAA-MM-DD"),
            "{error}"
        );
    }
    for (uri, body) in [
        (&set_uri, json!({ "due_date": "0002-03-10" })),
        (&set_uri, json!({ "session_date": "2101-03-10" })),
        (&week_uri, json!({ "week": "0202-03-02" })),
    ] {
        let (status, error) = app.post(uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert!(
            error["error"]
                .as_str()
                .unwrap()
                .contains("entre 2000 y 2100"),
            "{error}"
        );
    }
    let (status, _) = app
        .post(
            &format!("/academic/groups/{group_id}/practices/p9-inexistente/dates"),
            &teacher,
            json!({ "due_date": "2026-03-01" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.get(&dates_uri, Some(&student)).await.0,
        StatusCode::FORBIDDEN
    );
    for (uri, body) in [
        (&set_uri, json!({ "due_date": "2026-03-01" })),
        (&week_uri, json!({ "week": "2026-03-01" })),
    ] {
        assert_eq!(app.post(uri, &student, body).await.0, StatusCode::FORBIDDEN);
    }

    let (status, _) = app
        .post(
            &set_uri,
            &teacher,
            json!({ "due_date": yesterday.to_string() }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = app.delete(&format!("/submissions/{id}"), &teacher).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(&course_id)
        .execute(&app.pool)
        .await
        .unwrap();
    for (uri, body) in [
        (&set_uri, json!({ "due_date": "2026-03-01" })),
        (&week_uri, json!({ "week": "2026-03-01" })),
    ] {
        let (status, error) = app.post(uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
        assert!(
            error["error"].as_str().unwrap().contains("archivado"),
            "{error}"
        );
    }
}

async fn attendance_cell(
    app: &TestApp,
    session: &Session,
    course_id: &str,
    user_id: &str,
) -> Value {
    let book = app.gradebook(session, course_id).await;
    let student = book["students"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["student"]["id"] == user_id)
        .unwrap()
        .clone();
    student["attendance"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["practice_id"] == "p1-partes")
        .unwrap()
        .clone()
}

async fn set_due(app: &TestApp, group_id: &str, days_from_today: i64) {
    let due =
        crate::courses::today_uy(chrono::Utc::now()) + chrono::Duration::days(days_from_today);
    sqlx::query(
        "INSERT INTO group_practice_dates (group_id, practice_id, due_date, updated_at) \
         VALUES (?1, 'p1-partes', ?2, 'x') \
         ON CONFLICT(group_id, practice_id) DO UPDATE SET due_date = excluded.due_date",
    )
    .bind(group_id)
    .bind(due)
    .execute(&app.pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn attendance_present_from_accepted_member_any_status() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    let declined_id = app.new_student(&teacher, "rechazo@quantify.local").await;
    for id in [&partner_id, &declined_id] {
        app.enroll(&teacher, &course_id, &group_id, id).await;
    }
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    sqlx::query("UPDATE submissions SET status = 'borrador' WHERE id = ?1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    for (user, status) in [(&partner_id, "pending"), (&declined_id, "expired")] {
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
             VALUES (?1, ?2, 'member', ?3, 'x')",
        )
        .bind(id)
        .bind(user)
        .bind(status)
        .execute(&app.pool)
        .await
        .unwrap();
    }
    let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(cell["computed"], true);
    assert_eq!(cell["present"], true);
    for user in [&partner_id, &declined_id] {
        let cell = attendance_cell(&app, &teacher, &course_id, user).await;
        assert_eq!(cell["computed"], false);
        assert_eq!(cell["present"], Value::Null);
        assert_eq!(cell["closed"], false);
    }
}

#[tokio::test]
async fn attendance_present_from_linked_question_score() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    set_due(&app, &group_id, -1).await;
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "pregunta", "name": "Preguntas", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let (status, item) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "Q1", "max_points": 1.0,
                    "weight_points": 1.0, "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["practice_id"], "p1-partes");
    let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(
        (cell["computed"].clone(), cell["present"].clone()),
        (json!(false), json!(false))
    );
    let score = |points: Value| json!({ "component_id": item["id"], "student_id": student_id, "raw_points": points });
    let (status, body) = app
        .post("/grades/scores", &teacher, score(json!(1.0)))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(
        (cell["computed"].clone(), cell["present"].clone()),
        (json!(true), json!(true))
    );
    let (status, body) = app
        .post("/grades/scores", &teacher, score(Value::Null))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(
        (cell["computed"].clone(), cell["present"].clone()),
        (json!(false), json!(false))
    );
}

#[tokio::test]
async fn attendance_closed_uses_latest_dated_group() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_a) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let closed = || async {
        let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
        (cell["closed"].clone(), cell["present"].clone())
    };
    assert_eq!(closed().await, (json!(false), Value::Null));
    let (status, group_b) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Martes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{group_b}");
    let group_b = group_b["id"].as_str().unwrap().to_string();
    let (status, body) = app
        .post(
            &format!("/academic/groups/{group_b}/members"),
            &teacher,
            json!({ "user_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    set_due(&app, &group_a, -2).await;
    set_due(&app, &group_b, 3).await;
    assert_eq!(closed().await, (json!(false), Value::Null));
    set_due(&app, &group_b, 1).await;
    assert_eq!(closed().await, (json!(false), Value::Null));
    set_due(&app, &group_b, -1).await;
    assert_eq!(closed().await, (json!(true), json!(false)));
}

#[tokio::test]
async fn attendance_override_wins_and_null_clears() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let student = app.login(STUDENT).await;
    let (status, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let uri = format!("/academic/courses/{course_id}/attendance");
    let correct = |present: Value| json!({ "practice_id": "p1-partes", "user_id": student_id, "present": present });

    let (status, cell) = app.post(&uri, &teacher, correct(json!(false))).await;
    assert_eq!(status, StatusCode::OK, "{cell}");
    assert_eq!(cell["present"], false);
    assert_eq!(cell["corrected"], true);
    assert_eq!(cell["computed"], true);
    let seen = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(seen, cell);

    let (status, body) = app.post(&uri, &student, correct(json!(true))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = app
        .post(
            &uri,
            &teacher,
            json!({ "practice_id": "p1-partes", "user_id": student_id }),
        )
        .await;
    assert!(status.is_client_error(), "{body}");

    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(&course_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, cell) = app.post(&uri, &teacher, correct(Value::Null)).await;
    assert_eq!(status, StatusCode::OK, "{cell}");
    assert_eq!(cell["present"], true);
    assert_eq!(cell["corrected"], false);
    let overrides: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM attendance_overrides")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(overrides, 0);

    let outsider = app.new_student(&teacher, "afuera@quantify.local").await;
    for (body, error) in [
        (
            json!({ "practice_id": "fluidos-1", "user_id": student_id, "present": true }),
            "La práctica no está habilitada en el curso.",
        ),
        (
            json!({ "practice_id": "p1-partes", "user_id": outsider, "present": true }),
            "Ese alumno no está inscripto en el curso.",
        ),
    ] {
        let (status, answer) = app.post(&uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"], error);
    }
}

#[tokio::test]
async fn the_student_sees_only_its_attendance_before_results_are_published() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    set_due(&app, &group_id, -1).await;
    let (status, body) = app
        .post(
            &format!("/academic/courses/{course_id}/attendance"),
            &teacher,
            json!({ "practice_id": "p1-partes", "user_id": partner_id, "present": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let student = app.login(STUDENT).await;
    let book = app.gradebook(&student, &course_id).await;
    assert_eq!(book["course"]["results_published"], false);
    assert_eq!(book["attendance_practices"][0]["practice_id"], "p1-partes");
    let students = book["students"].as_array().unwrap();
    assert_eq!(students.len(), 1);
    assert_eq!(students[0]["student"]["id"], student_id.as_str());
    assert_eq!(
        students[0]["attendance"],
        json!([{ "practice_id": "p1-partes", "present": false, "computed": false,
                 "corrected": false, "closed": true }])
    );
}

#[tokio::test]
async fn question_link_allows_many_and_report_stays_unique() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let mut categories = Vec::new();
    for kind in ["pregunta", "informe"] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": kind, "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        categories.push(category);
    }
    let item = |category: &Value| {
        json!({ "category_id": category["id"], "name": "I", "max_points": 10.0,
                "weight_points": 5.0, "practice_id": "p1-partes" })
    };
    for category in [&categories[0], &categories[0], &categories[1]] {
        let (status, body) = app
            .post("/grades/components", &teacher, item(category))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, answer) = app
        .post("/grades/components", &teacher, item(&categories[1]))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(answer["error"], "esa práctica ya tiene un ítem de informe");

    let (status, updated) = app
        .put(
            &format!(
                "/grades/categories/{}",
                categories[0]["id"].as_str().unwrap()
            ),
            &teacher,
            json!({ "kind": "parcial", "name": "Parciales", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert!(updated["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["practice_id"].is_null()));
}

#[tokio::test]
async fn question_link_does_not_receive_report_grade() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap();
    let mut items = Vec::new();
    for kind in ["pregunta", "informe"] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": kind, "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        let (status, item) = app
            .post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category["id"], "name": kind, "max_points": 10.0,
                        "weight_points": 5.0, "practice_id": "p1-partes" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
        items.push(item["id"].as_str().unwrap().to_string());
    }
    let (status, reviewed) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            json!({ "status": "aprobada", "teacher_comment": "", "score": 7.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{reviewed}");
    assert_eq!(reviewed["report_item"]["component_id"], items[1].as_str());
    let points = |component: String| {
        let (pool, student_id) = (&app.pool, student_id.clone());
        async move {
            sqlx::query_scalar::<_, f64>(
                "SELECT raw_points FROM grade_scores WHERE component_id = ?1 AND student_id = ?2",
            )
            .bind(component)
            .bind(student_id)
            .fetch_optional(pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(points(items[0].clone()).await, None);
    assert_eq!(points(items[1].clone()).await, Some(7.0));
}

#[tokio::test]
async fn unenroll_removes_attendance_overrides_and_disabled_practices_leave_the_columns() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    let uri = format!("/academic/courses/{course_id}/attendance");
    for user in [&partner_id, &student_id] {
        let (status, body) = app
            .post(
                &uri,
                &teacher,
                json!({ "practice_id": "p1-partes", "user_id": user, "present": true }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = app
        .post(
            &format!("/academic/courses/{course_id}/members/remove"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let left: Vec<String> = sqlx::query_scalar("SELECT user_id FROM attendance_overrides")
        .fetch_all(&app.pool)
        .await
        .unwrap();
    assert_eq!(left, vec![student_id.clone()]);

    let toggle = |path: &str| {
        let uri = format!("/academic/courses/{course_id}/{path}");
        let (app, teacher) = (&app, &teacher);
        async move {
            let (status, body) = app
                .post(&uri, teacher, json!({ "practice_id": "p1-partes" }))
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    toggle("practices/remove").await;
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["attendance_practices"], json!([]));
    assert_eq!(book["students"][0]["attendance"], json!([]));
    toggle("practices").await;
    let cell = attendance_cell(&app, &teacher, &course_id, &student_id).await;
    assert_eq!(cell["corrected"], true);
    assert_eq!(cell["present"], true);
}

#[tokio::test]
async fn an_archived_practice_keeps_its_attendance_column_and_corrections() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    sqlx::query("UPDATE practices SET status = 'archivada' WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let book = app.gradebook(&teacher, &course_id).await;
    assert_eq!(book["attendance_practices"][0]["practice_id"], "p1-partes");
    let (status, cell) = app
        .post(
            &format!("/academic/courses/{course_id}/attendance"),
            &teacher,
            json!({ "practice_id": "p1-partes", "user_id": student_id, "present": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{cell}");
    assert_eq!(cell["corrected"], true);
    assert_eq!(
        attendance_cell(&app, &teacher, &course_id, &student_id).await,
        cell
    );
}

#[tokio::test]
async fn a_question_links_to_an_archived_practice_enabled_in_the_course() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    sqlx::query("UPDATE practices SET status = 'archivada' WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let mut answers = Vec::new();
    for kind in ["pregunta", "informe"] {
        let (status, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": kind, "equal_items": false }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{category}");
        answers.push(
            app.post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category["id"], "name": "I", "max_points": 10.0,
                        "weight_points": 5.0, "practice_id": "p1-partes" }),
            )
            .await,
        );
    }
    assert_eq!(answers[0].0, StatusCode::OK, "{}", answers[0].1);
    assert_eq!(answers[0].1["practice_id"], "p1-partes");
    assert_eq!(answers[1].0, StatusCode::BAD_REQUEST);
    assert_eq!(
        answers[1].1["error"],
        "la práctica no está habilitada en el curso"
    );
}

#[tokio::test]
async fn duplicating_a_course_drops_links_to_archived_practices() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    for kind in ["pregunta", "informe"] {
        let (_, category) = app
            .post(
                "/grades/categories",
                &teacher,
                json!({ "course_id": course_id, "kind": kind, "name": kind, "equal_items": false }),
            )
            .await;
        let (status, item) = app
            .post(
                "/grades/components",
                &teacher,
                json!({ "category_id": category["id"], "name": kind, "max_points": 10.0,
                        "weight_points": 5.0, "practice_id": "p1-partes" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{item}");
    }
    sqlx::query("UPDATE practices SET status = 'archivada' WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, copy) = app
        .post(
            &format!("/academic/courses/{course_id}/duplicate"),
            &admin,
            json!({ "name": "Copia", "term": "2027" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let links: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT c.kind, gc.practice_id FROM grade_components gc \
         JOIN grade_categories c ON c.id = gc.category_id WHERE c.course_id = ?1 ORDER BY c.kind",
    )
    .bind(copy["id"].as_str().unwrap())
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert_eq!(
        links,
        vec![
            ("informe".to_string(), None),
            ("pregunta".to_string(), None),
        ]
    );
}

async fn csv_get(
    app: &TestApp,
    uri: &str,
    session: &Session,
) -> (StatusCode, HeaderMap, Vec<Vec<String>>) {
    let request = axum::http::Request::get(uri)
        .header(header::COOKIE, &session.cookie)
        .body(Body::empty())
        .unwrap();
    let response = app.app.clone().oneshot(request).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    if status != StatusCode::OK {
        return (status, headers, Vec::new());
    }
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    let rows = csv::ReaderBuilder::new()
        .delimiter(b';')
        .has_headers(false)
        .from_reader(&bytes[3..])
        .records()
        .map(|r| r.unwrap().iter().map(String::from).collect())
        .collect();
    (status, headers, rows)
}

#[tokio::test]
async fn staff_export_the_gradebook_and_the_submissions_as_csv() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let libreta = format!("/academic/courses/{course_id}/export/libreta.csv");
    let entregas = format!("/academic/courses/{course_id}/export/entregas.csv");

    let (status, headers, rows) = csv_get(&app, &entregas, &teacher).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        disposition.contains("filename*=UTF-8''entregas-F%C3%ADsica-2026.csv"),
        "{disposition}"
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], "Práctica");

    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &group_id, &partner_id)
        .await;
    sqlx::query("UPDATE users SET display_name = '=Malo', document = '12345678' WHERE id = ?1")
        .bind(&partner_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let (status, component) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "Informe P1", "max_points": 10.0,
                    "weight_points": 10.0, "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{component}");

    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 2)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/members"),
            &teacher,
            json!({ "user_id": partner_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let pending: String = sqlx::query_scalar(
        "SELECT status FROM report_members WHERE submission_id = ?1 AND user_id = ?2",
    )
    .bind(&id)
    .bind(&partner_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(pending, "pending");
    let (status, _) = app
        .post(
            &format!("/submissions/{id}/review"),
            &teacher,
            json!({ "status": "aprobada", "teacher_comment": "", "score": 7.5 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app
        .post(
            &format!("/academic/courses/{course_id}/attendance"),
            &teacher,
            json!({ "practice_id": "p1-partes", "user_id": partner_id, "present": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let practice: String = sqlx::query_scalar("SELECT name FROM practices WHERE id = 'p1-partes'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let book = app.gradebook(&teacher, &course_id).await;
    let mine = book["students"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["student"]["id"] == student_id.as_str())
        .unwrap();

    let (status, headers, rows) = csv_get(&app, &libreta, &teacher).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .contains("filename*=UTF-8''libreta-F%C3%ADsica-2026.csv"));
    let attendance = format!("Asistencia · {practice}");
    assert_eq!(
        rows[0],
        [
            "Cédula",
            "Nombre",
            "Email",
            "Grupos",
            "Informes · Informe P1 (/10)",
            "Informes (pts)",
            "Informes %",
            "Total (pts)",
            "Total %",
            "Nota",
            "Estado",
            attendance.as_str(),
            "Faltas",
        ]
    );
    assert_eq!(rows.len(), 3);
    let row = |name: &str| rows.iter().find(|r| r[1] == name).unwrap().clone();
    let graded = row(mine["student"]["display_name"].as_str().unwrap());
    assert_eq!(graded[2], STUDENT.0);
    assert_eq!(graded[3], "Grupo 1");
    assert_eq!(graded[4..9], ["7,5", "7,5", "75", "7,5", "75"]);
    assert_eq!(graded[9], mine["scale_label"].as_str().unwrap());
    assert_eq!(graded[10], mine["outcome"].as_str().unwrap_or_default());
    assert_eq!(graded[11..], ["Asistió", "0"]);
    let partner = row("'=Malo");
    assert_eq!(partner[0], "");
    assert_eq!(graded[0], "");
    assert_eq!(partner[4], "");
    assert_eq!(partner[5..9], ["0", "0", "0", "0"]);
    assert_eq!(partner[11..], ["Faltó", "1"]);

    let (status, _, rows) = csv_get(&app, &entregas, &teacher).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        rows[0],
        [
            "Práctica",
            "Grupo",
            "Subgrupo",
            "Integrantes",
            "Cédulas",
            "Enviada por",
            "Estado",
            "Fecha de envío",
            "Puntos",
            "Máximo",
            "Modo",
        ]
    );
    assert_eq!(rows.len(), 2);
    let sent = &rows[1];
    assert_eq!(sent[0], practice);
    assert_eq!(sent[1], "Grupo 1");
    assert_eq!(sent[2], "2");
    assert_eq!(sent[3], mine["student"]["display_name"].as_str().unwrap());
    assert!(!sent[3].contains("Malo"));
    assert_eq!(sent[6], "Aprobada");
    assert_eq!(sent[7].len(), "09/03/2026 23:30".len());
    assert_eq!(sent[8..], ["7,5", "10", "Formulario"]);

    for (sql, user) in [
        (
            "UPDATE users SET document = NULL WHERE id = ?1",
            &student_id,
        ),
        (
            "UPDATE report_members SET status = 'accepted' WHERE user_id = ?1",
            &partner_id,
        ),
    ] {
        sqlx::query(sql)
            .bind(user)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    let (_, _, rows) = csv_get(&app, &entregas, &teacher).await;
    assert_eq!(rows[1][4], "");
    let admin = app.login(ADMIN).await;
    let (_, _, book_rows) = csv_get(&app, &libreta, &admin).await;
    let partner = book_rows.iter().find(|r| r[1] == "'=Malo").unwrap();
    assert_eq!(partner[0], "12345678");
    let (_, _, rows) = csv_get(&app, &entregas, &admin).await;
    let names: Vec<&str> = rows[1][3].trim_start_matches('\'').split(", ").collect();
    let documents: Vec<&str> = rows[1][4].split(", ").collect();
    let at = |name: &str| names.iter().position(|n| *n == name).unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(documents.len(), 2);
    assert_eq!(documents[at("=Malo")], "12345678");
    assert_eq!(
        documents[at(mine["student"]["display_name"].as_str().unwrap())],
        "—"
    );

    let (status, _, _) = csv_get(&app, &libreta, &student).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = csv_get(&app, &entregas, &student).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    app.new_user(&admin, "otro@quantify.local", "docente").await;
    let other = app.login(("otro@quantify.local", "clave-segura")).await;
    let (status, _, _) = csv_get(&app, &libreta, &other).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = csv_get(&app, &entregas, &other).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = csv_get(
        &app,
        "/academic/courses/no-existe/export/libreta.csv",
        &admin,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = csv_get(
        &app,
        "/academic/courses/no-existe/export/libreta.csv",
        &other,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_course_without_scheme_still_lists_its_students() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let practice: String = sqlx::query_scalar("SELECT name FROM practices WHERE id = 'p1-partes'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let (status, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/libreta.csv"),
        &teacher,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let attendance = format!("Asistencia · {practice}");
    assert_eq!(
        rows[0],
        [
            "Cédula",
            "Nombre",
            "Email",
            "Grupos",
            "Total (pts)",
            "Total %",
            "Nota",
            "Estado",
            attendance.as_str(),
            "Faltas",
        ]
    );
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1][0], "");
    assert_eq!(rows[1][2], STUDENT.0);
    assert_eq!(rows[1][3], "Grupo 1");
    assert_eq!(rows[1][4..], ["0", "", "", "", "Pendiente", "0"]);
}

#[tokio::test]
async fn an_empty_course_exports_only_the_headers() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let course_id = app.new_course(TEACHER.0).await;
    let (status, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/libreta.csv"),
        &teacher,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        rows,
        [[
            "Cédula",
            "Nombre",
            "Email",
            "Grupos",
            "Total (pts)",
            "Total %",
            "Nota",
            "Estado",
            "Faltas"
        ]]
    );
    let (status, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/entregas.csv"),
        &teacher,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rows.len(), 1);
}

#[tokio::test]
async fn exports_list_groups_by_name() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let (status, later) = app
        .post(
            &format!("/academic/courses/{course_id}/groups"),
            &teacher,
            json!({ "name": "Grupo 0", "subgroup_count": 4 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{later}");
    let later_id = later["id"].as_str().unwrap().to_string();
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, _) = app
        .post(
            &format!("/academic/groups/{later_id}/members"),
            &teacher,
            json!({ "user_id": student_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let partner_id = app.new_student(&teacher, "companero@quantify.local").await;
    app.enroll(&teacher, &course_id, &later_id, &partner_id)
        .await;
    let student = app.login(STUDENT).await;
    let (status, _) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK);
    let partner = app
        .login(("companero@quantify.local", "clave-segura"))
        .await;
    let (status, _) = app
        .form_submission(&partner, &course_id, &later_id, 1)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/entregas.csv"),
        &teacher,
    )
    .await;
    let groups: Vec<&str> = rows[1..].iter().map(|r| r[1].as_str()).collect();
    assert_eq!(groups, ["Grupo 0", "Grupo 1"]);
    let student_name: String = sqlx::query_scalar(
        "DELETE FROM report_members WHERE user_id = ?1 RETURNING \
         (SELECT student_name FROM submissions WHERE id = submission_id)",
    )
    .bind(&partner_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let entregas = format!("/academic/courses/{course_id}/export/entregas.csv");
    let admin = app.login(ADMIN).await;
    sqlx::query("UPDATE users SET document = '45678901' WHERE id = ?1")
        .bind(&partner_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, _, rows) = csv_get(&app, &entregas, &teacher).await;
    assert_eq!(rows[1][3..6], ["—", "", "companero@quantify.local"]);
    let (_, _, rows) = csv_get(&app, &entregas, &admin).await;
    assert_eq!(rows[1][3..5], ["—", "—"]);
    sqlx::query(
        "UPDATE submissions SET submitted_by_user_id = NULL WHERE submitted_by_user_id = ?1",
    )
    .bind(&partner_id)
    .execute(&app.pool)
    .await
    .unwrap();
    let (_, _, rows) = csv_get(&app, &entregas, &teacher).await;
    assert_eq!(rows[1][3..5], [student_name.as_str(), ""]);
    let (_, _, rows) = csv_get(&app, &entregas, &admin).await;
    assert_eq!(rows[1][3..5], [student_name.as_str(), "—"]);
    let (_, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/libreta.csv"),
        &teacher,
    )
    .await;
    let row = rows.iter().find(|r| r[2] == STUDENT.0).unwrap();
    assert_eq!(row[3], "Grupo 0, Grupo 1");
}

#[tokio::test]
async fn submissions_export_shows_points_only_when_approved() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let (_, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "informe", "name": "Informes", "equal_items": false }),
        )
        .await;
    let (status, component) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "Informe P1", "max_points": 10.0,
                    "weight_points": 10.0, "practice_id": "p1-partes" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{component}");
    let student = app.login(STUDENT).await;
    let (_, created) = app
        .form_submission(&student, &course_id, &group_id, 1)
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let entregas = format!("/academic/courses/{course_id}/export/entregas.csv");
    for (status, label, shown) in [
        ("observada", "Observada", ""),
        ("aprobada", "Aprobada", "4"),
    ] {
        let (code, body) = app
            .post(
                &format!("/submissions/{id}/review"),
                &teacher,
                json!({ "status": status, "teacher_comment": "", "score": 4.0 }),
            )
            .await;
        assert_eq!(code, StatusCode::OK, "{body}");
        let (_, _, rows) = csv_get(&app, &entregas, &teacher).await;
        assert_eq!(rows[1][6], label);
        assert_eq!(rows[1][8..10], [shown, "10"]);
    }
}

#[tokio::test]
async fn gradebook_export_shows_points_and_percentages_like_the_app() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, _) = app.course_with_student(&teacher).await;
    let student_id = app.user_id(&teacher, STUDENT.0).await;
    let (status, category) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "parcial", "name": "Parciales", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{category}");
    let (status, component) = app
        .post(
            "/grades/components",
            &teacher,
            json!({ "category_id": category["id"], "name": "P1", "max_points": 10.0, "weight_points": 10.0 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{component}");
    let (status, score) = app
        .post(
            "/grades/scores",
            &teacher,
            json!({ "component_id": component["id"], "student_id": student_id, "raw_points": 7.9996 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{score}");
    let (status, empty) = app
        .post(
            "/grades/categories",
            &teacher,
            json!({ "course_id": course_id, "kind": "parcial", "name": "Vacía", "equal_items": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    let (_, _, rows) = csv_get(
        &app,
        &format!("/academic/courses/{course_id}/export/libreta.csv"),
        &teacher,
    )
    .await;
    assert_eq!(
        rows[0][4..9],
        [
            "Parciales · P1 (/10)",
            "Parciales (pts)",
            "Parciales %",
            "Total (pts)",
            "Total %"
        ]
    );
    assert!(!rows[0].iter().any(|h| h.contains("Vacía")));
    let row = rows.iter().find(|r| r[2] == STUDENT.0).unwrap();
    assert_eq!(row.len(), rows[0].len());
    assert_eq!(row[4..9], ["7,9996", "7,9996", "79,99", "7,9996", "79,99"]);
}

#[tokio::test]
async fn a_form_submission_rejects_instruments_that_do_not_fit_the_quantity() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let other_course = app.new_course(TEACHER.0).await;
    let instrument = |course: &str, quantity: &str, unit: &str| {
        let body = json!({ "course_id": course, "name": "Instrumento", "kind": "digital", "quantity": quantity, "unit": unit });
        let app = &app;
        let teacher = &teacher;
        let unit = unit.to_string();
        async move {
            let (status, created) = app.post("/instruments", teacher, body).await;
            assert_eq!(status, StatusCode::OK, "{created}");
            let id = created["id"].as_str().unwrap().to_string();
            let (status, scale) = app
                .post(
                    &format!("/instruments/{id}/scales"),
                    teacher,
                    json!({ "label": "1", "step": 0.01, "b_model": "resolucion", "unit": unit }),
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{scale}");
            (id, scale["id"].as_str().unwrap().to_string())
        }
    };
    let (clock, clock_scale) = instrument(&course_id, "tiempo", "s").await;
    let (scale_meter, scale_meter_scale) = instrument(&course_id, "masa", "g").await;
    let (foreign, foreign_scale) = instrument(&other_course, "tiempo", "s").await;

    let student = app.login(STUDENT).await;
    let (status, table) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    let t1 = definition["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "T1")
        .unwrap()["id"]
        .clone();
    let measurement = |extra: Value| {
        let mut m = json!({ "quantity_id": t1, "values": [5.0, 5.2, 4.9] });
        m.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!([m])
    };
    let submit = |extra: Value| {
        app.post(
            "/submissions/form",
            &student,
            json!({
                "course_id": course_id,
                "group_id": group_id,
                "practice_id": "p1-partes",
                "measurements": measurement(extra),
                "subgroup_number": 1,
                "student_results": [],
            }),
        )
    };
    let prefix = "\"Periodo - Operador 1\" (T1): ";
    for (extra, problem) in [
        (
            json!({ "scale_id": clock_scale }),
            "elegiste una escala sin instrumento.",
        ),
        (
            json!({ "instrument_id": "no-existe" }),
            "el instrumento elegido no existe.",
        ),
        (
            json!({ "instrument_id": foreign, "scale_id": foreign_scale }),
            "el instrumento elegido no es de este curso.",
        ),
        (
            json!({ "instrument_id": scale_meter, "scale_id": scale_meter_scale }),
            "el instrumento elegido no mide esa magnitud.",
        ),
    ] {
        let (status, body) = submit(extra.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{extra}: {body}");
        assert_eq!(body["error"], format!("{prefix}{problem}"), "{extra}");
    }

    let (status, preview) = app
        .post(
            "/practices/p1-partes/analyze-preview",
            &student,
            json!({ "measurements": measurement(json!({ "instrument_id": scale_meter, "scale_id": scale_meter_scale })) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");

    let (status, created) =
        submit(json!({ "instrument_id": clock, "scale_id": clock_scale })).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": measurement(json!({ "instrument_id": scale_meter, "scale_id": scale_meter_scale })) }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        format!("{prefix}el instrumento elegido no mide esa magnitud.")
    );
}

struct AppreciationCase {
    course_id: String,
    group_id: String,
    t1: Value,
    scales: [(Value, Value); 2],
}

async fn appreciation_case(app: &TestApp) -> AppreciationCase {
    let teacher = app.login(TEACHER).await;
    let (course_id, group_id) = app.course_with_student(&teacher).await;
    let mut scales = vec![];
    for b_model in ["apreciacion", "resolucion"] {
        let (status, created) = app
            .post(
                "/instruments",
                &teacher,
                json!({ "course_id": course_id, "name": "Cronómetro", "kind": "analogico", "quantity": "tiempo", "unit": "s" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let (status, scale) = app
            .post(
                &format!("/instruments/{}/scales", created["id"].as_str().unwrap()),
                &teacher,
                json!({ "label": "1", "step": 1.0, "appreciation": 1.0, "b_model": b_model, "unit": "s" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{scale}");
        scales.push((created["id"].clone(), scale["id"].clone()));
    }
    let student = app.login(STUDENT).await;
    let (status, table) = app
        .post(
            &format!("/academic/groups/{group_id}/practice-subgroup"),
            &student,
            json!({ "practice_id": "p1-partes", "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let (_, definition) = app
        .get("/practices/p1-partes/definition", Some(&student))
        .await;
    let t1 = definition["quantities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["symbol"] == "T1")
        .unwrap()["id"]
        .clone();
    AppreciationCase {
        course_id,
        group_id,
        t1,
        scales: scales.try_into().unwrap(),
    }
}

impl AppreciationCase {
    fn measurements(&self, scale: usize, appreciation: Value) -> Value {
        let (instrument, scale) = &self.scales[scale];
        json!([{
            "quantity_id": self.t1,
            "instrument_id": instrument,
            "scale_id": scale,
            "values": [5.0, 5.2, 4.9],
            "appreciation": appreciation,
        }])
    }

    fn form(&self, scale: usize, appreciation: Value) -> Value {
        json!({
            "course_id": self.course_id,
            "group_id": self.group_id,
            "practice_id": "p1-partes",
            "measurements": self.measurements(scale, appreciation),
            "subgroup_number": 1,
            "student_results": [],
        })
    }
}

fn t1_of(analysis: &Value) -> Value {
    std::iter::once(analysis)
        .chain(
            analysis["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| &p["analysis"]),
        )
        .flat_map(|a| a["quantities"].as_array().into_iter().flatten())
        .find(|q| q["symbol"] == "T1")
        .unwrap_or_else(|| panic!("{analysis}"))
        .clone()
}

#[tokio::test]
async fn a_form_submission_keeps_the_entered_appreciation() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let student = app.login(STUDENT).await;
    let teacher = app.login(TEACHER).await;
    let (status, created) = app
        .post("/submissions/form", &student, case.form(0, json!(0.5)))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    let check = |detail: &Value| {
        let rows = detail["measurements"].as_array().unwrap();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| r["appreciation"] == 0.5), "{rows:?}");
        assert!(
            rows.iter().all(|r| r["appreciation_unit"] == "s"),
            "{rows:?}"
        );
        let t1 = t1_of(&detail["analysis"]);
        assert!((t1["result"]["u_b"].as_f64().unwrap() - 0.5 / 6f64.sqrt()).abs() < 1e-12);
        assert_eq!(t1["appreciation"], json!({ "value": 0.5, "unit": "s" }));
    };
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    check(&detail);

    let (status, edited) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": case.measurements(0, json!(0.5)) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    check(&detail);

    let (instrument, scale) = &case.scales[0];
    let (status, updated) = app
        .post(
            &format!(
                "/instruments/{}/scales/{}",
                instrument.as_str().unwrap(),
                scale.as_str().unwrap()
            ),
            &teacher,
            json!({ "label": "1", "step": 1.0, "appreciation": 1.0, "b_model": "apreciacion", "unit": "ms" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    check(&detail);
    sqlx::query("UPDATE instrument_scales SET unit = 's' WHERE id = ?1")
        .bind(scale.as_str().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();

    sqlx::query("UPDATE submission_measurements SET appreciation = NULL WHERE submission_id = ?1")
        .bind(&id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert!(detail["measurements"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["appreciation"].is_null()));
    let (status, edited) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": case.measurements(0, Value::Null) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    let (_, detail) = app.get(&format!("/submissions/{id}"), Some(&teacher)).await;
    assert!(detail["measurements"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["appreciation_unit"].is_null()));
    let t1 = t1_of(&detail["analysis"]);
    assert!((t1["result"]["u_b"].as_f64().unwrap() - 1.0 / 6f64.sqrt()).abs() < 1e-12);
    assert!(t1["appreciation"].is_null());
}

#[tokio::test]
async fn a_form_submission_rejects_bad_appreciations() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let student = app.login(STUDENT).await;
    let prefix = "\"Periodo - Operador 1\" (T1): ";
    for (scale, appreciation, problem) in [
        (
            0,
            0.0,
            "la apreciación tiene que ser un número mayor que 0.",
        ),
        (
            0,
            -1.0,
            "la apreciación tiene que ser un número mayor que 0.",
        ),
        (1, 0.5, "la escala elegida no usa apreciación."),
        (2, 0.5, "la escala elegida no existe."),
        (
            2,
            0.0,
            "la apreciación tiene que ser un número mayor que 0.",
        ),
        (3, 0.5, "elegiste una apreciación sin escala."),
    ] {
        let mut form = case.form(scale.min(1), json!(appreciation));
        let m = &mut form["measurements"][0];
        match scale {
            2 => m["scale_id"] = json!("no-existe"),
            3 => m["scale_id"] = Value::Null,
            _ => {}
        }
        let (status, body) = app.post("/submissions/form", &student, form).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"], format!("{prefix}{problem}"));
    }
    let teacher = app.login(TEACHER).await;
    let other_course = app.new_course(TEACHER.0).await;
    let (status, foreign) = app
        .post(
            "/instruments",
            &teacher,
            json!({ "course_id": other_course, "name": "Cronómetro", "kind": "analogico", "quantity": "tiempo", "unit": "s" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{foreign}");
    let (status, foreign_scale) = app
        .post(
            &format!("/instruments/{}/scales", foreign["id"].as_str().unwrap()),
            &teacher,
            json!({ "label": "1", "step": 1.0, "appreciation": 1.0, "b_model": "resolucion", "unit": "s" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{foreign_scale}");
    let mut form = case.form(0, json!(0.5));
    form["measurements"][0]["instrument_id"] = foreign["id"].clone();
    form["measurements"][0]["scale_id"] = foreign_scale["id"].clone();
    let (status, body) = app.post("/submissions/form", &student, form).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        format!("{prefix}la escala elegida no es de este curso.")
    );
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    let (status, created) = app
        .post("/submissions/form", &student, case.form(0, json!(0.5)))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let mut measurements = case.measurements(0, json!(0.7));
    measurements[0]["scale_id"] = json!("no-existe");
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": measurements }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        format!("{prefix}la escala elegida no existe.")
    );
    let stored: Vec<(Option<String>, Option<f64>)> = sqlx::query_as(
        "SELECT scale_id, appreciation FROM submission_measurements WHERE submission_id = ?1",
    )
    .bind(id)
    .fetch_all(&app.pool)
    .await
    .unwrap();
    assert!(!stored.is_empty());
    assert!(stored
        .iter()
        .all(|(scale, a)| scale.as_deref() == case.scales[0].1.as_str() && *a == Some(0.5)));
}

#[tokio::test]
async fn an_appreciation_entered_in_another_unit_is_rejected() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let student = app.login(STUDENT).await;
    let form = |unit: Value| {
        let mut form = case.form(0, json!(0.5));
        form["measurements"][0]["appreciation_unit"] = unit;
        form
    };
    let (status, body) = app
        .post("/submissions/form", &student, form(json!("ms")))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let message = body["error"].as_str().unwrap();
    assert!(
        message.ends_with(
            "(T1): la unidad de la escala cambió desde que abriste el formulario; \
             recargá la página y revisá la apreciación."
        ),
        "{message}"
    );
    let (status, created) = app
        .post("/submissions/form", &student, form(json!("s")))
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let (status, body) = app
        .post(
            &format!("/submissions/{id}/edit"),
            &student,
            json!({ "measurements": form(json!("ms"))["measurements"] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let message = body["error"].as_str().unwrap();
    assert!(
        message.ends_with(
            "(T1): la unidad de la escala cambió desde que abriste el formulario; \
             recargá la página y revisá la apreciación; al recargar se pierden los cambios \
             sin guardar: copialos antes."
        ),
        "{message}"
    );
}

#[tokio::test]
async fn each_determination_keeps_its_own_appreciation() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let teacher = app.login(TEACHER).await;
    let student = app.login(STUDENT).await;
    let practice = "p1-estadistica";
    let (status, added) = app
        .post(
            &format!("/academic/courses/{}/practices", case.course_id),
            &teacher,
            json!({ "practice_id": practice }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{added}");
    let (status, table) = app
        .post(
            &format!("/academic/groups/{}/practice-subgroup", case.group_id),
            &student,
            json!({ "practice_id": practice, "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{table}");
    let t: String = sqlx::query_scalar(
        "SELECT id FROM practice_quantities WHERE practice_id = ?1 AND symbol = 'T'",
    )
    .bind(practice)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let (instrument, scale) = &case.scales[0];
    let measurements = |second: Value| {
        let choices: Vec<Value> = [json!(0.5), second, Value::Null]
            .into_iter()
            .map(|a| json!({ "instrument_id": instrument, "scale_id": scale, "appreciation": a }))
            .collect();
        json!([{
            "quantity_id": t,
            "values": [],
            "operator_replicas": [[2.0, 2.1], [2.0, 2.2], [2.1, 2.2]],
            "operator_instruments": choices,
        }])
    };
    let form = |measurements: Value| {
        json!({
            "course_id": case.course_id,
            "group_id": case.group_id,
            "practice_id": practice,
            "measurements": measurements,
            "subgroup_number": 1,
            "student_results": [],
        })
    };
    let bad = "(T), Operador 2: la apreciación tiene que ser un número mayor que 0.";
    let (status, body) = app
        .post("/submissions/form", &student, form(measurements(json!(0))))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().ends_with(bad), "{body}");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM submissions")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);

    let (status, created) = app
        .post(
            "/submissions/form",
            &student,
            form(measurements(json!(0.2))),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["id"].as_str().unwrap();
    let check = |detail: Value, second: f64| {
        let expected = [json!(0.5), json!(second), Value::Null];
        let rows = detail["measurements"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        for row in rows {
            let own = &expected[row["operator_index"].as_u64().unwrap() as usize];
            let unit = if own.is_null() {
                Value::Null
            } else {
                json!("s")
            };
            assert_eq!(&row["appreciation"], own, "{row}");
            assert_eq!(row["appreciation_unit"], unit, "{row}");
        }
        let determinations = detail["analysis"]["determinations"].as_array().unwrap();
        for (d, a) in determinations.iter().zip([0.5, second, 1.0]) {
            let quantities = d["quantities"].as_array().unwrap();
            let t = quantities.iter().find(|q| q["symbol"] == "T").unwrap();
            assert!((t["result"]["u_b"].as_f64().unwrap() - a / 6f64.sqrt()).abs() < 1e-12);
        }
    };
    let path = format!("/submissions/{id}");
    check(app.get(&path, Some(&teacher)).await.1, 0.2);

    let edit = format!("{path}/edit");
    let (status, edited) = app
        .post(
            &edit,
            &student,
            json!({ "measurements": measurements(json!(0.3)) }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    check(app.get(&path, Some(&teacher)).await.1, 0.3);

    let mut other_unit = measurements(json!(0.4));
    other_unit[0]["operator_instruments"][1]["appreciation_unit"] = json!("ms");
    for (rejected, problem) in [
        (measurements(json!(0)), "la apreciación tiene que ser"),
        (other_unit, "la unidad de la escala cambió"),
    ] {
        let (status, body) = app
            .post(&edit, &student, json!({ "measurements": rejected }))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let message = body["error"].as_str().unwrap();
        assert!(
            message.contains(&format!("(T), Operador 2: {problem}")),
            "{message}"
        );
        check(app.get(&path, Some(&teacher)).await.1, 0.3);
    }
}

#[tokio::test]
async fn an_appreciation_on_an_unknown_quantity_is_left_to_the_quantity_check() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let student = app.login(STUDENT).await;
    let mut form = case.form(0, json!(0.5));
    let unknown = json!({ "quantity_id": "no-existe", "values": [1.0], "appreciation": -1.0 });
    form["measurements"].as_array_mut().unwrap().push(unknown);
    let (status, body) = app.post("/submissions/form", &student, form).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "una de las mediciones no corresponde a una magnitud de esta practica"
    );
}

#[tokio::test]
async fn a_scale_of_another_instrument_is_rejected() {
    let app = TestApp::new().await;
    let case = appreciation_case(&app).await;
    let student = app.login(STUDENT).await;
    let mut form = case.form(0, Value::Null);
    form["measurements"][0]["scale_id"] = case.scales[1].1.clone();
    let (status, body) = app.post("/submissions/form", &student, form).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"],
        "la escala elegida no pertenece al instrumento seleccionado"
    );
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM submissions")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

struct RoleCourse {
    course: String,
    group: String,
    submission: String,
    category: String,
    component: String,
    instrument: String,
    student: String,
    result: String,
}

struct BothRoles {
    session: Session,
    id: String,
    teaches: RoleCourse,
    studies: RoleCourse,
}

impl TestApp {
    async fn role_course(&self, teacher: &Session) -> RoleCourse {
        let (course, group) = self.course_with_student(teacher).await;
        let student = self.login(STUDENT).await;
        let (status, created) = self.form_submission(&student, &course, &group, 1).await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let (status, component) = self.grade_item(teacher, &course).await;
        assert_eq!(status, StatusCode::OK, "{component}");
        let category: String =
            sqlx::query_scalar("SELECT id FROM grade_categories WHERE course_id = ?1")
                .bind(&course)
                .fetch_one(&self.pool)
                .await
                .unwrap();
        let (status, instrument) = self
            .post(
                "/instruments",
                teacher,
                json!({ "course_id": course, "name": "Regla", "kind": "analogico", "quantity": "longitud", "unit": "mm" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{instrument}");
        let result = sqlx::query_scalar(
            "SELECT id FROM practice_results WHERE practice_id = 'p1-partes' ORDER BY position LIMIT 1",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap();
        RoleCourse {
            submission: created["id"].as_str().unwrap().to_string(),
            component: component["id"].as_str().unwrap().to_string(),
            instrument: instrument["id"].as_str().unwrap().to_string(),
            student: self.user_id(teacher, STUDENT.0).await,
            course,
            group,
            category,
            result,
        }
    }

    async fn insert_member(&self, case: &RoleCourse, user_id: &str) {
        for (sql, parent) in [
            (
                "INSERT INTO course_members (course_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                &case.course,
            ),
            (
                "INSERT INTO group_members (group_id, user_id, created_at) VALUES (?1, ?2, ?3)",
                &case.group,
            ),
        ] {
            sqlx::query(sql)
                .bind(parent)
                .bind(user_id)
                .bind(chrono::Utc::now())
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }

    async fn insert_course_manager(&self, course: &str, user_id: &str) {
        sqlx::query(
            "INSERT INTO course_staff (course_id, user_id, manager, created_at) VALUES (?1, ?2, 1, ?3)",
        )
        .bind(course)
        .bind(user_id)
        .bind(chrono::Utc::now())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn both_roles(&self) -> BothRoles {
        let admin = self.login(ADMIN).await;
        let teacher = self.login(TEACHER).await;
        let id = self
            .new_user(&admin, "ambos@quantify.local", "docente")
            .await;
        let teaches = self.role_course(&teacher).await;
        let studies = self.role_course(&teacher).await;
        self.insert_course_manager(&teaches.course, &id).await;
        self.insert_member(&studies, &id).await;
        BothRoles {
            session: self.login(("ambos@quantify.local", "clave-segura")).await,
            id,
            teaches,
            studies,
        }
    }

    async fn staff_routes_answer(
        &self,
        session: &Session,
        case: &RoleCourse,
        spare: &str,
        expected: StatusCode,
    ) {
        for (method, uri, body) in staff_routes(case, spare) {
            let (status, answer) = self.send(method.clone(), &uri, Some(session), body).await;
            assert_eq!(status, expected, "{method} {uri}: {answer}");
        }
    }
}

fn staff_routes(case: &RoleCourse, spare: &str) -> Vec<(Method, String, Option<Value>)> {
    let course = format!("/academic/courses/{}", case.course);
    let group = format!("/academic/groups/{}", case.group);
    let grades = format!("/grades/courses/{}", case.course);
    let practice = format!("{course}/practices/p1-partes");
    let get = |uri: String| (Method::GET, uri, None);
    let post = |uri: String, body: Value| (Method::POST, uri, Some(body));
    let put = |uri: String, body: Value| (Method::PUT, uri, Some(body));
    let delete = |uri: String| (Method::DELETE, uri, None);
    let person = |id: &str| json!({ "user_id": id });
    let instrument =
        json!({ "name": "Cinta", "kind": "analogico", "quantity": "longitud", "unit": "mm" });
    let category = json!({ "kind": "informe", "name": "Informes", "equal_items": false });
    let mut new_category = category.clone();
    new_category["course_id"] = json!(case.course);
    let mut new_instrument = instrument.clone();
    new_instrument["course_id"] = json!(case.course);
    vec![
        post(
            course.clone(),
            json!({ "name": "Física", "term": "2026", "results_published": true }),
        ),
        post(format!("{course}/groups"), json!({ "name": "Grupo nuevo" })),
        post(
            group.clone(),
            json!({ "name": "Grupo 1", "subgroup_count": 4, "group_type": "regular" }),
        ),
        post(format!("{course}/members"), person(spare)),
        post(format!("{group}/members"), person(spare)),
        post(
            format!("{group}/subgroups"),
            json!({ "assignments": [{ "user_id": spare, "subgroup_number": 2 }] }),
        ),
        post(
            format!("{course}/attendance"),
            json!({ "practice_id": "p1-partes", "user_id": spare, "present": true }),
        ),
        post(format!("{group}/members/remove"), person(spare)),
        post(format!("{course}/members/remove"), person(spare)),
        post(
            format!("{course}/practices"),
            json!({ "practice_id": "p1-partes" }),
        ),
        post(format!("{practice}/week"), json!({ "week": "2026-03-02" })),
        post(
            format!("{group}/practices/p1-partes/dates"),
            json!({ "due_date": "2026-03-20" }),
        ),
        get(format!("{group}/practice-dates")),
        get(format!("{practice}/references")),
        post(
            format!("{practice}/references"),
            json!({ "result_id": case.result, "value": 9.8 }),
        ),
        post(
            format!("{practice}/show-reference"),
            json!({ "show": true }),
        ),
        get(format!("{course}/export/libreta.csv")),
        get(format!("{course}/export/entregas.csv")),
        post("/grades/categories".into(), new_category),
        put(format!("/grades/categories/{}", case.category), category),
        post(
            "/grades/components".into(),
            json!({ "category_id": case.category, "name": "Informe 2", "max_points": 10.0, "weight_points": 5.0 }),
        ),
        put(
            format!("/grades/components/{}", case.component),
            json!({ "name": "Informe 1", "max_points": 10.0, "weight_points": 5.0 }),
        ),
        post(
            "/grades/scores".into(),
            json!({ "component_id": case.component, "student_id": case.student, "raw_points": 5.0 }),
        ),
        put(
            format!("{grades}/scale"),
            json!({ "items": [{ "label": "Todo", "min_pct": 0.0 }] }),
        ),
        put(format!("{grades}/outcomes"), json!({ "items": [] })),
        post("/instruments".into(), new_instrument),
        post(format!("/instruments/{}", case.instrument), instrument),
        get(format!("/instruments/export?course_id={}", case.course)),
        post(
            "/instruments/import".into(),
            json!({ "course_id": case.course, "instruments": [] }),
        ),
        delete(format!("/instruments/{}", case.instrument)),
        post(
            format!("/submissions/{}/review", case.submission),
            json!({ "status": "aprobada", "teacher_comment": "" }),
        ),
    ]
}

#[tokio::test]
async fn a_person_is_staff_where_they_teach_and_not_where_they_are_enrolled() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let spare = app.new_student(&admin, "suelto@quantify.local").await;
    let colleague = app
        .new_user(&admin, "colega@quantify.local", "docente")
        .await;
    let staff = |case: &RoleCourse, end: &str| {
        (
            format!("/academic/courses/{}/staff{end}", case.course),
            json!({ "user_id": colleague }),
        )
    };

    app.staff_routes_answer(&person.session, &person.teaches, &spare, StatusCode::OK)
        .await;
    for end in ["", "/remove"] {
        let (uri, body) = staff(&person.teaches, end);
        let (status, answer) = app.post(&uri, &person.session, body).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {answer}");
    }

    for leftover_staff_row in [false, true] {
        if leftover_staff_row {
            app.insert_course_manager(&person.studies.course, &person.id)
                .await;
        }
        app.staff_routes_answer(
            &person.session,
            &person.studies,
            &spare,
            StatusCode::FORBIDDEN,
        )
        .await;
        for end in ["", "/remove"] {
            let (uri, body) = staff(&person.studies, end);
            let (status, answer) = app.post(&uri, &person.session, body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {answer}");
        }
    }
}

#[tokio::test]
async fn an_institute_manager_does_not_manage_the_course_they_take() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let spare = app.new_student(&admin, "suelto@quantify.local").await;
    sqlx::query("DELETE FROM course_staff WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE institute_staff SET manager = 1 WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    for (case, expected) in [
        (&person.studies, StatusCode::FORBIDDEN),
        (&person.teaches, StatusCode::OK),
    ] {
        app.staff_routes_answer(&person.session, case, &spare, expected)
            .await;
        let (status, answer) = app
            .post(
                &format!("/academic/courses/{}/duplicate", case.course),
                &person.session,
                json!({ "name": "Copia", "term": "2027" }),
            )
            .await;
        assert_eq!(status, expected, "{answer}");
    }
}

#[tokio::test]
async fn an_enrolled_admin_is_still_staff() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let case = app.role_course(&teacher).await;
    let spare = app.new_student(&admin, "suelto@quantify.local").await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&case, &admin_id).await;
    app.staff_routes_answer(&admin, &case, &spare, StatusCode::OK)
        .await;
    let (status, answer) = app
        .post(
            &format!("/academic/courses/{}/members/remove", case.course),
            &admin,
            json!({ "user_id": admin_id }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
}

#[tokio::test]
async fn instruments_are_read_by_staff_and_by_enrolled_people() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    app.new_user(&admin, "ajeno@quantify.local", "docente")
        .await;
    let outsider = app.login(("ajeno@quantify.local", "clave-segura")).await;
    for case in [&person.teaches, &person.studies] {
        let uri = format!("/instruments?course_id={}", case.course);
        let (status, list) = app.get(&uri, Some(&person.session)).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert!(list.to_string().contains(&case.instrument));
        let (status, body) = app.get(&uri, Some(&outsider)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"], "no sos docente de este curso");
    }
}

#[tokio::test]
async fn an_enrolled_person_joins_the_staff_only_after_leaving_the_course() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    let uri = format!("/academic/courses/{course}/staff");
    let body = json!({ "user_id": person.id });
    for session in [&admin, &teacher] {
        let (status, answer) = app.post(&uri, session, body.clone()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(
            answer["error"],
            "Esa persona está inscripta como estudiante en este curso. \
             Para agregarla al personal primero hay que darle de baja, y eso solo se puede \
             si no tiene entregas ni notas en el curso."
        );
        assert_eq!(
            db::staff_manager_flag(&app.pool, course, &person.id)
                .await
                .unwrap(),
            None
        );
    }
    let unenroll = format!("/academic/courses/{course}/members/remove");
    sqlx::query(
        "INSERT INTO grade_scores (component_id, student_id, raw_points, updated_at) \
         VALUES (?1, ?2, 5, 'x')",
    )
    .bind(&person.studies.component)
    .bind(&person.id)
    .execute(&app.pool)
    .await
    .unwrap();
    let (status, answer) = app.post(&unenroll, &teacher, body.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        answer["error"],
        "Tiene entregas o notas en el curso: no se puede dar de baja."
    );
    sqlx::query("DELETE FROM grade_scores WHERE student_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.post(&unenroll, &teacher, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, answer) = app.post(&unenroll, &teacher, body.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(answer["error"], "el alumno no está inscripto en el curso");
    for session in [&teacher, &admin] {
        let (status, answer) = app.post(&uri, session, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
}

#[tokio::test]
async fn the_course_someone_takes_gives_them_no_students_nor_management() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let classmate = app.new_student(&admin, "companera@quantify.local").await;
    app.insert_member(&person.studies, &classmate).await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    for institute_manager in [false, true] {
        sqlx::query("UPDATE institute_staff SET manager = ?2 WHERE user_id = ?1")
            .bind(&person.id)
            .bind(institute_manager)
            .execute(&app.pool)
            .await
            .unwrap();
        let (status, users) = app.get("/users", Some(&person.session)).await;
        assert_eq!(status, StatusCode::OK, "{users}");
        assert!(users.to_string().contains(&person.teaches.student));
        assert!(!users.to_string().contains(&classmate));
    }

    let (status, copy) = app
        .post(
            &format!("/academic/courses/{}/duplicate", person.studies.course),
            &admin,
            json!({ "name": "Copia", "term": "2027" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let copied = |user_id: String| {
        let (pool, copy) = (&app.pool, copy["id"].as_str().unwrap());
        async move { db::staff_manager_flag(pool, copy, &user_id).await.unwrap() }
    };
    assert_eq!(copied(person.id.clone()).await, None);
    let teacher = app.user_id(&admin, TEACHER.0).await;
    let source = db::staff_manager_flag(&app.pool, &person.studies.course, &teacher)
        .await
        .unwrap();
    assert!(source.is_some());
    assert_eq!(copied(teacher).await, source);

    for sql in [
        "UPDATE institute_staff SET manager = 0 WHERE user_id = ?1",
        "DELETE FROM course_staff WHERE user_id = ?1 AND course_id NOT IN \
         (SELECT course_id FROM course_members WHERE user_id = ?1)",
    ] {
        sqlx::query(sql)
            .bind(&person.id)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    let (status, _) = app.get("/users", Some(&person.session)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_institute_manager_is_told_why_they_cannot_duplicate_the_course_they_take() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let duplicate = |course: &str| {
        let uri = format!("/academic/courses/{course}/duplicate");
        let (app, session) = (&app, &person.session);
        async move {
            app.post(&uri, session, json!({ "name": "Copia", "term": "2027" }))
                .await
        }
    };
    let (status, answer) = duplicate(&person.teaches.course).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        text(&answer),
        "solo quien administra el instituto duplica el curso"
    );
    person.manages_the_institute(&app).await;
    let (status, answer) = duplicate(&person.studies.course).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        text(&answer),
        "Estás inscripto en este curso: lo tiene que duplicar otra persona que administre el \
         instituto o un admin."
    );
    let (status, answer) = duplicate(&person.teaches.course).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn managing_a_course_does_not_open_the_practices_of_the_institute_where_someone_studies() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    let (status, other) = app
        .post("/academic/institutes", &admin, json!({ "name": "Química" }))
        .await;
    assert_eq!(status, StatusCode::OK, "{other}");
    sqlx::query("UPDATE courses SET institute_id = ?2 WHERE id = ?1")
        .bind(&person.teaches.course)
        .bind(other["id"].as_str().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();

    let new_practice = json!({ "name": "Nueva", "analysis_kind": "estadistico" });
    let (status, own) = app
        .post("/practices", &person.session, new_practice.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["institute_id"], other["id"]);
    let (status, _) = app
        .post(
            "/practices?institute_id=instituto",
            &person.session,
            new_practice,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let edit = |id: &str| {
        (
            format!("/practices/{id}"),
            json!({ "name": "Otro nombre", "description": "" }),
        )
    };
    let (uri, body) = edit(own["id"].as_str().unwrap());
    let (status, answer) = app.post(&uri, &person.session, body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (uri, body) = edit("p1-partes");
    let (status, answer) = app.post(&uri, &person.session, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    let (status, _) = app
        .upload(&person.session, "p1-partes", "guia.pdf", b"%PDF-1.4")
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.post(&uri, &person.session, body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn leaving_a_course_does_not_bring_back_an_old_staff_row() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let chief_id = app.new_user(&admin, "jefe@quantify.local", "docente").await;
    sqlx::query("UPDATE institute_staff SET manager = 1 WHERE user_id = ?1")
        .bind(&chief_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let chief = app.login(("jefe@quantify.local", "clave-segura")).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    let uri = format!("/academic/courses/{course}/members/remove");
    let body = json!({ "user_id": person.id });
    let flag = |course: &str| {
        let (pool, course, id) = (app.pool.clone(), course.to_string(), person.id.clone());
        async move { db::staff_manager_flag(&pool, &course, &id).await.unwrap() }
    };

    app.insert_course_manager(course, &person.id).await;
    let (status, answer) = app.post(&uri, &teacher, body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(
        answer["error"],
        "solo un admin quita a quien administra el curso"
    );
    assert_eq!(flag(course).await, Some(true));
    let kept: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM course_members WHERE course_id = ?1 AND user_id = ?3), \
         (SELECT COUNT(*) FROM group_members WHERE group_id = ?2 AND user_id = ?3)",
    )
    .bind(course)
    .bind(&person.studies.group)
    .bind(&person.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(kept, (1, 1));

    for (session, manager) in [(&admin, true), (&chief, true), (&teacher, false)] {
        sqlx::query("DELETE FROM course_staff WHERE course_id = ?1 AND user_id = ?2")
            .bind(course)
            .bind(&person.id)
            .execute(&app.pool)
            .await
            .unwrap();
        app.insert_course_manager(course, &person.id).await;
        sqlx::query("UPDATE course_staff SET manager = ?3 WHERE course_id = ?1 AND user_id = ?2")
            .bind(course)
            .bind(&person.id)
            .bind(manager)
            .execute(&app.pool)
            .await
            .unwrap();
        let (status, answer) = app.post(&uri, session, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(flag(course).await, None);
        assert_eq!(flag(&person.teaches.course).await, Some(true));
        let (status, _) = app
            .get(
                &format!("/academic/groups/{}/practice-dates", person.studies.group),
                Some(&person.session),
            )
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        app.insert_member(&person.studies, &person.id).await;
    }

    app.insert_course_manager(course, &person.id).await;
    sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.post(&uri, &teacher, body).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
}

#[tokio::test]
async fn the_staff_list_leaves_out_whoever_is_enrolled_in_the_course() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher_id = app.user_id(&admin, TEACHER.0).await;
    let person = app.both_roles().await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    let (status, context) = app.get("/academic/context", Some(&admin)).await;
    assert_eq!(status, StatusCode::OK);
    let staff = |course: &str| {
        let courses = context["courses"].as_array().unwrap();
        let listed = courses.iter().find(|c| c["id"] == course).unwrap();
        let mut ids: Vec<_> = listed["staff"]
            .as_array()
            .unwrap()
            .iter()
            .map(|member| member["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    };
    let mut both = vec![teacher_id.clone(), person.id.clone()];
    both.sort();
    assert_eq!(staff(&person.teaches.course), both);
    assert_eq!(staff(&person.studies.course), [teacher_id]);
}

const DRAFT_COMMENT: &str = "borrador del docente";

impl BothRoles {
    async fn as_student_in_subgroup(app: &TestApp, number: i64) -> (Self, Session) {
        let person = app.both_roles().await;
        let teacher = app.login(TEACHER).await;
        let (status, answer) = app
            .post(
                &format!("/academic/groups/{}/subgroups", person.studies.group),
                &teacher,
                json!({ "assignments": [{ "user_id": person.id, "subgroup_number": number }] }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        (person, teacher)
    }
}

impl TestApp {
    async fn submitted(&self, session: &Session, case: &RoleCourse, number: i64) -> Value {
        let (status, created) = self
            .submit_form(session, &case.course, &case.group, number)
            .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        created
    }

    async fn reviewed(&self, teacher: &Session, id: &str, state: &str, visible: bool) {
        let (status, answer) = self
            .post(
                &format!("/submissions/{id}/review"),
                teacher,
                json!({ "status": state, "teacher_comment": DRAFT_COMMENT, "results_visible": visible }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        sqlx::query("UPDATE submissions SET score = 7 WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn past_due(&self, teacher: &Session, case: &RoleCourse) {
        let (status, answer) = self
            .post(
                &format!("/academic/groups/{}/practices/p1-partes/dates", case.group),
                teacher,
                json!({ "due_date": "2020-03-20" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    async fn compared_result(&self, teacher: &Session) {
        let (_, definition) = self
            .get("/practices/p1-partes/definition", Some(teacher))
            .await;
        let section = definition["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["quantities"].as_array().unwrap().contains(&json!("T1")))
            .unwrap()["id"]
            .clone();
        let (status, answer) = self
            .post(
                "/practices/p1-partes/results",
                teacher,
                json!({ "symbol": "T_t", "name": "T teórico", "unit": "s", "formula": "5", "compare_with": "T1", "section_id": section }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    async fn publish_draft(&self, teacher: &Session) {
        let (_, draft) = self
            .get("/practices/p1-partes/draft-changes", Some(teacher))
            .await;
        let (status, answer) = self
            .post(
                "/practices/p1-partes/versions",
                teacher,
                json!({ "expected_fingerprint": draft["fingerprint"] }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
}

fn text(value: &Value) -> String {
    value["error"].as_str().unwrap_or_default().to_string()
}

#[tokio::test]
async fn a_teacher_submits_as_a_student_only_in_the_course_they_take() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let (studies, teaches) = (&person.studies, &person.teaches);
    let submit = |case: &RoleCourse, number| {
        let (course, group) = (case.course.clone(), case.group.clone());
        let (app, session) = (&app, &person.session);
        async move { app.submit_form(session, &course, &group, number).await }
    };

    let (status, answer) = submit(studies, 3).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        text(&answer).starts_with("Tu subgrupo asignado para esta práctica es el 2, no el 3."),
        "{answer}"
    );

    app.past_due(&teacher, studies).await;
    app.past_due(&teacher, teaches).await;
    let late = "El plazo de entrega de esta práctica venció el 20/03/2020.";
    let (status, answer) = submit(studies, 2).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(text(&answer), late);
    for (case, expected) in [(studies, json!(late)), (teaches, json!(null))] {
        let (status, existing) = app
            .get(
                &format!(
                    "/submissions/existing?practice_id=p1-partes&group_id={}&subgroup_number=1",
                    case.group
                ),
                Some(&person.session),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{existing}");
        assert_eq!(existing["late"], expected);
        assert_eq!(existing["is_member"], false);
    }
    let own = app.submitted(&person.session, teaches, 3).await;
    assert!(own["analysis"].is_object(), "{own}");
    assert_eq!(own["can_attach"], false);

    sqlx::query("DELETE FROM group_practice_dates")
        .execute(&app.pool)
        .await
        .unwrap();
    let created = app.submitted(&person.session, studies, 2).await;
    assert_eq!(created["analysis"], json!(null));
    assert_eq!(created["can_attach"], true);
    let id = created["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}");
    let edit = json!({ "measurements": measurements_input(&created["measurements"]) });
    let (status, edited) = app
        .post(&format!("{uri}/edit"), &person.session, edit.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["analysis"], json!(null));

    app.past_due(&teacher, studies).await;
    let (status, detail) = app.get(&uri, Some(&person.session)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["late"], late);
    assert_eq!(detail["can_edit"], false);
    for (status, answer) in [
        app.post(&format!("{uri}/edit"), &person.session, edit)
            .await,
        app.post(
            &format!("{uri}/student-results"),
            &person.session,
            json!({ "results": [] }),
        )
        .await,
        app.upload_to(&person.session, &format!("{uri}/files"), "a.pdf", b"x")
            .await,
        app.delete(&uri, &person.session).await,
    ] {
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(text(&answer), late);
    }
    sqlx::query("DELETE FROM group_practice_dates")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.delete(&uri, &person.session).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn a_teacher_sees_their_own_report_as_any_student() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let session = &person.session;
    app.compared_result(&teacher).await;
    app.publish_draft(&teacher).await;
    let created = app.submitted(session, &person.studies, 2).await;
    let id = created["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}");
    let results = json!({ "results": [] });

    app.reviewed(&teacher, id, "pendiente", false).await;
    let (status, detail) = app.get(&uri, Some(session)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    for hidden in ["analysis", "score", "teacher_comment", "reviewed_at"] {
        assert_eq!(detail[hidden], json!(null), "{hidden}");
    }
    assert_eq!(detail["references"], json!({}));
    let (status, saved) = app
        .post(&format!("{uri}/student-results"), session, results.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["analysis"], json!(null));
    assert_eq!(saved["score"], json!(null));

    let files = format!("{uri}/files");
    let (status, file) = app.upload_to(session, &files, "informe.pdf", b"x").await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let file_id = file["id"].as_str().unwrap();
    let (status, listed) = app.get(&files, Some(session)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["id"], file_id);
    assert_eq!(app.download(session, file_id).await.0, StatusCode::OK);
    let (status, answer) = app.delete(&format!("{files}/{file_id}"), session).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    app.reviewed(&teacher, id, "aprobada", true).await;
    let (_, detail) = app.get(&uri, Some(session)).await;
    assert!(detail["analysis"].is_object(), "{detail}");
    assert_eq!(compatibility_sections(&detail["analysis"]), 0);
    assert_eq!(detail["score"], json!(null));
    assert_eq!(detail["teacher_comment"], DRAFT_COMMENT);
    let (status, answer) = app
        .post(&format!("{uri}/student-results"), session, results)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");

    let taught = app.submitted(session, &person.teaches, 3).await;
    assert_eq!(compatibility_sections(&taught["analysis"]), 1);
    for (submission, sections) in [(&created, 0), (&taught, 1)] {
        let body = json!({
            "measurements": measurements_input(&submission["measurements"]),
            "submission_id": submission["id"],
        });
        let (status, analysis) = app
            .post(
                "/practices/p1-partes/analyze-preview",
                session,
                body.clone(),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{analysis}");
        assert_eq!(compatibility_sections(&analysis), sections);
        let (status, rows) = app
            .post("/practices/p1-partes/live-values", session, body)
            .await;
        assert_eq!(status, StatusCode::OK, "{rows}");
    }
}

#[tokio::test]
async fn a_teacher_opens_every_report_where_they_teach_and_only_theirs_where_they_study() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let teacher = app.login(TEACHER).await;
    let student = app.login(STUDENT).await;
    let session = &person.session;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;

    for (case, staff) in [(&person.teaches, true), (&person.studies, false)] {
        let id = &case.submission;
        let uri = format!("/submissions/{id}");
        let (status, file) = app
            .upload_to(&student, &format!("{uri}/files"), "a.pdf", b"x")
            .await;
        assert_eq!(status, StatusCode::OK, "{file}");
        app.reviewed(&teacher, id, "pendiente", false).await;
        let (_, seen_by_teacher) = app.get(&uri, Some(&teacher)).await;
        let measurements = measurements_input(&seen_by_teacher["measurements"]);
        let allowed = if staff {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };

        let (status, detail) = app.get(&uri, Some(session)).await;
        assert_eq!(status, allowed, "{detail}");
        if staff {
            assert_eq!(detail, seen_by_teacher);
            assert_eq!(detail["score"], 7.0);
            assert!(detail["analysis"].is_object());
        }
        for end in ["definition", "files", "members"] {
            let (status, answer) = app.get(&format!("{uri}/{end}"), Some(session)).await;
            assert_eq!(status, allowed, "{end}: {answer}");
        }
        let (status, _, _) = app.download(session, file["id"].as_str().unwrap()).await;
        assert_eq!(
            status,
            if staff {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            }
        );
        let (status, answer) = app
            .upload_to(session, &format!("{uri}/files"), "b.pdf", b"x")
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            text(&answer),
            "Solo los integrantes de la entrega pueden modificar sus adjuntos."
        );
        let (_, list) = app.get("/submissions", Some(session)).await;
        for item in list.as_array().unwrap() {
            if item["course_id"] == case.course.as_str() {
                assert_eq!(item["score"], if staff { json!(7.0) } else { json!(null) });
            }
        }
        for (end, body) in [
            ("edit", json!({ "measurements": measurements })),
            ("student-results", json!({ "results": [] })),
            (
                "review",
                json!({ "status": "pendiente", "teacher_comment": "" }),
            ),
        ] {
            let (status, answer) = app.post(&format!("{uri}/{end}"), session, body).await;
            assert_eq!(status, allowed, "{end}: {answer}");
        }
        let (status, answer) = app.delete(&uri, session).await;
        assert_eq!(status, allowed, "{answer}");
    }
}

#[tokio::test]
async fn an_enrolled_teacher_accepts_an_invitation_without_seeing_the_teacher_data() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let id = &person.studies.submission;
    app.reviewed(&teacher, id, "pendiente", false).await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    for institute_manager in [false, true] {
        sqlx::query("UPDATE institute_staff SET manager = ?2 WHERE user_id = ?1")
            .bind(&person.id)
            .bind(institute_manager)
            .execute(&app.pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT OR REPLACE INTO report_members (submission_id, user_id, role, status, invited_at) \
             VALUES (?1, ?2, 'member', 'pending', ?3)",
        )
        .bind(id)
        .bind(&person.id)
        .bind(chrono::Utc::now())
        .execute(&app.pool)
        .await
        .unwrap();
        let uri = format!("/submissions/{id}");
        let (status, answer) = app.get(&uri, Some(&person.session)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
        let (status, accepted) = app
            .post(&format!("{uri}/accept"), &person.session, json!({}))
            .await;
        assert_eq!(status, StatusCode::OK, "{accepted}");
        let (status, detail) = app.get(&uri, Some(&person.session)).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        for seen in [&accepted, &detail] {
            for hidden in ["analysis", "score", "teacher_comment"] {
                assert_eq!(seen[hidden], json!(null), "{hidden}");
            }
            assert_eq!(seen["references"], json!({}));
            assert_eq!(seen["can_attach"], true);
        }
    }
}

#[tokio::test]
async fn old_staff_rows_do_not_stop_an_enrolled_person_from_submitting() {
    let app = TestApp::new().await;
    let (person, _) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let submits_as_student = || async {
        let (status, answer) = app
            .submit_form(
                &person.session,
                &person.studies.course,
                &person.studies.group,
                3,
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        let created = app.submitted(&person.session, &person.studies, 2).await;
        assert_eq!(created["analysis"], json!(null));
        let uri = format!("/submissions/{}", created["id"].as_str().unwrap());
        let (status, detail) = app.get(&uri, Some(&person.session)).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["analysis"], json!(null));
        let (status, answer) = app.delete(&uri, &person.session).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    };
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    submits_as_student().await;
    sqlx::query("DELETE FROM course_staff WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE institute_staff SET manager = 1 WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    submits_as_student().await;
}

#[tokio::test]
async fn an_enrolled_teacher_gets_the_published_practice_of_another_institute() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let admin = app.login(ADMIN).await;
    let session = &person.session;
    app.compared_result(&teacher).await;
    let (status, file) = app.upload(&teacher, "p1-partes", "guia.pdf", b"x").await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let (_, other) = app
        .post("/academic/institutes", &admin, json!({ "name": "Química" }))
        .await;
    sqlx::query("UPDATE practices SET institute_id = ?1")
        .bind(other["id"].as_str().unwrap())
        .execute(&app.pool)
        .await
        .unwrap();

    let uri = "/practices/p1-partes";
    let symbols = |definition: &Value| definition["results"].to_string().contains("T_t");
    let (_, draft) = app.get(&format!("{uri}/definition"), Some(&admin)).await;
    assert!(symbols(&draft));
    for query in ["", "?published=true"] {
        let (status, seen) = app
            .get(&format!("{uri}/definition{query}"), Some(session))
            .await;
        assert_eq!(status, StatusCode::OK, "{seen}");
        assert!(!symbols(&seen));
        assert!(seen.get("formula_scopes").is_none());
    }
    for end in ["analyze-preview", "live-values"] {
        for (draft, expected) in [(false, StatusCode::OK), (true, StatusCode::FORBIDDEN)] {
            let (status, answer) = app
                .post(
                    &format!("{uri}/{end}"),
                    session,
                    json!({ "measurements": [], "draft": draft }),
                )
                .await;
            assert_eq!(status, expected, "{end}: {answer}");
        }
    }
    let (status, _) = app
        .get(&format!("{uri}/draft-changes"), Some(session))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, listed) = app.get(&format!("{uri}/files"), Some(session)).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let (status, _, _) = app.download(session, file["id"].as_str().unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    app.submitted(session, &person.studies, 2).await;

    let (status, _) = app
        .get("/practices/p3-relajacion/definition", Some(session))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    sqlx::query("UPDATE practices SET status = 'borrador' WHERE id = 'p1-partes'")
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, _) = app.get(&format!("{uri}/definition"), Some(session)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_subgroup_is_named_and_picked_with_the_role_of_the_course() {
    let app = TestApp::new().await;
    let (person, _) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let admin = app.login(ADMIN).await;
    app.new_user(&admin, "ajeno@quantify.local", "docente")
        .await;
    let outsider = app.login(("ajeno@quantify.local", "clave-segura")).await;
    let only_members = "solo los integrantes del subgrupo o el docente pueden ponerle nombre";
    for (session, case, number, expected) in [
        (&person.session, &person.studies, 2, None),
        (&person.session, &person.studies, 1, Some(only_members)),
        (&person.session, &person.teaches, 1, None),
        (
            &outsider,
            &person.studies,
            1,
            Some("no sos docente de este curso"),
        ),
    ] {
        let (status, answer) = app
            .post(
                &format!("/academic/groups/{}/subgroups/{number}/name", case.group),
                session,
                json!({ "name": "Los péndulos" }),
            )
            .await;
        match expected {
            None => assert_eq!(status, StatusCode::OK, "{answer}"),
            Some(message) => {
                assert_eq!(status, StatusCode::FORBIDDEN);
                assert_eq!(text(&answer), message);
            }
        }
    }

    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&person.studies, &admin_id).await;
    sqlx::query("UPDATE group_members SET subgroup_number = NULL WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    for (session, expected) in [
        (&person.session, StatusCode::OK),
        (&admin, StatusCode::FORBIDDEN),
    ] {
        let (status, answer) = app
            .post(
                &format!(
                    "/academic/groups/{}/practice-subgroup",
                    person.studies.group
                ),
                session,
                json!({ "practice_id": "p1-partes", "subgroup_number": 3 }),
            )
            .await;
        assert_eq!(status, expected, "{answer}");
    }
}

#[tokio::test]
async fn a_submission_without_course_opens_only_for_its_students_and_the_admin() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let (admin, student) = (app.login(ADMIN).await, app.login(STUDENT).await);
    sqlx::query("UPDATE submissions SET course_id = NULL, group_id = NULL")
        .execute(&app.pool)
        .await
        .unwrap();
    for case in [&person.teaches, &person.studies] {
        let uri = format!("/submissions/{}", case.submission);
        for (session, expected) in [
            (&admin, StatusCode::OK),
            (&student, StatusCode::OK),
            (&person.session, StatusCode::NOT_FOUND),
        ] {
            let (status, answer) = app.get(&uri, Some(session)).await;
            assert_eq!(status, expected, "{answer}");
            if expected == StatusCode::OK {
                assert_eq!(
                    answer["analysis"].is_null(),
                    std::ptr::eq(session, &student)
                );
            }
        }
    }
}

#[tokio::test]
async fn a_draft_preview_with_a_submission_uses_the_role_of_its_course() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    app.compared_result(&teacher).await;
    let own = app.submitted(&person.session, &person.studies, 2).await;
    let measurements = measurements_input(&own["measurements"]);
    let own = own["id"].as_str().unwrap();
    let foreign = &person.studies.submission;
    let taught = &person.teaches.submission;
    let no_access = "no tenes acceso a esta entrega";
    let missing = "entrega no encontrada";
    for (session, submission, draft, refused) in [
        (
            &person.session,
            own,
            true,
            Some((StatusCode::FORBIDDEN, "se requiere rol docente")),
        ),
        (&person.session, own, false, None),
        (
            &person.session,
            foreign,
            true,
            Some((StatusCode::FORBIDDEN, no_access)),
        ),
        (
            &person.session,
            foreign,
            false,
            Some((StatusCode::FORBIDDEN, no_access)),
        ),
        (
            &person.session,
            "no-existe",
            true,
            Some((StatusCode::NOT_FOUND, missing)),
        ),
        (
            &person.session,
            "no-existe",
            false,
            Some((StatusCode::NOT_FOUND, missing)),
        ),
        (&person.session, taught, true, None),
        (&teacher, foreign, true, None),
    ] {
        for end in ["analyze-preview", "live-values"] {
            let (status, answer) = app
                .post(
                    &format!("/practices/p1-partes/{end}"),
                    session,
                    json!({ "measurements": measurements, "submission_id": submission, "draft": draft }),
                )
                .await;
            match refused {
                Some((expected, message)) => {
                    assert_eq!(status, expected, "{end} {submission} {draft}: {answer}");
                    assert_eq!(text(&answer), message);
                }
                None => {
                    assert_eq!(
                        status,
                        StatusCode::OK,
                        "{end} {submission} {draft}: {answer}"
                    );
                    if end == "analyze-preview" {
                        assert_eq!(compatibility_sections(&answer), draft as usize, "{answer}");
                    }
                }
            }
        }
    }
    let (status, answer) = app
        .post(
            "/practices/p3-relajacion/analyze-preview",
            &teacher,
            json!({ "measurements": [], "submission_id": taught, "draft": true }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
}

const ENROLLED: &str = "ambos@quantify.local";

impl BothRoles {
    async fn becomes(&self, app: &TestApp, role: &str) {
        sqlx::query("UPDATE users SET role = ?2 WHERE id = ?1")
            .bind(&self.id)
            .bind(role)
            .execute(&app.pool)
            .await
            .unwrap();
    }

    async fn manages_the_institute(&self, app: &TestApp) {
        sqlx::query("UPDATE institute_staff SET manager = 1 WHERE user_id = ?1")
            .bind(&self.id)
            .execute(&app.pool)
            .await
            .unwrap();
    }

    async fn seen_in_studies(&self, app: &TestApp, teacher: &Session) -> [bool; 4] {
        let case = &self.studies;
        let (_, context) = app.get("/academic/context", Some(teacher)).await;
        let course = context["courses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == case.course.as_str())
            .unwrap()
            .clone();
        let book = app.gradebook(teacher, &case.course).await;
        let (_, exported) = app
            .get(
                &format!("/academic/courses/{}/export/libreta.csv", case.course),
                Some(teacher),
            )
            .await;
        let has = |list: &Value| {
            list.as_array().unwrap().iter().any(|item| {
                item["id"] == self.id.as_str() || item["student"]["id"] == self.id.as_str()
            })
        };
        let group = course["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == case.group.as_str())
            .unwrap();
        [
            has(&course["members"]),
            has(&group["members"]),
            has(&book["students"]),
            exported.as_str().unwrap().contains(ENROLLED),
        ]
    }

    async fn rows(&self, app: &TestApp) -> Vec<i64> {
        let mut counts = Vec::new();
        for table in [
            "course_members",
            "group_members",
            "report_members",
            "practice_subgroup_assignments",
            "attendance_overrides",
        ] {
            counts.push(
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                    "SELECT COUNT(*) FROM {table} WHERE user_id = ?1"
                )))
                .bind(&self.id)
                .fetch_one(&app.pool)
                .await
                .unwrap(),
            );
        }
        counts.push(
            sqlx::query_scalar("SELECT COUNT(*) FROM grade_scores WHERE student_id = ?1")
                .bind(&self.id)
                .fetch_one(&app.pool)
                .await
                .unwrap(),
        );
        counts
    }
}

impl TestApp {
    async fn classmate(
        &self,
        teacher: &Session,
        case: &RoleCourse,
        email: &str,
        number: i64,
    ) -> (Session, String) {
        let id = self.new_student(teacher, email).await;
        self.insert_member(case, &id).await;
        self.put_in_subgroup(teacher, case, &id, number).await;
        (self.login((email, "clave-segura")).await, id)
    }

    async fn put_in_subgroup(&self, teacher: &Session, case: &RoleCourse, id: &str, number: i64) {
        let (status, answer) = self
            .post(
                &format!("/academic/groups/{}/subgroups", case.group),
                teacher,
                json!({ "assignments": [{ "user_id": id, "subgroup_number": number }] }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    async fn link_report_item(&self, teacher: &Session, case: &RoleCourse) {
        let (status, answer) = self
            .put(
                &format!("/grades/components/{}", case.component),
                teacher,
                json!({ "name": "Informe 1", "max_points": 10.0, "weight_points": 10.0, "practice_id": "p1-partes" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    async fn approve(&self, teacher: &Session, id: &str, score: f64) {
        let (status, answer) = self
            .post(
                &format!("/submissions/{id}/review"),
                teacher,
                json!({ "status": "aprobada", "teacher_comment": "", "score": score }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    async fn member_status(&self, submission: &str, user_id: &str) -> Option<String> {
        sqlx::query_scalar(
            "SELECT status FROM report_members WHERE submission_id = ?1 AND user_id = ?2",
        )
        .bind(submission)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn an_enrolled_teacher_is_graded_and_attends_like_any_student() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    assert_eq!(person.seen_in_studies(&app, &teacher).await, [true; 4]);
    app.link_report_item(&teacher, case).await;
    let created = app.submitted(&person.session, case, 2).await;
    let id = created["id"].as_str().unwrap();
    app.approve(&teacher, id, 8.0).await;

    let (_, detail) = app
        .get(&format!("/submissions/{id}"), Some(&person.session))
        .await;
    assert_eq!(detail["report_grade"]["raw_points"], 8.0, "{detail}");
    let row = |book: &Value| {
        let students = book["students"].as_array().unwrap();
        students
            .iter()
            .find(|s| s["student"]["id"] == person.id.as_str())
            .unwrap()
            .clone()
    };
    let graded = row(&app.gradebook(&teacher, &case.course).await);
    assert_eq!(graded["scores"][0]["raw_points"], 8.0);
    assert_eq!(graded["scores"][0]["source"], "informe");
    assert_eq!(graded["attendance"][0]["present"], true);

    let (status, cell) = app
        .post(
            &format!("/academic/courses/{}/attendance", case.course),
            &teacher,
            json!({ "practice_id": "p1-partes", "user_id": person.id, "present": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{cell}");
    let corrected = row(&app.gradebook(&teacher, &case.course).await);
    assert_eq!(corrected["attendance"][0]["present"], false);

    for sql in [
        "DELETE FROM group_members WHERE user_id = ?1 AND group_id = ?2",
        "UPDATE users SET default_group_id = NULL WHERE id = ?1 AND ?2 <> ''",
    ] {
        sqlx::query(sql)
            .bind(&person.id)
            .bind(&case.group)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    let (status, answer) = app
        .post(
            &format!("/academic/groups/{}/members", case.group),
            &teacher,
            json!({ "user_id": person.id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let (status, report) = app.import_ods(&teacher, &case.course, false).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert!(report["missing"].to_string().contains(&person.id));
}

#[tokio::test]
async fn an_enrolled_teacher_shares_reports_with_their_subgroup() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, mate_id) = app
        .classmate(&teacher, case, "socio@quantify.local", 2)
        .await;
    let accepts = |id: String| {
        let (app, person, mate) = (&app, &person.session, &mate);
        async move {
            let uri = format!("/submissions/{id}/accept");
            let first = app.post(&uri, person, json!({})).await;
            let second = app.post(&uri, mate, json!({})).await;
            [first.0, second.0]
        }
    };

    for (sender, invited, invited_session) in [
        (&person.session, &mate_id, &mate),
        (&mate, &person.id, &person.session),
    ] {
        let created = app.submitted(sender, case, 2).await;
        let id = created["id"].as_str().unwrap().to_string();
        assert_eq!(
            app.member_status(&id, invited).await.as_deref(),
            Some("pending")
        );
        let (_, pending) = app
            .get("/submissions/invitations", Some(invited_session))
            .await;
        assert_eq!(pending[0]["submission_id"], id.as_str());
        assert_eq!(accepts(id.clone()).await, [StatusCode::OK; 2]);
        let (status, answer) = app
            .submit_form(invited_session, &case.course, &case.group, 2)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            text(&answer).starts_with("Ya estás en otro informe de esta práctica en el curso"),
            "{answer}"
        );
        let (status, answer) = app
            .post(
                &format!("/submissions/{}/members", case.submission),
                &teacher,
                json!({ "user_id": person.id, "force_accept": true }),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            text(&answer),
            "Ya está en otro informe de esta práctica en el curso."
        );
        let (status, answer) = app.delete(&format!("/submissions/{id}"), sender).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
}

#[tokio::test]
async fn a_teacher_adds_and_moves_an_enrolled_teacher_as_a_student() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let uri = format!("/submissions/{}", case.submission);
    let (status, members) = app
        .post(
            &format!("{uri}/members"),
            &teacher,
            json!({ "user_id": person.id, "force_accept": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{members}");
    assert_eq!(
        app.member_status(&case.submission, &person.id)
            .await
            .as_deref(),
        Some("accepted")
    );

    let (_, other) = app
        .post(
            &format!("/academic/courses/{}/groups", case.course),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    let (status, answer) = app
        .post(
            &format!("/academic/groups/{}/members", other["id"].as_str().unwrap()),
            &teacher,
            json!({ "user_id": case.student }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, answer) = app
        .post(
            &format!("{uri}/report"),
            &teacher,
            json!({ "group_id": other["id"], "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        text(&answer),
        format!("Agregá primero al grupo de destino a: {ENROLLED}.")
    );
}

#[tokio::test]
async fn cancelling_a_shared_report_protects_an_enrolled_teacher() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, mate_id) = app
        .classmate(&teacher, case, "socio@quantify.local", 2)
        .await;
    let created = app.submitted(&person.session, case, 2).await;
    let uri = format!("/submissions/{}", created["id"].as_str().unwrap());
    let (status, answer) = app.post(&format!("{uri}/accept"), &mate, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let why = "cambió de subgrupo y el nuevo ya tiene un informe de esta práctica, así que no \
               podría volver a entregar. Consultá con tu docente.";
    for (moved, name, canceller) in [
        (&person.id, ENROLLED, &mate),
        (&mate_id, "socio@quantify.local", &person.session),
    ] {
        for (subgroup, protected) in [(1, true), (2, false)] {
            sqlx::query(
                "UPDATE group_members SET subgroup_number = ?3 WHERE group_id = ?1 AND user_id = ?2",
            )
            .bind(&case.group)
            .bind(moved)
            .bind(subgroup)
            .execute(&app.pool)
            .await
            .unwrap();
            if protected {
                sqlx::query("DELETE FROM practice_subgroup_assignments")
                    .execute(&app.pool)
                    .await
                    .unwrap();
                let (status, answer) = app.delete(&uri, canceller).await;
                assert_eq!(status, StatusCode::BAD_REQUEST);
                assert_eq!(
                    text(&answer),
                    format!("No podés cancelar esta entrega: {name} {why}")
                );
            }
        }
    }

    let enable = |enabled: bool| {
        sqlx::query("UPDATE course_practices SET enabled = ?2 WHERE course_id = ?1")
            .bind(&case.course)
            .bind(enabled)
            .execute(&app.pool)
    };
    enable(false).await.unwrap();
    let (status, answer) = app.delete(&uri, &person.session).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        text(&answer).contains("ya no tenés disponible el curso o la práctica"),
        "{answer}"
    );
    enable(true).await.unwrap();
    let (status, answer) = app.delete(&uri, &person.session).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn the_lists_of_a_teacher_never_include_the_course_they_take() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let (_, classmate) = app
        .classmate(&teacher, &person.studies, "socio@quantify.local", 3)
        .await;
    let own = app.submitted(&person.session, &person.studies, 2).await;
    let own = own["id"].as_str().unwrap();
    for id in [&person.studies.submission, own] {
        app.reviewed(&teacher, id, "aprobada", true).await;
    }
    let hidden = [
        &person.studies.course,
        &person.studies.group,
        &person.studies.submission,
        &person.studies.component,
        &classmate,
        own,
    ];
    let check = |stage: &'static str| {
        let (app, person) = (&app, &person);
        async move {
            for uri in ["/academic/context", "/grades", "/submissions", "/users"] {
                let (status, mut listed) = app.get(uri, Some(&person.session)).await;
                if stage == "docente de A" && uri == "/users" {
                    assert_eq!(status, StatusCode::FORBIDDEN, "{listed}");
                    continue;
                }
                assert_eq!(status, StatusCode::OK, "{listed}");
                if stage != "docente de A" && uri == "/academic/context" {
                    listed["students"] = json!([]);
                }
                let listed = listed.to_string();
                for id in hidden {
                    assert!(!listed.contains(id), "{stage} {uri}: {id}");
                }
                if uri != "/users" {
                    assert!(listed.contains(&person.teaches.course), "{stage} {uri}");
                }
            }
        }
    };
    app.run_for(&person.id, &[PLAIN_STAFF]).await;
    check("docente de A").await;
    app.run_for(
        &person.id,
        &["UPDATE course_staff SET manager = 1 WHERE user_id = ?1"],
    )
    .await;
    check("administra A").await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    check("con una fila vieja de personal en B").await;
    person.manages_the_institute(&app).await;
    check("administra el instituto de B").await;
}

#[tokio::test]
async fn an_old_staff_row_does_not_show_the_drafts_of_another_institute() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    app.insert_course_manager(&person.studies.course, &person.id)
        .await;
    let (_, other) = app
        .post("/academic/institutes", &admin, json!({ "name": "Química" }))
        .await;
    let other = other["id"].as_str().unwrap();
    sqlx::query("UPDATE courses SET institute_id = ?2 WHERE id = ?1")
        .bind(&person.studies.course)
        .bind(other)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, draft) = app
        .post(
            &format!("/practices?institute_id={other}"),
            &admin,
            json!({ "name": "Borrador ajeno", "analysis_kind": "estadistico" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{draft}");
    let definition = format!("/practices/{}/definition", draft["id"].as_str().unwrap());
    let sees = || async {
        let (_, listed) = app.get("/practices", Some(&person.session)).await;
        let (_, context) = app.get("/academic/context", Some(&person.session)).await;
        let (status, _) = app.get(&definition, Some(&person.session)).await;
        [
            listed.to_string().contains("Borrador ajeno"),
            context["institutes"].to_string().contains(other),
            status == StatusCode::OK,
        ]
    };
    assert_eq!(sees().await, [false; 3]);
    sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(sees().await, [true; 3]);
}

#[tokio::test]
async fn an_admin_is_never_a_student_and_their_old_rows_are_kept() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, _) = app
        .classmate(&teacher, case, "socio@quantify.local", 2)
        .await;
    app.link_report_item(&teacher, case).await;
    let shared = app.submitted(&mate, case, 2).await;
    let shared = shared["id"].as_str().unwrap();
    let accept = format!("/submissions/{shared}/accept");
    let attendance = format!("/academic/courses/{}/attendance", case.course);
    let present = json!({ "practice_id": "p1-partes", "user_id": person.id, "present": true });
    let (status, _) = app.post(&accept, &person.session, json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.post(&attendance, &teacher, present.clone()).await;
    assert_eq!(status, StatusCode::OK);
    app.approve(&teacher, shared, 8.0).await;
    assert_eq!(person.seen_in_studies(&app, &teacher).await, [true; 4]);
    let before = person.rows(&app).await;
    assert_eq!(before[5], 1);

    person.becomes(&app, "admin").await;
    assert_eq!(person.seen_in_studies(&app, &teacher).await, [false; 4]);
    app.approve(&teacher, shared, 9.0).await;
    let score: f64 =
        sqlx::query_scalar("SELECT raw_points FROM grade_scores WHERE student_id = ?1")
            .bind(&person.id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(score, 9.0);
    let someone = json!({ "user_id": person.id });
    for (uri, body, expected, message) in [
        (
            attendance.clone(),
            present,
            StatusCode::BAD_REQUEST,
            "Ese alumno no está inscripto en el curso.",
        ),
        (
            "/grades/scores".into(),
            json!({ "component_id": case.component, "student_id": person.id, "raw_points": 5.0 }),
            StatusCode::BAD_REQUEST,
            "el estudiante no esta inscripto en el curso",
        ),
        (
            "/grades/scores".into(),
            json!({ "component_id": case.component, "student_id": person.id, "raw_points": null }),
            StatusCode::BAD_REQUEST,
            "el estudiante no esta inscripto en el curso",
        ),
        (
            format!("/academic/courses/{}/members", case.course),
            someone.clone(),
            StatusCode::BAD_REQUEST,
            ADMIN_NOT_ENROLLED,
        ),
        (
            format!("/academic/groups/{}/members", case.group),
            someone.clone(),
            StatusCode::NOT_FOUND,
            "estudiante no encontrado",
        ),
        (
            format!("/submissions/{}/members", case.submission),
            someone,
            StatusCode::NOT_FOUND,
            "estudiante no encontrado",
        ),
        (
            format!("/academic/groups/{}/subgroups", case.group),
            json!({ "assignments": [{ "user_id": person.id, "subgroup_number": 3 }] }),
            StatusCode::BAD_REQUEST,
            "Hay un estudiante en la lista que no es integrante del grupo.",
        ),
    ] {
        let (status, answer) = app.post(&uri, &teacher, body).await;
        assert_eq!(status, expected, "{uri}: {answer}");
        assert_eq!(text(&answer), message, "{uri}");
    }
    assert_eq!(person.rows(&app).await, before);

    person.becomes(&app, "docente").await;
    assert_eq!(person.seen_in_studies(&app, &teacher).await, [true; 4]);
}

#[tokio::test]
async fn a_review_made_while_someone_is_admin_reaches_their_grade() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    app.link_report_item(&teacher, case).await;
    let own = app.submitted(&person.session, case, 2).await;
    let review = format!("/submissions/{}/review", own["id"].as_str().unwrap());
    for (state, score, expected) in [
        ("aprobada", 5.0, json!(5.0)),
        ("observada", 8.0, json!(null)),
    ] {
        app.approve(&teacher, own["id"].as_str().unwrap(), 8.0)
            .await;
        person.becomes(&app, "admin").await;
        let (status, answer) = app
            .post(
                &review,
                &teacher,
                json!({ "status": state, "teacher_comment": "", "score": score }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert_eq!(person.seen_in_studies(&app, &teacher).await, [false; 4]);

        person.becomes(&app, "estudiante").await;
        let book = app.gradebook(&teacher, &case.course).await;
        let row = book["students"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["student"]["id"] == person.id.as_str())
            .unwrap();
        assert_eq!(row["scores"][0]["raw_points"], expected, "{state}: {row}");
    }
}

#[tokio::test]
async fn clearing_a_grade_still_works_for_someone_no_longer_enrolled() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let score = |points: Value| json!({ "component_id": case.component, "student_id": person.id, "raw_points": points });
    let (status, answer) = app
        .post("/grades/scores", &teacher, score(json!(5.0)))
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    app.run_for(
        &person.id,
        &["DELETE FROM course_members WHERE user_id = ?1"],
    )
    .await;
    let (status, answer) = app
        .post("/grades/scores", &teacher, score(json!(null)))
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(person.rows(&app).await[5], 0);
}

#[tokio::test]
async fn an_admin_gets_no_invitations_and_cannot_accept_an_old_one() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, _) = app
        .classmate(&teacher, case, "socio@quantify.local", 2)
        .await;
    let invited = app.submitted(&mate, case, 2).await;
    let id = invited["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}");
    person.becomes(&app, "admin").await;

    let (_, pending) = app
        .get("/submissions/invitations", Some(&person.session))
        .await;
    assert_eq!(pending, json!([]));
    let (_, existing) = app
        .get(
            &format!(
                "/submissions/existing?practice_id=p1-partes&group_id={}&subgroup_number=2",
                case.group
            ),
            Some(&person.session),
        )
        .await;
    assert_eq!(existing["can_accept"], false, "{existing}");
    let (status, answer) = app
        .post(&format!("{uri}/accept"), &person.session, json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(text(&answer), "No tenés una invitación para este informe.");
    assert_eq!(
        app.member_status(id, &person.id).await.as_deref(),
        Some("pending")
    );

    let (status, answer) = app.delete(&uri, &mate).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let again = app.submitted(&mate, case, 2).await;
    assert_eq!(
        app.member_status(again["id"].as_str().unwrap(), &person.id)
            .await,
        None
    );
}

impl BothRoles {
    async fn leaves_the_staff(&self, app: &TestApp) {
        app.run_for(&self.id, &[NO_STAFF, NO_INSTITUTE]).await;
    }
}

#[tokio::test]
async fn a_former_teacher_has_no_access_to_the_report_they_submitted() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let teacher = app.login(TEACHER).await;
    let case = &person.teaches;
    let session = &person.session;
    let own = app.submitted(session, case, 3).await;
    let id = own["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}");
    let files = format!("{uri}/files");
    app.insert_member(case, &person.id).await;
    let (status, file) = app.upload_to(session, &files, "informe.pdf", b"x").await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let file_id = file["id"].as_str().unwrap();
    for sql in [
        "DELETE FROM course_members WHERE user_id = ?1 AND course_id = ?2",
        "DELETE FROM group_members WHERE user_id = ?1 AND ?2 <> ''",
    ] {
        sqlx::query(sql)
            .bind(&person.id)
            .bind(&case.course)
            .execute(&app.pool)
            .await
            .unwrap();
    }
    person.leaves_the_staff(&app).await;
    let (_, before) = app.get(&uri, Some(&teacher)).await;

    let measurements = measurements_input(&own["measurements"]);
    let preview = json!({ "measurements": measurements, "submission_id": id });
    let no_access = "no tenes acceso a esta entrega";
    let not_member = "Solo los integrantes de la entrega pueden modificar sus adjuntos.";
    let get = |uri: String| (Method::GET, uri, None);
    let post = |uri: String, body: Value| (Method::POST, uri, Some(body));
    for ((method, uri, body), message) in [
        (get(uri.clone()), no_access),
        (get(format!("{uri}/definition")), no_access),
        (get(files.clone()), no_access),
        (
            post(
                "/practices/p1-partes/analyze-preview".into(),
                preview.clone(),
            ),
            no_access,
        ),
        (
            post("/practices/p1-partes/live-values".into(), preview),
            no_access,
        ),
        (
            post(format!("{uri}/student-results"), json!({ "results": [] })),
            no_access,
        ),
        (
            post(
                format!("{uri}/edit"),
                json!({ "measurements": measurements }),
            ),
            "Solo podés editar entregas de las que sos miembro.",
        ),
        (
            (Method::DELETE, uri.clone(), None),
            "Solo podés cancelar entregas de las que sos miembro.",
        ),
        (
            (Method::DELETE, format!("{files}/{file_id}"), None),
            not_member,
        ),
        (
            post(format!("{uri}/accept"), json!({})),
            "No tenés una invitación para este informe.",
        ),
    ] {
        let (status, answer) = app.send(method.clone(), &uri, Some(session), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {answer}");
        assert_eq!(text(&answer), message, "{method} {uri}");
    }
    let (status, answer) = app.upload_to(session, &files, "otro.pdf", b"y").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(text(&answer), not_member);
    assert_eq!(
        app.download(session, file_id).await.0,
        StatusCode::NOT_FOUND
    );

    let (_, after) = app.get(&uri, Some(&teacher)).await;
    assert_eq!(after, before);
    let (_, listed) = app.get(&files, Some(&teacher)).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(listed[0]["id"], file_id);
    assert!(app.stored(file_id).exists());

    app.insert_member(case, &person.id).await;
    let (status, detail) = app.get(&uri, Some(session)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["analysis"], json!(null));
}

#[tokio::test]
async fn a_report_shared_with_a_former_teacher_keeps_its_protections() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let teacher = app.login(TEACHER).await;
    let case = &person.teaches;
    let (mate, mate_id) = app.classmate(&teacher, case, MATE, 3).await;
    let shared = app.submitted(&person.session, case, 3).await;
    let id = shared["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}");
    let (status, answer) = app
        .post(
            &format!("{uri}/members"),
            &teacher,
            json!({ "user_id": mate_id, "force_accept": true }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    person.leaves_the_staff(&app).await;

    let (status, answer) = app.delete(&uri, &person.session).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(
        app.member_status(id, &mate_id).await.as_deref(),
        Some("accepted")
    );

    sqlx::query("INSERT INTO group_members (group_id, user_id, subgroup_number, created_at) VALUES (?1, ?2, 1, ?3)")
        .bind(&case.group)
        .bind(&person.id)
        .bind(chrono::Utc::now())
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.delete(&uri, &mate).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(
        text(&answer),
        MATE_NEW_SUBGROUP_REPORTED.replace(MATE, ENROLLED)
    );
    app.run_for(
        &person.id,
        &["DELETE FROM group_members WHERE user_id = ?1"],
    )
    .await;
    let (status, answer) = app.delete(&uri, &mate).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn staff_move_a_report_that_has_a_former_teacher() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let teacher = app.login(TEACHER).await;
    let case = &person.teaches;
    let own = app.submitted(&person.session, case, 3).await;
    let id = own["id"].as_str().unwrap();
    person.leaves_the_staff(&app).await;
    let (_, other) = app
        .post(
            &format!("/academic/courses/{}/groups", case.course),
            &teacher,
            json!({ "name": "Grupo 2", "subgroup_count": 4 }),
        )
        .await;
    let (status, moved) = app
        .post(
            &format!("/submissions/{id}/report"),
            &teacher,
            json!({ "group_id": other["id"], "subgroup_number": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["group_id"], other["id"]);
    assert_eq!(
        app.member_status(id, &person.id).await.as_deref(),
        Some("accepted")
    );
}

#[tokio::test]
async fn a_former_teacher_cannot_accept_an_old_invitation() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let case = &person.teaches;
    app.submitted(&person.session, case, 3).await;
    person.leaves_the_staff(&app).await;
    for sql in [
        "INSERT INTO group_members (group_id, user_id, created_at) VALUES (?1, ?2, ?3)",
        "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) VALUES (?1, ?2, 'member', 'pending', ?3)",
    ] {
        let parent = if sql.contains("group_members") {
            &case.group
        } else {
            &case.submission
        };
        sqlx::query(sql)
            .bind(parent)
            .bind(&person.id)
            .bind(chrono::Utc::now())
            .execute(&app.pool)
            .await
            .unwrap();
    }
    for (role, listed) in [("estudiante", 1), ("docente", 0)] {
        person.becomes(&app, role).await;
        let (status, pending) = app
            .get("/submissions/invitations", Some(&person.session))
            .await;
        assert_eq!(status, StatusCode::OK, "{pending}");
        assert_eq!(pending.as_array().unwrap().len(), listed, "{role}");
    }
    let (status, answer) = app
        .post(
            &format!("/submissions/{}/accept", case.submission),
            &person.session,
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(text(&answer), "No tenés una invitación para este informe.");
}

#[tokio::test]
async fn an_admin_who_had_accepted_an_invitation_is_not_invited() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, _) = app.classmate(&teacher, case, MATE, 2).await;
    let shared = app.submitted(&mate, case, 2).await;
    let id = shared["id"].as_str().unwrap();
    let uri = format!("/submissions/{id}/accept");
    for _ in 0..2 {
        let (status, answer) = app.post(&uri, &person.session, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    person.becomes(&app, "admin").await;
    let (status, answer) = app.post(&uri, &person.session, json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(text(&answer), "No tenés una invitación para este informe.");
    assert_eq!(
        app.member_status(id, &person.id).await.as_deref(),
        Some("accepted")
    );
}

const STAFF_OF_THE_COURSE: &str =
    "Esa persona es docente de este curso: para inscribirla, primero quitala del personal.";
const ADMIN_NOT_ENROLLED: &str = "Una cuenta admin no se puede inscribir como estudiante.";
const NOT_ENROLLED_YET: [&str; 2] = [
    "DELETE FROM course_members WHERE user_id = ?1",
    "DELETE FROM group_members WHERE user_id = ?1",
];

impl TestApp {
    async fn asks_to_enroll(
        &self,
        session: &Session,
        course: &str,
        user_id: &str,
    ) -> (StatusCode, String) {
        let body = json!({ "user_id": user_id, "accepted": { user_id: true } });
        self.sends_enrollment(session, course, body).await
    }

    async fn sends_enrollment(
        &self,
        session: &Session,
        course: &str,
        body: Value,
    ) -> (StatusCode, String) {
        let (status, answer) = self
            .post(
                &format!("/academic/courses/{course}/members"),
                session,
                body,
            )
            .await;
        (status, text(&answer))
    }

    async fn groups_in(&self, course: &str, user_id: &str) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT g.name FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
             WHERE g.course_id = ?1 AND gm.user_id = ?2",
        )
        .bind(course)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn takes_course(&self, course: &str, user_id: &str) -> bool {
        db::is_course_member(&self.pool, course, user_id)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_teacher_account_is_enrolled_without_losing_the_course_they_teach() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let (teaches, studies) = (&person.teaches.course, &person.studies.course);
    for session in [&teacher, &admin] {
        app.run_for(&person.id, &NOT_ENROLLED_YET).await;
        assert_eq!(app.sides(&person.session).await, [true, false]);
        for _ in 0..2 {
            let (status, answer) = app.asks_to_enroll(session, studies, &person.id).await;
            assert_eq!(status, StatusCode::OK, "{answer}");
        }
        assert_eq!(app.groups_in(studies, &person.id).await, ["General"]);
        assert_eq!(app.sides(&person.session).await, [true, true]);
        let uri = "/academic/context";
        let taken = app.listed_as_student(&person.session, uri).await;
        assert_eq!(courses_in(uri, &taken), [studies.as_str()]);
        let taught = app.listed(&person.session, uri).await;
        assert_eq!(courses_in(uri, &taught), [teaches.as_str()]);
        assert_eq!(
            db::staff_manager_flag(&app.pool, teaches, &person.id)
                .await
                .unwrap(),
            Some(true)
        );
    }
    app.run_for(&person.id, &[OLD_STAFF_ROW]).await;
    let (status, answer) = app.asks_to_enroll(&teacher, studies, &person.id).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn an_institute_manager_enrolls_themselves_and_gets_the_course_back_when_unenrolled() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    app.run_for(&person.id, &[NO_STAFF, RUNS_INSTITUTE]).await;
    let (other, course) = (&person.teaches.course, &person.studies.course);
    let uri = "/academic/context";
    let taught = || async { courses_in(uri, &app.listed(&person.session, uri).await) };
    let before = taught().await;
    assert!(before.contains(course) && before.contains(other));

    let (status, answer) = app
        .asks_to_enroll(&person.session, course, &person.id)
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let without: Vec<_> = before.iter().filter(|id| *id != course).cloned().collect();
    assert_eq!(taught().await, without);
    let taken = app.listed_as_student(&person.session, uri).await;
    assert_eq!(courses_in(uri, &taken), [course.as_str()]);
    let (status, answer) = app
        .asks_to_enroll(&person.session, course, &person.id)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");

    let (status, answer) = app
        .post(
            &format!("/academic/courses/{course}/members/remove"),
            &teacher,
            json!({ "user_id": person.id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(taught().await, before);
    assert_eq!(app.sides(&person.session).await, [true, false]);
}

const MANAGES_THE_INSTITUTE: &str =
    "Esa persona administra el instituto: la inscribe un admin u otra persona que lo administre.";
const OWN_REPORTS: &str =
    "Esa persona tiene entregas propias en este curso: no se puede inscribir mientras existan.";
const CHANGED_SINCE_PREVIEW: &str =
    "Cambió alguna cuenta desde la vista previa: volvé a leer el archivo con «Vista previa» antes de confirmar.";
const WITH_DOCUMENT: &str = "UPDATE users SET document = '12345678' WHERE id = ?1";

impl TestApp {
    async fn ods_row(&self, session: &Session, course: &str) -> (String, Value) {
        let mut rows = Vec::new();
        let (_, preview) = self.import_ods(session, course, false).await;
        for report in [
            &preview,
            &self.confirm_ods(session, course, &preview).await.1,
        ] {
            assert!(report["rows"].is_array(), "{report}");
            rows.push(report["rows"][0].clone());
        }
        assert_eq!(rows[0], rows[1]);
        assert_eq!(rows[0]["document"], "12345678");
        (
            rows[0]["status"].as_str().unwrap().to_string(),
            rows[0]["message"].clone(),
        )
    }

    async fn is_out(&self, course: &str, user_id: &str) {
        assert!(!self.takes_course(course, user_id).await);
        assert!(self.groups_in(course, user_id).await.is_empty());
    }
}

#[tokio::test]
async fn whoever_runs_the_institute_is_enrolled_only_by_an_admin_or_by_an_equal() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let chief_id = app.new_user(&admin, "jefe@quantify.local", "docente").await;
    app.run_for(&chief_id, &[RUNS_INSTITUTE]).await;
    let chief = app.login(("jefe@quantify.local", "clave-segura")).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    app.run_for(&person.id, &[NO_STAFF, RUNS_INSTITUTE, WITH_DOCUMENT])
        .await;

    let answer = app.asks_to_enroll(&teacher, course, &person.id).await;
    assert_eq!(
        answer,
        (StatusCode::FORBIDDEN, MANAGES_THE_INSTITUTE.to_string())
    );
    app.is_out(course, &person.id).await;
    assert_eq!(
        app.ods_row(&teacher, course).await,
        (
            "aviso".into(),
            json!("ambos@quantify.local administra el instituto del curso: la inscribe un admin u otra persona que lo administre")
        )
    );
    app.is_out(course, &person.id).await;

    for session in [&admin, &chief, &person.session] {
        let (status, answer) = app.asks_to_enroll(session, course, &person.id).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        assert!(app.takes_course(course, &person.id).await);
        let (status, answer) = app.asks_to_enroll(&teacher, course, &person.id).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        app.run_for(&person.id, &NOT_ENROLLED_YET).await;
        assert_eq!(
            app.ods_row(session, course).await,
            (
                "inscribir".into(),
                json!("ambos@quantify.local es una cuenta docente: se inscribe como estudiante y deja de administrar este curso")
            )
        );
        assert!(app.takes_course(course, &person.id).await);
        app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    }

    sqlx::query("UPDATE courses SET institute_id = NULL WHERE id = ?1")
        .bind(course)
        .execute(&app.pool)
        .await
        .unwrap();
    let (status, answer) = app.asks_to_enroll(&teacher, course, &person.id).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn the_ods_names_the_account_and_marks_only_who_stops_managing_the_course() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    app.run_for(
        &person.id,
        &[
            NO_STAFF,
            WITH_DOCUMENT,
            "UPDATE users SET display_name = 'Nombre De La Cuenta' WHERE id = ?1",
        ],
    )
    .await;

    let expect_mark = async |session, status: &str, stops: Option<bool>| {
        let (_, preview) = app.import_ods(session, course, false).await;
        let (_, applied) = app.confirm_ods(session, course, &preview).await;
        for report in [&preview, &applied] {
            assert!(report["rows"].is_array(), "{report}");
            let rows = report["rows"].as_array().unwrap();
            assert_eq!(rows[0]["status"], status, "{report}");
            assert_eq!(rows[0]["name"], "Pérez González, María", "{report}");
            let mark = stops.map(
                |stops| json!({ "id": person.id, "name": "Nombre De La Cuenta", "stops_managing": stops }),
            );
            assert_eq!(rows[0].get("teacher"), mark.as_ref(), "{report}");
            if status != "ya_inscripto" {
                let message = rows[0]["message"].as_str().unwrap();
                assert!(message.starts_with("Nombre De La Cuenta "), "{report}");
            }
            assert!(rows.len() > 1);
            assert!(rows[1..].iter().all(|r| r.get("teacher").is_none()));
        }
    };

    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    expect_mark(&admin, "inscribir", Some(false)).await;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    app.run_for(&person.id, &[RUNS_INSTITUTE]).await;
    expect_mark(&teacher, "aviso", None).await;
    expect_mark(&admin, "inscribir", Some(true)).await;
    expect_mark(&admin, "ya_inscripto", None).await;
}

#[tokio::test]
async fn the_ods_is_not_confirmed_when_a_teacher_account_was_not_accepted() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    app.run_for(&person.id, &[NO_STAFF, WITH_DOCUMENT]).await;
    let written = || async {
        let mut counts = Vec::new();
        for table in ["users", "lab_groups", "group_members", "course_members"] {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&app.pool)
                .await
                .unwrap();
            counts.push(count);
        }
        counts
    };
    let before = written().await;
    let rejected = async |preview: &Value| {
        let (status, answer) = app.confirm_ods(&admin, course, preview).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(text(&answer), CHANGED_SINCE_PREVIEW);
        assert_eq!(written().await, before);
    };
    let preview = async || app.import_ods(&admin, course, false).await.1;

    let (status, answer) = app.import_ods(&admin, course, true).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    for invalid in ["", "[]", r#"{"x": 1}"#] {
        let (status, answer) = app
            .send_ods(&admin, course, true, Some(invalid.into()))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}: {answer}");
    }
    let mut other = preview().await;
    other["rows"][0]["teacher"]["id"] = json!("otra-cuenta");
    rejected(&other).await;

    let as_plain = preview().await;
    app.run_for(&person.id, &[RUNS_INSTITUTE]).await;
    rejected(&as_plain).await;

    app.run_for(
        &person.id,
        &["UPDATE users SET document = NULL WHERE id = ?1"],
    )
    .await;
    let without_document = preview().await;
    assert_eq!(without_document["rows"][0]["status"], "nuevo");
    app.run_for(&person.id, &[WITH_DOCUMENT]).await;
    rejected(&without_document).await;

    let as_manager = preview().await;
    app.run_for(
        &person.id,
        &["UPDATE institute_staff SET manager = 0 WHERE user_id = ?1"],
    )
    .await;
    let (status, applied) = app.confirm_ods(&admin, course, &as_manager).await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert!(app.takes_course(course, &person.id).await);
    let (status, again) = app.import_ods(&admin, course, true).await;
    assert_eq!(status, StatusCode::OK, "{again}");
}

const CHANGED_SINCE_ASKED: &str =
    "La cuenta de esa persona cambió y no se inscribió. Volvé a tocar «Inscribir» para ver el aviso actualizado.";

#[tokio::test]
async fn a_teacher_account_is_not_enrolled_by_hand_without_accepting_what_it_loses() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let (course, id) = (&person.studies.course, &person.id);
    app.run_for(id, &NOT_ENROLLED_YET).await;
    app.run_for(id, &[NO_STAFF]).await;
    let nothing = json!({ "user_id": id });
    let accepting = |who: &str, stops: bool| json!({ "user_id": id, "accepted": { who: stops } });
    let rejected = async |session: &Session, body: &Value| {
        let answer = app.sends_enrollment(session, course, body.clone()).await;
        assert_eq!(
            answer,
            (StatusCode::CONFLICT, CHANGED_SINCE_ASKED.to_string()),
            "{body}"
        );
        app.is_out(course, id).await;
    };
    let enrolled = async |session: &Session, body: &Value| {
        let (status, answer) = app.sends_enrollment(session, course, body.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}: {answer}");
        assert!(app.takes_course(course, id).await);
        let (status, answer) = app.sends_enrollment(session, course, nothing.clone()).await;
        assert_eq!(status, StatusCode::OK, "ya inscripta: {answer}");
        app.run_for(id, &NOT_ENROLLED_YET).await;
    };

    for session in [&teacher, &admin] {
        rejected(session, &nothing).await;
        rejected(session, &accepting("otra-cuenta", true)).await;
        enrolled(session, &accepting(id, false)).await;
        enrolled(session, &accepting(id, true)).await;
    }

    app.run_for(id, &[RUNS_INSTITUTE]).await;
    rejected(&admin, &nothing).await;
    rejected(&admin, &accepting(id, false)).await;
    enrolled(&admin, &accepting(id, true)).await;

    let student = app.new_student(&admin, "alumna@quantify.local").await;
    let body = json!({ "user_id": student });
    let (status, answer) = app.sends_enrollment(&teacher, course, body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert!(app.takes_course(course, &student).await);
}

#[tokio::test]
async fn a_teacher_account_with_own_reports_is_enrolled_once_they_are_gone() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let case = &person.teaches;
    let course = &case.course;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    app.run_for(&person.id, &[WITH_DOCUMENT]).await;
    let own = app.submitted(&person.session, case, 3).await;
    let own = format!("/submissions/{}", own["id"].as_str().unwrap());
    let someone = json!({ "user_id": person.id });
    let uri = format!("/academic/courses/{course}/staff/remove");
    let (status, answer) = app.post(&uri, &admin, someone.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let blocked = || async {
        for session in [&teacher, &admin] {
            let answer = app.asks_to_enroll(session, course, &person.id).await;
            assert_eq!(answer, (StatusCode::BAD_REQUEST, OWN_REPORTS.to_string()));
            assert_eq!(
                app.ods_row(session, course).await,
                (
                    "aviso".into(),
                    json!("ambos@quantify.local tiene entregas propias en este curso: no se puede inscribir mientras existan")
                )
            );
            app.is_out(course, &person.id).await;
        }
    };

    blocked().await;
    let (status, answer) = app.delete(&own, &teacher).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    app.accepted_in(&case.submission, &person.id).await;
    blocked().await;
    let uri = format!("/submissions/{}/members/remove", case.submission);
    let (status, answer) = app.post(&uri, &teacher, someone.clone()).await;
    assert_eq!(status, StatusCode::OK, "{answer}");

    let (status, answer) = app.asks_to_enroll(&teacher, course, &person.id).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (_, preview) = app.import_ods(&teacher, course, false).await;
    assert_eq!(preview["rows"][0]["status"], "inscribir", "{preview}");
    assert_eq!(preview["rows"][0]["message"], Value::Null, "{preview}");
    let uri = format!("/academic/courses/{course}/members/remove");
    let (status, answer) = app.post(&uri, &teacher, someone).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(
        app.ods_row(&teacher, course).await,
        (
            "inscribir".into(),
            json!("ambos@quantify.local es una cuenta docente: se inscribe como estudiante")
        )
    );
    assert_eq!(app.groups_in(course, &person.id).await, ["G1"]);
}

#[tokio::test]
async fn staff_admins_and_archived_courses_are_not_enrolled() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let course = &person.teaches.course;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    let outsider = app
        .new_user(&admin, "nuevo@quantify.local", "docente")
        .await;
    for session in [&teacher, &admin] {
        for (id, status, message) in [
            (&person.id, StatusCode::BAD_REQUEST, STAFF_OF_THE_COURSE),
            (&admin_id, StatusCode::BAD_REQUEST, ADMIN_NOT_ENROLLED),
            (
                &"no-existe".to_string(),
                StatusCode::NOT_FOUND,
                "estudiante no encontrado",
            ),
        ] {
            let answer = app.asks_to_enroll(session, course, id).await;
            assert_eq!(answer, (status, message.to_string()));
        }
    }
    for uri in [
        format!("/academic/groups/{}/members", person.teaches.group),
        format!("/submissions/{}/members", person.teaches.submission),
    ] {
        let body = json!({ "user_id": person.id });
        let (status, answer) = app.post(&uri, &teacher, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(text(&answer), "la persona no está inscripta en el curso");
    }

    app.run_for(&person.id, &[PLAIN_STAFF]).await;
    let (status, answer) = app.asks_to_enroll(&person.session, course, &outsider).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(course)
        .execute(&app.pool)
        .await
        .unwrap();
    let answer = app.asks_to_enroll(&teacher, course, &outsider).await;
    assert_eq!(
        answer,
        (
            StatusCode::BAD_REQUEST,
            crate::courses::ARCHIVED_COURSE.to_string()
        )
    );
    for id in [&person.id, &admin_id, &outsider] {
        assert!(!app.takes_course(course, id).await);
        assert!(app.groups_in(course, id).await.is_empty());
    }
}

#[tokio::test]
async fn a_change_made_while_enrolling_is_seen_before_writing() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let course = &person.studies.course;
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    let other_pool = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new().filename(app._dir.path().join("t.db")),
    )
    .await
    .unwrap();
    app.run_for(
        &person.id,
        &["UPDATE users SET role = 'estudiante' WHERE id = ?1"],
    )
    .await;
    let accepted = json!({ "user_id": person.id, "accepted": { &person.id: true } });
    let nothing = json!({ "user_id": person.id });
    for (change, body, status, message) in [
        (
            "UPDATE users SET role = 'docente' WHERE id = ?1 AND ?2 <> ''",
            nothing,
            StatusCode::CONFLICT,
            CHANGED_SINCE_ASKED,
        ),
        (
            "INSERT INTO course_staff (course_id, user_id, manager, created_at) \
             VALUES (?2, ?1, 0, '2026-01-01T00:00:00Z')",
            accepted.clone(),
            StatusCode::BAD_REQUEST,
            STAFF_OF_THE_COURSE,
        ),
        (
            "UPDATE users SET role = 'admin' WHERE id = ?1 AND ?2 <> ''",
            accepted,
            StatusCode::BAD_REQUEST,
            ADMIN_NOT_ENROLLED,
        ),
    ] {
        let mut tx = db::begin_write(&other_pool).await.unwrap();
        sqlx::query(change)
            .bind(&person.id)
            .bind(course)
            .execute(&mut *tx)
            .await
            .unwrap();
        let (answer, ()) = tokio::join!(app.sends_enrollment(&teacher, course, body), async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            tx.commit().await.unwrap();
        });
        assert_eq!(answer, (status, message.to_string()));
        assert!(!app.takes_course(course, &person.id).await);
    }
}

#[tokio::test]
async fn the_ods_enrolls_teacher_accounts_as_its_preview_says() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let teacher = app.login(TEACHER).await;
    let course = app.new_course(TEACHER.0).await;
    let mut people = Vec::new();
    for (email, name, document) in [
        ("maria@quantify.local", "María Pérez", Some("12345678")),
        ("juan@quantify.local", "Juan Rodríguez", Some("23456789")),
        ("ana@quantify.local", "Ana Silva", Some("34567890")),
        ("pedro@quantify.local", "Pedro López", None),
    ] {
        let id = app.new_user(&admin, email, "docente").await;
        sqlx::query("UPDATE users SET display_name = ?2, document = ?3 WHERE id = ?1")
            .bind(&id)
            .bind(name)
            .bind(document)
            .execute(&app.pool)
            .await
            .unwrap();
        people.push(id);
    }
    app.insert_course_manager(&course, &people[1]).await;
    app.run_for(&people[2], &[ADMIN_ACCOUNT]).await;
    let accounts = || async {
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "SELECT id, role, password_hash, document FROM users \
             WHERE email IS NOT NULL ORDER BY id",
        )
        .fetch_all(&app.pool)
        .await
        .unwrap()
    };
    let before = accounts().await;

    let (status, preview) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(!app.takes_course(&course, &people[0]).await);
    let (status, applied) = app.confirm_ods(&teacher, &course, &preview).await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(preview["rows"], applied["rows"]);
    for (row, (expected, message)) in [
        (
            "inscribir",
            "María Pérez es una cuenta docente: se inscribe como estudiante",
        ),
        (
            "aviso",
            "Juan Rodríguez es docente de este curso: para inscribirla, primero hay que quitarla del personal",
        ),
        ("aviso", "la cédula ya es de una cuenta de personal"),
        ("aviso", "puede ser la cuenta sin cédula de Pedro López"),
    ]
    .iter()
    .enumerate()
    {
        let row = &applied["rows"][row];
        assert_eq!(row["status"], *expected, "{row}");
        assert!(row["message"].as_str().unwrap().starts_with(message));
    }

    assert_eq!(accounts().await, before);
    let doubled: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users WHERE email IS NULL \
         AND document IN ('12345678', '23456789', '34567890', '45678901')",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(doubled, 0);
    assert_eq!(app.groups_in(&course, &people[0]).await, ["G1"]);
    for (id, enrolled) in people.iter().zip([true, false, false, false]) {
        assert_eq!(app.takes_course(&course, id).await, enrolled);
    }

    app.run_for(
        &people[3],
        &[
            "INSERT INTO course_members (course_id, user_id, created_at) \
           SELECT course_id, ?1, created_at FROM course_members LIMIT 1",
        ],
    )
    .await;
    let (_, again) = app.import_ods(&teacher, &course, false).await;
    assert_eq!(again["rows"][0]["status"], "ya_inscripto");
    assert_eq!(again["rows"][3]["status"], "aviso", "{again}");
}

impl TestApp {
    async fn imported_row(&self, teacher: &Session, course: &str, document: &str) -> Value {
        let (status, report) = self.import_ods(teacher, course, true).await;
        assert_eq!(status, StatusCode::OK, "{report}");
        let rows = report["rows"].as_array().unwrap();
        rows.iter()
            .find(|row| row["document"] == document)
            .unwrap()
            .clone()
    }
}

#[tokio::test]
async fn the_ods_treats_an_enrolled_teacher_as_a_student() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let case = &person.studies;
    app.run_for(
        &person.id,
        &["UPDATE users SET document = '12345678' WHERE id = ?1"],
    )
    .await;

    let row = app.imported_row(&teacher, &case.course, "12345678").await;
    assert_eq!(row["status"], "aviso", "{row}");
    let message = row["message"].as_str().unwrap();
    assert!(
        message.starts_with("ambos@quantify.local ya está en el grupo"),
        "{row}"
    );

    app.run_for(
        &person.id,
        &["DELETE FROM group_members WHERE user_id = ?1"],
    )
    .await;
    for expected in ["inscribir", "ya_inscripto"] {
        let row = app.imported_row(&teacher, &case.course, "12345678").await;
        assert_eq!(row["status"], expected, "{row}");
        let groups: Vec<String> = sqlx::query_scalar(
            "SELECT g.name FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
             WHERE gm.user_id = ?1",
        )
        .bind(&person.id)
        .fetch_all(&app.pool)
        .await
        .unwrap();
        assert_eq!(groups, ["G1"]);
    }

    person.becomes(&app, "admin").await;
    let row = app.imported_row(&teacher, &case.course, "12345678").await;
    assert_eq!(row["status"], "aviso", "{row}");
    assert_eq!(row["message"], "la cédula ya es de una cuenta de personal");
}

#[tokio::test]
async fn a_former_teacher_does_not_see_the_practice_of_their_old_report() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let person = app.both_roles().await;
    let session = &person.session;
    let own = app.submitted(session, &person.teaches, 3).await;
    let (status, guide) = app
        .upload(&teacher, "p1-partes", "guia.pdf", b"%PDF-1.4")
        .await;
    assert_eq!(status, StatusCode::OK, "{guide}");
    let guide = guide["id"].as_str().unwrap();
    person.leaves_the_staff(&app).await;
    app.run_for(
        &person.id,
        &["DELETE FROM course_members WHERE user_id = ?1"],
    )
    .await;

    let body = json!({ "measurements": measurements_input(&own["measurements"]) });
    let answers = |expected: StatusCode, who: &'static str| {
        let (app, body) = (&app, &body);
        async move {
            for (method, route, body) in [
                (Method::GET, "definition", None),
                (Method::GET, "files", None),
                (Method::POST, "analyze-preview", Some(body.clone())),
                (Method::POST, "live-values", Some(body.clone())),
            ] {
                let uri = format!("/practices/p1-partes/{route}");
                let (status, answer) = app.send(method, &uri, Some(session), body).await;
                assert_eq!(status, expected, "{who} {uri}: {answer}");
            }
            assert_eq!(app.download(session, guide).await.0, expected, "{who}");
        }
    };
    answers(StatusCode::NOT_FOUND, "ex docente").await;
    person.becomes(&app, "estudiante").await;
    answers(StatusCode::OK, "estudiante sin inscripción").await;
    person.becomes(&app, "docente").await;
    app.insert_member(&person.teaches, &person.id).await;
    sqlx::query("UPDATE course_practices SET enabled = 0")
        .execute(&app.pool)
        .await
        .unwrap();
    answers(StatusCode::OK, "docente con informe donde cursa").await;
}

#[tokio::test]
async fn a_teacher_removed_while_submitting_is_stopped_at_write_time() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    let case = &person.teaches;
    let as_teacher = db::AuthUser {
        id: person.id.clone(),
        username: ENROLLED.into(),
        email: None,
        display_name: ENROLLED.into(),
        role: db::Role::Docente,
        document: None,
    };
    let (pool, as_teacher) = (&app.pool, &as_teacher);
    let submit = |subgroup: Option<i64>| async move {
        let form = serde_json::from_value(json!({
            "course_id": case.course,
            "group_id": case.group,
            "practice_id": "p1-partes",
            "measurements": [],
            "subgroup_number": subgroup,
        }))
        .unwrap();
        crate::computation::create_form_submission(pool, as_teacher, form).await
    };
    let stored = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM submissions WHERE submitted_by_user_id = ?1",
        )
        .bind(&person.id)
        .fetch_one(&app.pool)
        .await
        .unwrap()
    };
    person.leaves_the_staff(&app).await;
    for subgroup in [None, Some(3)] {
        let error = submit(subgroup).await.unwrap_err().to_string();
        assert!(
            error.starts_with("No estás inscripto en el curso: no podés entregar."),
            "{error}"
        );
        assert_eq!(stored().await, 0);
    }
    app.insert_course_manager(&case.course, &person.id).await;
    submit(Some(3)).await.unwrap();
    assert_eq!(stored().await, 1);
}

#[tokio::test]
async fn an_enrolled_teacher_dropped_while_submitting_is_stopped_at_write_time() {
    let app = TestApp::new().await;
    let (person, _) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    sqlx::query("DELETE FROM course_members WHERE user_id = ?1")
        .bind(&person.id)
        .execute(&app.pool)
        .await
        .unwrap();
    let as_student = db::AuthUser {
        id: person.id.clone(),
        username: ENROLLED.into(),
        email: None,
        display_name: ENROLLED.into(),
        role: db::Role::Estudiante,
        document: None,
    };
    let form = serde_json::from_value(json!({
        "course_id": case.course,
        "group_id": case.group,
        "practice_id": "p1-partes",
        "measurements": [],
    }))
    .unwrap();
    let form = crate::computation::create_form_submission(&app.pool, &as_student, form)
        .await
        .unwrap_err()
        .to_string();
    let csv = "x,y\n1,2\n2,4\n3,6\n";
    let csv = db::create_submission(
        &app.pool,
        app._dir.path(),
        db::NewSubmission {
            submitted_by_user_id: person.id.clone(),
            course_id: case.course.clone(),
            group_id: case.group.clone(),
            practice_id: "p1-partes".into(),
            file_name: "medidas.csv".into(),
            csv_content: csv.into(),
            analysis: crate::analysis::analyze_csv(csv).unwrap(),
        },
    )
    .await
    .unwrap_err()
    .to_string();
    for error in [form, csv] {
        assert!(
            error.starts_with("No estás inscripto en el curso: no podés entregar."),
            "{error}"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Access {
    Institute,
    Manager,
    Staff,
    Student,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    Institute,
    Manager,
    Staff,
    StaffOrMember,
    Student,
    Nobody,
    Anyone,
}

impl Who {
    fn includes(self, access: Access) -> bool {
        use Access::*;
        match self {
            Who::Institute => access == Institute,
            Who::Manager => matches!(access, Institute | Manager),
            Who::Staff => matches!(access, Institute | Manager | Staff),
            Who::StaffOrMember => access != Nothing,
            Who::Student => access == Student,
            Who::Nobody => false,
            Who::Anyone => true,
        }
    }
}

enum Payload {
    Empty,
    Json(Value),
    Multipart(Vec<u8>),
}

#[derive(Clone, Copy, PartialEq)]
enum Start {
    AsIs,
    WithoutReport,
    Invited,
}

struct TableRow {
    who: Who,
    method: Method,
    uri: String,
    payload: Payload,
    start: Start,
}

impl TableRow {
    fn is_read(&self) -> bool {
        self.method == Method::GET
            || self.uri.ends_with("analyze-preview")
            || self.uri.ends_with("live-values")
    }

    fn is_list(&self) -> bool {
        let lists = [
            "/grades",
            "/submissions",
            "/submissions/invitations",
            "/academic/context",
        ];
        self.method == Method::GET && lists.contains(&self.uri.as_str())
    }
}

struct TableCourse {
    case: RoleCourse,
    scale: String,
    reference: String,
    classmate_file: String,
}

struct TablePeople {
    person: String,
    mate: String,
    spare: String,
    colleague: String,
    own_report: String,
    own_file: String,
}

struct Variant {
    name: &'static str,
    changes: Vec<&'static str>,
    in_a: Access,
    in_b: Access,
}

const LEAVES_B: [&str; 5] = [
    "DELETE FROM submissions WHERE submitted_by_user_id = ?1",
    "DELETE FROM report_members WHERE user_id = ?1",
    "DELETE FROM practice_subgroup_assignments WHERE user_id = ?1",
    "DELETE FROM group_members WHERE user_id = ?1",
    "DELETE FROM course_members WHERE user_id = ?1",
];
const PLAIN_STAFF: &str = "UPDATE course_staff SET manager = 0 WHERE user_id = ?1";
const NO_STAFF: &str = "DELETE FROM course_staff WHERE user_id = ?1";
const NO_INSTITUTE: &str = "DELETE FROM institute_staff WHERE user_id = ?1";
const RUNS_INSTITUTE: &str = "UPDATE institute_staff SET manager = 1 WHERE user_id = ?1";
const OLD_STAFF_ROW: &str = "INSERT INTO course_staff (course_id, user_id, manager, created_at) \
     SELECT course_id, user_id, 1, created_at FROM course_members WHERE user_id = ?1";
const STUDENT_ACCOUNT: &str = "UPDATE users SET role = 'estudiante' WHERE id = ?1";
const ADMIN_ACCOUNT: &str = "UPDATE users SET role = 'admin' WHERE id = ?1";
const PUBLISHED: [&str; 2] = [
    "UPDATE submissions SET status = 'aprobada', results_visible_to_student = 1 WHERE ?1 <> ''",
    "UPDATE courses SET results_published = 1 WHERE ?1 <> ''",
];

fn variants() -> Vec<Variant> {
    use Access::*;
    let variant = |name, changes: &[&'static str], in_a, in_b| Variant {
        name,
        changes: changes.to_vec(),
        in_a,
        in_b,
    };
    let without_b = |changes: &[&'static str]| [&LEAVES_B[..], changes].concat();
    vec![
        variant("docente de A y alumno de B", &[PLAIN_STAFF], Staff, Student),
        variant("administra A y cursa B", &[], Manager, Student),
        variant(
            "administra el instituto y cursa B",
            &[NO_STAFF, RUNS_INSTITUTE, OLD_STAFF_ROW],
            Institute,
            Student,
        ),
        variant(
            "solo alumno",
            &[NO_STAFF, NO_INSTITUTE, STUDENT_ACCOUNT],
            Nothing,
            Student,
        ),
        variant("solo docente", &without_b(&[PLAIN_STAFF]), Staff, Nothing),
        variant("solo administra A", &without_b(&[]), Manager, Nothing),
        variant(
            "solo administra el instituto",
            &without_b(&[NO_STAFF, RUNS_INSTITUTE]),
            Institute,
            Institute,
        ),
        variant(
            "docente sin relación",
            &without_b(&[NO_STAFF]),
            Nothing,
            Nothing,
        ),
        variant(
            "admin",
            &without_b(&[NO_STAFF, NO_INSTITUTE, ADMIN_ACCOUNT]),
            Institute,
            Institute,
        ),
    ]
}

const BOUNDARY: &str = "quantify-boundary";

fn multipart(fields: &[(&str, &str)], file: Option<(&str, &[u8])>) -> Payload {
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    if let Some((name, content)) = file {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    Payload::Multipart(body)
}

fn permission_table(
    place: &TableCourse,
    people: &TablePeople,
    measurements: &Value,
    enrolled: bool,
) -> Vec<TableRow> {
    use Start::*;
    use Who::*;
    let case = &place.case;
    let course = format!("/academic/courses/{}", case.course);
    let group = format!("/academic/groups/{}", case.group);
    let grades = format!("/grades/courses/{}", case.course);
    let practice = format!("{course}/practices/p1-partes");
    let instrument = format!("/instruments/{}", case.instrument);
    let (report_id, file) = if enrolled {
        (&people.own_report, &people.own_file)
    } else {
        (&case.submission, &place.classmate_file)
    };
    let report = format!("/submissions/{report_id}");
    let foreign = format!("/submissions/{}", case.submission);
    let row = |who, method, uri: String, payload| TableRow {
        who,
        method,
        uri,
        payload,
        start: AsIs,
    };
    let get = |who, uri: String| row(who, Method::GET, uri, Payload::Empty);
    let delete = |who, uri: String| row(who, Method::DELETE, uri, Payload::Empty);
    let post = |who, uri: String, body| row(who, Method::POST, uri, Payload::Json(body));
    let put = |who, uri: String, body| row(who, Method::PUT, uri, Payload::Json(body));
    let upload = |who, uri: String| {
        row(
            who,
            Method::POST,
            uri,
            multipart(&[], Some(("b.pdf", b"x"))),
        )
    };
    let starting = |start, row: TableRow| TableRow { start, ..row };
    let person = |id: &str| json!({ "user_id": id });
    let mate = &people.mate;
    let category = json!({ "kind": "informe", "name": "Informes", "equal_items": false });
    let tool =
        json!({ "name": "Cinta", "kind": "analogico", "quantity": "longitud", "unit": "mm" });
    let scale = json!({ "label": "1 mm", "step": 1.0, "b_model": "resolucion", "unit": "mm" });
    let of_course = |mut body: Value| {
        body["course_id"] = json!(case.course);
        body
    };
    let edited = json!({ "measurements": measurements });
    let preview = |id: &str| json!({ "measurements": measurements, "submission_id": id });
    let weight = json!([{ "id": case.component, "weight_points": 9.0 }]);
    vec![
        get(Anyone, "/grades".into()),
        post(
            Manager,
            "/grades/categories".into(),
            of_course(category.clone()),
        ),
        put(
            Manager,
            format!("/grades/categories/{}", case.category),
            category,
        ),
        delete(
            Manager,
            format!("/grades/categories/{}?expected_scores=9", case.category),
        ),
        post(
            Manager,
            "/grades/components".into(),
            json!({ "category_id": case.category, "name": "Otro", "max_points": 10.0, "weight_points": 5.0 }),
        ),
        put(
            Manager,
            format!("/grades/components/{}", case.component),
            json!({ "name": "Informe 1", "max_points": 10.0, "weight_points": 5.0 }),
        ),
        delete(
            Manager,
            format!("/grades/components/{}?expected_scores=9", case.component),
        ),
        post(
            Staff,
            "/grades/scores".into(),
            json!({ "component_id": case.component, "student_id": case.student, "raw_points": 5.0 }),
        ),
        put(
            Manager,
            format!("{grades}/scale"),
            json!({ "items": [{ "label": "Todo", "min_pct": 0.0 }] }),
        ),
        put(
            Manager,
            format!("{grades}/items"),
            json!({
                "expected": [{ "id": case.component, "weight_points": 10.0, "practice_id": null, "kind": "informe" }],
                "add": [],
                "weights": weight,
            }),
        ),
        put(
            Manager,
            format!("{grades}/outcomes"),
            json!({ "items": [] }),
        ),
        get(Anyone, "/academic/context".into()),
        post(
            Manager,
            course.clone(),
            json!({ "name": "Física", "term": "2026" }),
        ),
        post(
            Institute,
            format!("{course}/duplicate"),
            json!({ "name": "Copia", "term": "2027" }),
        ),
        post(
            Manager,
            group.clone(),
            json!({ "name": "Grupo 1", "subgroup_count": 4, "group_type": "regular" }),
        ),
        post(
            Manager,
            format!("{course}/groups"),
            json!({ "name": "Grupo nuevo" }),
        ),
        post(
            Manager,
            format!("{course}/practices"),
            json!({ "practice_id": "p1-partes" }),
        ),
        post(
            Manager,
            format!("{course}/practices/remove"),
            json!({ "practice_id": "p1-partes" }),
        ),
        get(Staff, format!("{practice}/references")),
        post(
            Manager,
            format!("{practice}/references"),
            json!({ "result_id": case.result, "value": 9.7 }),
        ),
        delete(
            Manager,
            format!("{practice}/references/{}", place.reference),
        ),
        post(
            Manager,
            format!("{practice}/show-reference"),
            json!({ "show": true }),
        ),
        post(
            Staff,
            format!("{practice}/week"),
            json!({ "week": "2026-03-02" }),
        ),
        post(
            Staff,
            format!("{course}/attendance"),
            json!({ "practice_id": "p1-partes", "user_id": mate, "present": true }),
        ),
        get(Staff, format!("{course}/export/libreta.csv")),
        get(Staff, format!("{course}/export/entregas.csv")),
        post(
            Staff,
            format!("{group}/practices/p1-partes/dates"),
            json!({ "due_date": "2026-03-20" }),
        ),
        get(Staff, format!("{group}/practice-dates")),
        post(Manager, format!("{course}/members"), person(&people.spare)),
        post(Manager, format!("{course}/members/remove"), person(mate)),
        row(
            Manager,
            Method::POST,
            format!("{course}/import?confirm=true"),
            multipart(
                &[],
                Some((
                    "a.ods",
                    include_bytes!("../../tests/fixtures/inscriptos.ods"),
                )),
            ),
        ),
        post(
            Manager,
            format!("{course}/staff"),
            person(&people.colleague),
        ),
        post(
            Manager,
            format!("{course}/staff/remove"),
            person(&people.colleague),
        ),
        post(Staff, format!("{group}/members"), person(mate)),
        post(Staff, format!("{group}/members/remove"), person(mate)),
        post(Staff, format!("{group}/members/{mate}/remove"), json!({})),
        post(
            Student,
            format!("{group}/practice-subgroup"),
            json!({ "practice_id": "p1-partes", "subgroup_number": 2 }),
        ),
        post(
            StaffOrMember,
            format!("{group}/subgroups/2/name"),
            json!({ "name": "Mesa" }),
        ),
        post(
            Staff,
            format!("{group}/subgroups"),
            json!({ "assignments": [{ "user_id": mate, "subgroup_number": 3 }] }),
        ),
        get(
            StaffOrMember,
            format!("/instruments?course_id={}", case.course),
        ),
        post(Manager, "/instruments".into(), of_course(tool.clone())),
        get(
            Manager,
            format!("/instruments/export?course_id={}", case.course),
        ),
        post(
            Manager,
            "/instruments/import".into(),
            of_course(json!({ "instruments": [] })),
        ),
        post(Manager, instrument.clone(), tool),
        delete(Manager, instrument.clone()),
        post(Manager, format!("{instrument}/scales"), scale.clone()),
        post(
            Manager,
            format!("{instrument}/scales/{}", place.scale),
            scale,
        ),
        delete(Manager, format!("{instrument}/scales/{}", place.scale)),
        get(Anyone, "/submissions".into()),
        get(Anyone, "/submissions/invitations".into()),
        get(
            StaffOrMember,
            format!(
                "/submissions/existing?practice_id=p1-partes&group_id={}&subgroup_number=1",
                case.group
            ),
        ),
        starting(
            WithoutReport,
            row(
                StaffOrMember,
                Method::POST,
                "/submissions".into(),
                multipart(
                    &[
                        ("course_id", &case.course),
                        ("group_id", &case.group),
                        ("practice_id", "p1-partes"),
                        ("csv_text", "T1\n5.0\n5.2\n4.9"),
                    ],
                    None,
                ),
            ),
        ),
        starting(
            WithoutReport,
            post(
                StaffOrMember,
                "/submissions/form".into(),
                json!({
                    "course_id": case.course,
                    "group_id": case.group,
                    "practice_id": "p1-partes",
                    "measurements": measurements,
                    "subgroup_number": 2,
                }),
            ),
        ),
        get(StaffOrMember, report.clone()),
        get(StaffOrMember, format!("{report}/definition")),
        get(StaffOrMember, format!("{report}/files")),
        get(StaffOrMember, format!("/files/{file}")),
        post(
            StaffOrMember,
            "/practices/p1-partes/analyze-preview".into(),
            preview(report_id),
        ),
        post(
            StaffOrMember,
            "/practices/p1-partes/live-values".into(),
            preview(report_id),
        ),
        upload(Student, format!("{report}/files")),
        delete(Student, format!("{report}/files/{file}")),
        post(StaffOrMember, format!("{report}/edit"), edited.clone()),
        post(
            StaffOrMember,
            format!("{report}/student-results"),
            json!({ "results": [] }),
        ),
        delete(StaffOrMember, report.clone()),
        starting(
            Invited,
            post(Student, format!("{foreign}/accept"), json!({})),
        ),
        starting(
            Invited,
            post(Anyone, format!("{foreign}/decline"), json!({})),
        ),
        get(Staff, format!("{report}/members")),
        post(
            Staff,
            format!("{report}/members"),
            json!({ "user_id": mate, "force_accept": true }),
        ),
        post(
            Staff,
            format!("{report}/members/remove"),
            person(&case.student),
        ),
        post(
            Staff,
            format!("{report}/report"),
            json!({ "subgroup_number": 3 }),
        ),
        post(
            Staff,
            format!("{report}/review"),
            json!({ "status": "aprobada", "teacher_comment": "" }),
        ),
        get(Staff, foreign.clone()),
        get(Staff, format!("{foreign}/definition")),
        get(Staff, format!("{foreign}/files")),
        get(Staff, format!("/files/{}", place.classmate_file)),
        post(
            Staff,
            "/practices/p1-partes/analyze-preview".into(),
            preview(&case.submission),
        ),
        post(
            Staff,
            "/practices/p1-partes/live-values".into(),
            preview(&case.submission),
        ),
        upload(Nobody, format!("{foreign}/files")),
        delete(Nobody, format!("{foreign}/files/{}", place.classmate_file)),
        post(Staff, format!("{foreign}/edit"), edited),
        post(
            Staff,
            format!("{foreign}/student-results"),
            json!({ "results": [] }),
        ),
        post(
            Staff,
            format!("{foreign}/review"),
            json!({ "status": "aprobada", "teacher_comment": "" }),
        ),
        delete(Staff, foreign),
    ]
}

impl TestApp {
    async fn copy_to(&self, dir: &std::path::Path) {
        sqlx::query("VACUUM INTO ?1")
            .bind(dir.join("t.db").to_string_lossy().into_owned())
            .execute(&self.pool)
            .await
            .unwrap();
        copy_files(self._dir.path(), dir);
    }

    async fn from_copy(source: &std::path::Path) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(source.join("t.db"), dir.path().join("t.db")).unwrap();
        copy_files(source, dir.path());
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(dir.path().join("t.db"))
            .foreign_keys(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        TestApp {
            app: api_router(test_state(pool.clone(), &dir)),
            pool,
            _dir: dir,
        }
    }

    async fn run_for(&self, person: &str, statements: &[&'static str]) {
        for sql in statements {
            sqlx::query(*sql)
                .bind(person)
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }

    async fn request(&self, session: &Session, row: &TableRow) -> (StatusCode, Vec<u8>) {
        let request = axum::http::Request::builder()
            .method(row.method.clone())
            .uri(&row.uri)
            .header(header::COOKIE, &session.cookie)
            .header("x-csrf-token", &session.csrf);
        let request = match &row.payload {
            Payload::Empty => request.body(Body::empty()),
            Payload::Json(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            Payload::Multipart(body) => request
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(body.clone())),
        };
        let response = self.app.clone().oneshot(request.unwrap()).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, body.to_vec())
    }

    async fn invite_to(&self, submission: &str, person: &str) {
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at) \
             SELECT s.id, cm.user_id, 'member', 'pending', ?3 FROM submissions s \
             JOIN course_members cm ON cm.course_id = s.course_id AND cm.user_id = ?2 \
             WHERE s.id = ?1",
        )
        .bind(submission)
        .bind(person)
        .bind(chrono::Utc::now())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn table_course(&self, teacher: &Session, case: RoleCourse) -> TableCourse {
        let (status, scale) = self
            .post(
                &format!("/instruments/{}/scales", case.instrument),
                teacher,
                json!({ "label": "1 mm", "step": 1.0, "b_model": "resolucion", "unit": "mm" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{scale}");
        let practice = format!("/academic/courses/{}/practices/p1-partes", case.course);
        for (end, body) in [
            (
                "references",
                json!({ "result_id": case.result, "value": 9.8 }),
            ),
            ("show-reference", json!({ "show": true })),
        ] {
            let (status, answer) = self.post(&format!("{practice}/{end}"), teacher, body).await;
            assert_eq!(status, StatusCode::OK, "{answer}");
        }
        let student = self.login(STUDENT).await;
        let classmate_file = self.attached(&student, &case.submission).await;
        self.reviewed(teacher, &case.submission, "pendiente", false)
            .await;
        TableCourse {
            scale: scale["id"].as_str().unwrap().to_string(),
            reference: sqlx::query_scalar("SELECT id FROM reference_values WHERE course_id = ?1")
                .bind(&case.course)
                .fetch_one(&self.pool)
                .await
                .unwrap(),
            classmate_file,
            case,
        }
    }

    async fn attached(&self, session: &Session, submission: &str) -> String {
        let (status, file) = self
            .upload_to(
                session,
                &format!("/submissions/{submission}/files"),
                "a.pdf",
                b"x",
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{file}");
        file["id"].as_str().unwrap().to_string()
    }
}

fn copy_files(from: &std::path::Path, to: &std::path::Path) {
    let (from, to) = (from.join("files"), to.join("files"));
    std::fs::create_dir_all(&to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}

struct PermissionCase {
    app: TestApp,
    session: Session,
    a: TableCourse,
    b: TableCourse,
    people: TablePeople,
    measurements: Value,
}

impl PermissionCase {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
        let admin = app.login(ADMIN).await;
        app.compared_result(&teacher).await;
        app.publish_draft(&teacher).await;
        let mate = app.new_student(&admin, "companera@quantify.local").await;
        let spare = app.new_student(&admin, "suelto@quantify.local").await;
        let colleague = app
            .new_user(&admin, "colega@quantify.local", "docente")
            .await;
        for case in [&person.teaches, &person.studies] {
            app.insert_member(case, &mate).await;
            app.insert_course_manager(&case.course, &colleague).await;
        }
        app.run_for(&colleague, &[PLAIN_STAFF]).await;
        let own = app.submitted(&person.session, &person.studies, 2).await;
        let own_report = own["id"].as_str().unwrap().to_string();
        let own_file = app.attached(&person.session, &own_report).await;
        app.reviewed(&teacher, &own_report, "pendiente", false)
            .await;
        PermissionCase {
            measurements: measurements_input(&own["measurements"]),
            a: app.table_course(&teacher, person.teaches).await,
            b: app.table_course(&teacher, person.studies).await,
            people: TablePeople {
                person: person.id,
                mate,
                spare,
                colleague,
                own_report,
                own_file,
            },
            session: person.session,
            app,
        }
    }

    async fn answers(
        &self,
        variant: &Variant,
        in_b: bool,
        extra: &[&'static str],
        only_reads: bool,
    ) -> Vec<(TableRow, StatusCode, Vec<u8>)> {
        let base = tempfile::tempdir().unwrap();
        self.app.copy_to(base.path()).await;
        let prepared = TestApp::from_copy(base.path()).await;
        prepared
            .run_for(&self.people.person, &[&variant.changes[..], extra].concat())
            .await;
        prepared.pool.close().await;
        let place = if in_b { &self.b } else { &self.a };
        let enrolled = in_b && variant.in_b == Access::Student;
        let mut answers = Vec::new();
        for row in permission_table(place, &self.people, &self.measurements, enrolled) {
            if only_reads && !row.is_read() {
                continue;
            }
            let app = TestApp::from_copy(prepared._dir.path()).await;
            if row.start != Start::AsIs {
                app.run_for(&self.people.person, &LEAVES_B[..3]).await;
            }
            if row.start == Start::Invited {
                app.invite_to(&place.case.submission, &self.people.person)
                    .await;
            }
            let (status, body) = app.request(&self.session, &row).await;
            app.pool.close().await;
            answers.push((row, status, body));
        }
        answers
    }

    async fn table(&self, in_b: bool, pairs: &[(&str, &str)]) {
        let variants = variants();
        let runs = futures_util::future::join_all(
            variants
                .iter()
                .map(|variant| self.answers(variant, in_b, &[], false)),
        )
        .await;
        for (variant, answers) in variants.iter().zip(&runs) {
            let access = if in_b { variant.in_b } else { variant.in_a };
            for (row, status, body) in answers {
                let allowed = row.who.includes(access);
                assert!(
                    status.is_success() == allowed && !status.is_server_error(),
                    "{} como {access:?}: {} {} dio {status}: {}",
                    variant.name,
                    row.method,
                    row.uri,
                    String::from_utf8_lossy(body)
                );
                if row.is_list() && variant.in_b == Access::Student && variant.name != "solo alumno"
                {
                    assert!(
                        !String::from_utf8_lossy(body).contains(&self.b.case.course),
                        "{}: {} muestra el curso que cursa",
                        variant.name,
                        row.uri
                    );
                }
            }
        }
        same_answers(&variants, &runs, pairs, in_b);

        let published = futures_util::future::join_all(
            variants
                .iter()
                .map(|variant| self.answers(variant, in_b, &PUBLISHED, true)),
        )
        .await;
        same_answers(&variants, &published, pairs, in_b);
        let detail = |runs: &[Vec<(TableRow, StatusCode, Vec<u8>)>]| -> Value {
            let id = if in_b {
                &self.people.own_report
            } else {
                &self.a.case.submission
            };
            let uri = format!("/submissions/{id}");
            let (_, _, body) = runs[0].iter().find(|(row, ..)| row.uri == uri).unwrap();
            serde_json::from_slice(body).unwrap()
        };
        let (before, after) = (detail(&runs), detail(&published));
        assert_eq!(before["analysis"].is_null(), in_b);
        assert!(after["analysis"].is_object());
        assert_eq!(before["score"].is_null(), in_b);
        assert_eq!(after["score"].is_null(), in_b);
    }
}

fn same_answers(
    variants: &[Variant],
    runs: &[Vec<(TableRow, StatusCode, Vec<u8>)>],
    pairs: &[(&str, &str)],
    in_b: bool,
) {
    let of = |name: &str| &runs[variants.iter().position(|v| v.name == name).unwrap()];
    for (both, single) in pairs {
        assert_eq!(of(both).len(), of(single).len());
        for ((row, status, body), (_, expected, expected_body)) in of(both).iter().zip(of(single)) {
            let what = format!("{both} / {single}: {} {}", row.method, row.uri);
            assert_eq!(status, expected, "{what}");
            let comparable = !row.is_list() || !(in_b || *single == "solo administra el instituto");
            if status.is_success() && row.is_read() && comparable {
                let mut body = String::from_utf8_lossy(body).into_owned();
                let expected_body = String::from_utf8_lossy(expected_body);
                if row.uri == "/academic/context" {
                    assert!(!expected_body.contains("\"taken\""), "{what}");
                    body = body.replace(",\"taken\":true", "");
                }
                assert_eq!(body, expected_body, "{what}");
            }
        }
    }
}

#[tokio::test]
async fn whoever_has_both_roles_gets_the_answers_of_a_teacher_where_they_teach() {
    PermissionCase::new()
        .await
        .table(
            false,
            &[
                ("docente de A y alumno de B", "solo docente"),
                ("administra A y cursa B", "solo administra A"),
                (
                    "administra el instituto y cursa B",
                    "solo administra el instituto",
                ),
            ],
        )
        .await;
}

#[tokio::test]
async fn whoever_has_both_roles_gets_the_answers_of_a_student_where_they_study() {
    PermissionCase::new()
        .await
        .table(
            true,
            &[
                ("docente de A y alumno de B", "solo alumno"),
                ("administra A y cursa B", "solo alumno"),
                ("administra el instituto y cursa B", "solo alumno"),
            ],
        )
        .await;
}

const LISTS: [&str; 3] = ["/academic/context", "/submissions", "/grades"];

impl TestApp {
    async fn listed(&self, session: &Session, uri: &str) -> Value {
        let (status, body) = self.get(uri, Some(session)).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn get_as(
        &self,
        side: &[u8],
        session: Option<&Session>,
        uri: &str,
    ) -> (StatusCode, Value) {
        let builder = axum::http::Request::builder()
            .uri(uri)
            .header("x-list-as", side);
        self.send_request(builder, session, None).await
    }

    async fn listed_as_student(&self, session: &Session, uri: &str) -> Value {
        let (status, body) = self.get_as(b"student", Some(session), uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn sides(&self, session: &Session) -> [bool; 2] {
        let me = self.listed(session, "/auth/me").await;
        ["teaches", "takes"].map(|side| me["user"][side].as_bool().unwrap())
    }

    async fn accepted_in(&self, submission: &str, user_id: &str) {
        sqlx::query(
            "INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at) \
             VALUES (?1, ?2, 'member', 'accepted', ?3, ?3)",
        )
        .bind(submission)
        .bind(user_id)
        .bind(chrono::Utc::now())
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect()
}

fn courses_in(uri: &str, body: &Value) -> Vec<String> {
    let (list, pointer) = match uri {
        "/academic/context" => (&body["courses"], "/id"),
        "/submissions" => (body, "/course_id"),
        _ => (body, "/course/id"),
    };
    let mut found: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.pointer(pointer).unwrap().as_str().unwrap().to_string())
        .collect();
    found.dedup();
    found
}

#[tokio::test]
async fn each_side_lists_only_its_own_courses() {
    let app = TestApp::new().await;
    let (person, _) = BothRoles::as_student_in_subgroup(&app, 2).await;
    app.submitted(&person.session, &person.studies, 2).await;
    for uri in LISTS {
        let body = app.listed(&person.session, uri).await;
        assert_eq!(courses_in(uri, &body), [person.teaches.course.as_str()]);
        let body = app.listed_as_student(&person.session, uri).await;
        assert_eq!(courses_in(uri, &body), [person.studies.course.as_str()]);
    }
}

#[tokio::test]
async fn the_student_side_of_a_teacher_is_what_a_student_account_gets() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let case = &person.studies;
    let (mate, mate_id) = app
        .classmate(&teacher, case, "socio@quantify.local", 3)
        .await;
    let own = app.submitted(&person.session, case, 2).await;
    let other = app.submitted(&mate, case, 3).await;
    for report in [&own, &other] {
        app.reviewed(&teacher, report["id"].as_str().unwrap(), "pendiente", false)
            .await;
    }
    for (student, points) in [(&person.id, 4.0), (&mate_id, 9.0)] {
        let (status, answer) = app
            .post(
                "/grades/scores",
                &teacher,
                json!({ "component_id": case.component, "student_id": student, "raw_points": points }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    let mut answers = Vec::new();
    for uri in LISTS {
        answers.push(app.listed_as_student(&person.session, uri).await);
    }
    let [context, submissions, grades] = &answers[..] else {
        unreachable!()
    };
    assert_eq!(context["can_manage"], true);
    for empty in ["students", "users", "teachers", "institutes"] {
        assert_eq!(context[empty], json!([]), "{empty}");
    }
    assert_eq!(context["courses"][0]["can_manage"], false);
    assert_eq!(context["courses"][0]["staff"], json!([]));
    assert_eq!(ids(submissions), [own["id"].as_str().unwrap()]);
    assert_eq!(submissions[0]["score"], json!(null));
    let summaries = grades[0]["students"].as_array().unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0]["student"]["id"], person.id.as_str());
    for answer in &answers {
        assert!(!answer.to_string().contains(DRAFT_COMMENT));
    }
    assert!(!grades.to_string().contains(&mate_id));
    assert_eq!(summaries[0]["student"]["role"], "docente");
    let members = context["courses"][0]["members"].as_array().unwrap();
    let listed = members.iter().find(|m| m["id"] == person.id.as_str());
    assert_eq!(listed.unwrap()["role"], "docente");

    person.becomes(&app, "estudiante").await;
    for (uri, mut answer) in LISTS.into_iter().zip(answers) {
        if uri == "/academic/context" {
            answer["can_manage"] = json!(false);
        }
        let answer = answer.to_string().replace("\"docente\"", "\"estudiante\"");
        let expected = app.listed(&person.session, uri).await;
        assert_eq!(answer, expected.to_string(), "{uri}");
    }
}

#[tokio::test]
async fn the_side_changes_nothing_for_students_and_admins() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&person.studies, &admin_id).await;
    let student = app.login(STUDENT).await;
    for uri in LISTS {
        for session in [&admin, &student] {
            assert_eq!(
                app.listed(session, uri).await,
                app.listed_as_student(session, uri).await,
                "{uri}"
            );
        }
        for session in [&admin, &student, &person.session] {
            for side in [&b"otro"[..], b"", b"\xff"] {
                let (status, answer) = app.get_as(side, Some(session), uri).await;
                assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
                assert_eq!(
                    text(&answer),
                    "No se reconoce qué cursos querés ver: recargá la página."
                );
            }
        }
        let (status, _) = app.get_as(b"otro", None, uri).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn the_student_side_leaves_out_reports_of_courses_not_taken() {
    let app = TestApp::new().await;
    let (person, teacher) = BothRoles::as_student_in_subgroup(&app, 2).await;
    let foreign = app.role_course(&teacher).await;
    for case in [&foreign, &person.teaches, &person.studies] {
        app.accepted_in(&case.submission, &person.id).await;
    }
    let session = &person.session;
    for (list, expected) in [
        (app.listed(session, "/submissions").await, &person.teaches),
        (
            app.listed_as_student(session, "/submissions").await,
            &person.studies,
        ),
    ] {
        let listed = ids(&list);
        assert_eq!(listed, [expected.submission.as_str()]);
        for id in listed {
            app.listed(&person.session, &format!("/submissions/{id}"))
                .await;
        }
    }
}

#[tokio::test]
async fn the_session_says_whether_someone_teaches_and_takes_courses() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&person.studies, &admin_id).await;
    assert_eq!(app.sides(&admin).await, [true, false]);
    let student = app.login(STUDENT).await;
    assert_eq!(app.sides(&student).await, [false, true]);

    app.new_user(&admin, "nuevo@quantify.local", "docente")
        .await;
    let newcomer = app.login(("nuevo@quantify.local", "clave-segura")).await;
    assert_eq!(app.sides(&newcomer).await, [true, false]);

    assert_eq!(app.sides(&person.session).await, [true, true]);
    let (status, me) = app
        .post(
            "/auth/profile",
            &person.session,
            json!({ "display_name": "Ambos", "email": "ambos@quantify.local" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(
        (&me["teaches"], &me["takes"]),
        (&json!(true), &json!(true)),
        "{me}"
    );
    let (_, _, login) = app
        .try_login(("ambos@quantify.local", "clave-segura"))
        .await;
    assert_eq!(login["user"]["takes"], true);

    app.run_for(&person.id, &[NO_STAFF]).await;
    assert_eq!(app.sides(&person.session).await, [false, true]);
    app.run_for(&person.id, &[OLD_STAFF_ROW]).await;
    assert_eq!(app.sides(&person.session).await, [false, true]);
    app.run_for(&person.id, &[NO_STAFF, RUNS_INSTITUTE]).await;
    assert_eq!(app.sides(&person.session).await, [true, true]);
    app.run_for(
        &person.id,
        &[
            NO_INSTITUTE,
            "DELETE FROM course_members WHERE user_id = ?1",
        ],
    )
    .await;
    app.insert_course_manager(&person.teaches.course, &person.id)
        .await;
    assert_eq!(app.sides(&person.session).await, [true, false]);
}

#[tokio::test]
async fn an_archived_enrolment_does_not_take_the_teacher_menu_away() {
    let app = TestApp::new().await;
    let person = app.both_roles().await;
    app.run_for(&person.id, &[NO_STAFF]).await;
    assert_eq!(app.sides(&person.session).await, [false, true]);
    sqlx::query("UPDATE courses SET active = 0 WHERE id = ?1")
        .bind(&person.studies.course)
        .execute(&app.pool)
        .await
        .unwrap();
    assert_eq!(app.sides(&person.session).await, [true, true]);
    app.insert_member(&person.teaches, &person.id).await;
    assert_eq!(app.sides(&person.session).await, [false, true]);
}

#[tokio::test]
async fn teacher_accounts_are_in_the_directory_of_managers_and_of_whoever_teaches_them() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&person.studies, &admin_id).await;
    app.run_for(
        &person.id,
        &["UPDATE users SET document = '12345678' WHERE id = ?1"],
    )
    .await;
    let mut sessions = Vec::new();
    for (email, course) in [
        ("aca@quantify.local", &person.studies.course),
        ("alla@quantify.local", &person.teaches.course),
    ] {
        let id = app.new_user(&admin, email, "docente").await;
        app.insert_course_manager(course, &id).await;
        sessions.push((id, app.login((email, "clave-segura")).await));
    }
    for manager in [true, false] {
        for ((id, session), here) in sessions.iter().zip([true, false]) {
            if !manager {
                app.run_for(id, &[PLAIN_STAFF]).await;
            }
            let context = app.listed(session, "/academic/context").await;
            let students = context["students"].as_array().unwrap();
            let found = students.iter().find(|s| s["id"] == person.id.as_str());
            assert_eq!(found.is_some(), manager || here, "administra: {manager}");
            assert!(students.iter().all(|s| s.get("document").is_none()));
            assert!(!ids(&context["students"]).contains(&admin_id));
            assert!(!ids(&context["users"]).contains(&person.id));
            if manager {
                let users = app.listed(session, "/users").await;
                assert_eq!(users, context["users"]);
            }
        }
    }
    let context = app.listed(&admin, "/academic/context").await;
    let students = context["students"].as_array().unwrap();
    let found = students.iter().find(|s| s["id"] == person.id.as_str());
    assert_eq!(found.unwrap()["document"], "12345678");
    let listed = ids(&context["students"]);
    assert!(!listed.contains(&admin_id));
    assert!(sessions.iter().all(|(id, _)| listed.contains(id)));
    assert_eq!(app.listed(&admin, "/users").await, context["users"]);
}

const TAKING_IT: &str =
    "Estás cursando esta práctica: la edita otra persona que administre el instituto o un admin.";

fn practice_edits(practice: &str, file: &str) -> Vec<(Method, String)> {
    let source = include_str!("mod.rs");
    let (_, routes) = source.split_once("fn practice_edit_routes").unwrap();
    let (routes, _) = routes.split_once(".route_layer(").unwrap();
    let mut edits = Vec::new();
    for route in routes.split(".route(").skip(1) {
        let uri = route.split('"').nth(1).unwrap();
        let uri = uri
            .replace("/practices/{id}", &format!("/practices/{practice}"))
            .replace(['{', '}'], "");
        for (call, method) in [("post(", Method::POST), ("delete(", Method::DELETE)] {
            if route.contains(call) {
                edits.push((method, uri.clone()));
            }
        }
    }
    assert!(edits.len() >= 45, "{}", edits.len());
    edits.push((
        Method::DELETE,
        format!("/practices/{practice}/files/{file}"),
    ));
    edits
}

impl TestApp {
    async fn snapshot(&self) -> (Vec<u8>, usize) {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("copia.db");
        sqlx::query("VACUUM INTO ?1")
            .bind(copy.to_string_lossy().into_owned())
            .execute(&self.pool)
            .await
            .unwrap();
        (std::fs::read(copy).unwrap(), self.stored_count())
    }

    async fn renames(&self, session: &Session, practice: &str) -> (StatusCode, String) {
        let (status, answer) = self
            .post(
                &format!("/practices/{practice}"),
                session,
                json!({ "name": "Otro nombre" }),
            )
            .await;
        (status, text(&answer))
    }

    async fn taken_practices(&self, session: &Session) -> Vec<String> {
        let (_, context) = self.get("/academic/context", Some(session)).await;
        let (_, listed) = self.get("/practices", Some(session)).await;
        assert_eq!(context["practices"], listed);
        assert!(!listed.as_array().unwrap().is_empty());
        let marked = listed.as_array().unwrap().iter();
        marked
            .filter(|p| p.get("taken").is_some())
            .map(|p| {
                assert_eq!(p["taken"], true);
                p["id"].as_str().unwrap().to_string()
            })
            .collect()
    }
}

#[tokio::test]
async fn nobody_edits_a_practice_they_take() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    let (status, file) = app.upload(&teacher, "p1-partes", "guia.pdf", b"x").await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let edits = practice_edits("p1-partes", file["id"].as_str().unwrap());
    let manages_another_course: &[&str] = &[];
    for changes in [manages_another_course, &[NO_STAFF, RUNS_INSTITUTE]] {
        app.run_for(&person.id, changes).await;
        let before = app.snapshot().await;
        for (method, uri) in &edits {
            let (status, answer) = app
                .send(
                    method.clone(),
                    uri,
                    Some(&person.session),
                    Some(json!({ "name": "Otro nombre" })),
                )
                .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {answer}");
            assert_eq!(text(&answer), TAKING_IT, "{method} {uri}");
        }
        let (status, answer) = app
            .upload(&person.session, "p1-partes", "otra.pdf", b"x")
            .await;
        assert_eq!(
            (status, text(&answer).as_str()),
            (StatusCode::FORBIDDEN, TAKING_IT)
        );
        assert!(app.snapshot().await == before);
        let (status, answer) = app.renames(&person.session, "p3-relajacion").await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }

    let chief = app
        .new_user(&admin, "jefatura@quantify.local", "docente")
        .await;
    app.run_for(&chief, &[RUNS_INSTITUTE]).await;
    let chief = app.login(("jefatura@quantify.local", "clave-segura")).await;
    for session in [&chief, &admin] {
        let (status, answer) = app.renames(session, "p1-partes").await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
}

#[tokio::test]
async fn a_practice_is_edited_again_once_it_is_no_longer_taken() {
    let app = TestApp::new().await;
    let (person, _) = BothRoles::as_student_in_subgroup(&app, 2).await;
    app.submitted(&person.session, &person.studies, 2).await;
    let course = person.studies.course.as_str();
    for (stops, resumes) in [
        (
            "UPDATE courses SET active = 0 WHERE id = ?1",
            "UPDATE courses SET active = 1 WHERE id = ?1",
        ),
        (
            "UPDATE course_practices SET enabled = 0 WHERE course_id = ?1",
            "UPDATE course_practices SET enabled = 1 WHERE course_id = ?1",
        ),
    ] {
        let (status, answer) = app.renames(&person.session, "p1-partes").await;
        assert_eq!(
            (status, answer.as_str()),
            (StatusCode::FORBIDDEN, TAKING_IT)
        );
        assert_eq!(app.taken_practices(&person.session).await, ["p1-partes"]);
        app.run_for(course, &[stops]).await;
        let (status, answer) = app.renames(&person.session, "p1-partes").await;
        assert_eq!(status, StatusCode::OK, "{stops}: {answer}");
        assert!(app.taken_practices(&person.session).await.is_empty());
        app.run_for(course, &[resumes]).await;
    }
    let (status, _) = app.renames(&person.session, "p1-partes").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    app.run_for(&person.id, &NOT_ENROLLED_YET).await;
    let reports: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM report_members WHERE user_id = ?1 AND status = 'accepted'",
    )
    .bind(&person.id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert_eq!(reports, 1);
    let (status, answer) = app.renames(&person.session, "p1-partes").await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, file) = app
        .upload(&person.session, "p1-partes", "guia.pdf", b"x")
        .await;
    assert_eq!(status, StatusCode::OK, "{file}");
    let (status, answer) = app
        .post("/practices/p1-partes/duplicate", &person.session, json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

#[tokio::test]
async fn a_taken_practice_is_marked_only_in_the_lists_and_is_still_read() {
    let app = TestApp::new().await;
    let teacher = app.login(TEACHER).await;
    let admin = app.login(ADMIN).await;
    let student = app.login(STUDENT).await;
    let person = app.both_roles().await;
    let admin_id = app.user_id(&admin, ADMIN.0).await;
    app.insert_member(&person.studies, &admin_id).await;
    app.run_for(&person.id, &[NO_STAFF, RUNS_INSTITUTE]).await;
    assert_eq!(app.taken_practices(&person.session).await, ["p1-partes"]);
    for session in [&teacher, &admin, &student] {
        assert!(app.taken_practices(session).await.is_empty());
    }
    let (status, answer) = app.renames(&admin, "p1-partes").await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    for end in ["definition", "export", "problems", "draft-changes", "files"] {
        let uri = format!("/practices/p1-partes/{end}");
        let (status, seen) = app.get(&uri, Some(&person.session)).await;
        assert_eq!(status, StatusCode::OK, "{end}: {seen}");
        assert!(!seen.to_string().contains("\"taken\""), "{end}");
        assert_eq!(seen, app.get(&uri, Some(&teacher)).await.1, "{end}");
    }
}

#[tokio::test]
async fn whoever_did_not_edit_a_practice_gets_the_same_answer_when_they_take_it() {
    let app = TestApp::new().await;
    let admin = app.login(ADMIN).await;
    let person = app.both_roles().await;
    app.run_for(&person.id, &[PLAIN_STAFF]).await;
    let (status, answer) = app.renames(&person.session, "p1-partes").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_ne!(answer, TAKING_IT);
    app.run_for(&person.id, &[RUNS_INSTITUTE]).await;
    let (_, other) = app
        .post("/academic/institutes", &admin, json!({ "name": "Química" }))
        .await;
    app.run_for(
        other["id"].as_str().unwrap(),
        &["UPDATE practices SET institute_id = ?1 WHERE id = 'p1-partes'"],
    )
    .await;
    let (status, _) = app.renames(&person.session, "p1-partes").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
