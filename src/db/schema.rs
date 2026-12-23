use sqlx::SqlitePool;

pub async fn migrate(pool: &SqlitePool) -> anyhow::Result<()> {
    rename_tables_to_subgroups(pool).await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            username TEXT NOT NULL UNIQUE,
            display_name TEXT NOT NULL,
            role TEXT NOT NULL CHECK(role IN ('estudiante', 'docente', 'admin')),
            password_hash TEXT NOT NULL,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
            token TEXT PRIMARY KEY,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practices (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            description TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS courses (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            term TEXT NOT NULL,
            active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS lab_groups (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            subgroup_count INTEGER NOT NULL DEFAULT 4,
            group_type TEXT NOT NULL DEFAULT 'regular',
            created_at TEXT NOT NULL,
            UNIQUE(course_id, name)
        )
        "#,
    )
    .execute(pool)
    .await?;
    add_column_if_missing(
        pool,
        "lab_groups",
        "subgroup_count",
        "INTEGER NOT NULL DEFAULT 4",
    )
    .await?;
    add_column_if_missing(
        pool,
        "lab_groups",
        "group_type",
        "TEXT NOT NULL DEFAULT 'regular'",
    )
    .await?;
    add_column_if_missing(pool, "lab_groups", "weekday", "INTEGER").await?;
    add_column_if_missing(pool, "lab_groups", "start_time", "TEXT").await?;
    add_column_if_missing(pool, "lab_groups", "end_time", "TEXT").await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS group_members (
            group_id TEXT NOT NULL REFERENCES lab_groups(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            subgroup_number INTEGER,
            PRIMARY KEY(group_id, user_id)
        )
        "#,
    )
    .execute(pool)
    .await?;
    add_column_if_missing(pool, "group_members", "subgroup_number", "INTEGER").await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS subgroup_names (
            group_id TEXT NOT NULL REFERENCES lab_groups(id) ON DELETE CASCADE,
            number INTEGER NOT NULL,
            name TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(group_id, number)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS course_members (
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            PRIMARY KEY(course_id, user_id)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS course_practices (
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            PRIMARY KEY(course_id, practice_id)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_subgroup_assignments (
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            group_id TEXT NOT NULL REFERENCES lab_groups(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            subgroup_number INTEGER NOT NULL,
            self_assigned BOOLEAN NOT NULL DEFAULT FALSE,
            report_id TEXT REFERENCES submissions(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(practice_id, group_id, user_id)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS submissions (
            id TEXT PRIMARY KEY,
            student_name TEXT NOT NULL,
            group_name TEXT NOT NULL,
            course TEXT NOT NULL,
            practice_id TEXT NOT NULL REFERENCES practices(id),
            file_name TEXT NOT NULL,
            csv_path TEXT NOT NULL,
            analysis_json TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pendiente',
            teacher_comment TEXT,
            score REAL,
            submitted_at TEXT NOT NULL,
            reviewed_at TEXT
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS submission_measurements (
            id              TEXT PRIMARY KEY,
            submission_id   TEXT NOT NULL REFERENCES submissions(id) ON DELETE CASCADE,
            quantity_id     TEXT NOT NULL REFERENCES practice_quantities(id),
            instrument_id   TEXT REFERENCES instruments(id),
            scale_id        TEXT REFERENCES instrument_scales(id),
            replicate_index INTEGER NOT NULL DEFAULT 0,
            value           REAL NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS submission_student_results (
            id            TEXT PRIMARY KEY,
            submission_id TEXT NOT NULL REFERENCES submissions(id) ON DELETE CASCADE,
            symbol        TEXT NOT NULL,
            value         REAL NOT NULL,
            u_expanded    REAL,
            created_at    TEXT NOT NULL,
            UNIQUE(submission_id, symbol)
        )
        "#,
    )
    .execute(pool)
    .await?;

    add_column_if_missing(pool, "submissions", "submitted_by_user_id", "TEXT").await?;
    add_column_if_missing(pool, "submissions", "course_id", "TEXT").await?;
    add_column_if_missing(pool, "submissions", "group_id", "TEXT").await?;
    add_column_if_missing(pool, "submissions", "entry_mode", "TEXT").await?;
    add_column_if_missing(
        pool,
        "submissions",
        "results_visible_to_student",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "submissions", "measurement_meta_json", "TEXT").await?;
    add_column_if_missing(pool, "submissions", "student_comment", "TEXT").await?;
    add_column_if_missing(
        pool,
        "courses",
        "submission_edit_hours",
        "REAL NOT NULL DEFAULT 4",
    )
    .await?;
    add_column_if_missing(pool, "users", "email", "TEXT").await?;
    add_column_if_missing(pool, "users", "default_group_id", "TEXT").await?;
    add_column_if_missing(pool, "practices", "analysis_kind", "TEXT").await?;
    add_column_if_missing(pool, "practices", "x_formula", "TEXT").await?;
    add_column_if_missing(pool, "practices", "y_formula", "TEXT").await?;
    add_column_if_missing(
        pool,
        "practices",
        "status",
        "TEXT NOT NULL DEFAULT 'publicada'",
    )
    .await?;
    add_column_if_missing(pool, "practices", "created_by", "TEXT").await?;
    add_column_if_missing(pool, "practices", "created_at", "TEXT").await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_curves (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            position INTEGER NOT NULL DEFAULT 0,
            x_formula TEXT NOT NULL,
            y_formula TEXT NOT NULL,
            x_log INTEGER NOT NULL DEFAULT 0
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_intermediates (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            position INTEGER NOT NULL DEFAULT 0,
            symbol TEXT NOT NULL,
            name TEXT NOT NULL,
            unit TEXT NOT NULL,
            formula TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_point_results (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            position INTEGER NOT NULL DEFAULT 0,
            symbol TEXT NOT NULL,
            name TEXT NOT NULL,
            unit TEXT NOT NULL,
            formula TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_aggregates (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            position INTEGER NOT NULL DEFAULT 0,
            symbol TEXT NOT NULL,
            name TEXT NOT NULL,
            unit TEXT NOT NULL,
            formula TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS grade_categories (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            kind TEXT NOT NULL CHECK(kind IN ('pregunta', 'informe', 'parcial', 'examen', 'concepto', 'otro')),
            name TEXT NOT NULL,
            equal_items INTEGER NOT NULL DEFAULT 0,
            total_points REAL,
            position INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS grade_scale (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            label TEXT NOT NULL,
            min_pct REAL NOT NULL CHECK(min_pct >= 0 AND min_pct <= 100),
            passing INTEGER NOT NULL DEFAULT 0,
            UNIQUE(course_id, min_pct)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS course_outcomes (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            label TEXT NOT NULL,
            min_pct REAL NOT NULL CHECK(min_pct >= 0 AND min_pct <= 100),
            position INTEGER NOT NULL DEFAULT 0
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(sqlx::AssertSqlSafe(grade_components_sql(
        "grade_components",
    )))
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS grade_scores (
            component_id TEXT NOT NULL REFERENCES grade_components(id) ON DELETE CASCADE,
            student_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            raw_points REAL NOT NULL,
            comment TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(component_id, student_id)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS instruments (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            kind TEXT NOT NULL CHECK(kind IN ('analogico', 'digital')),
            quantity TEXT NOT NULL,
            unit TEXT NOT NULL,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS instrument_scales (
            id TEXT PRIMARY KEY,
            instrument_id TEXT NOT NULL REFERENCES instruments(id) ON DELETE CASCADE,
            label TEXT NOT NULL,
            full_scale REAL,
            step REAL NOT NULL,
            appreciation REAL,
            internal_res REAL,
            internal_res_u REAL,
            b_model TEXT NOT NULL DEFAULT 'resolucion'
                CHECK(b_model IN ('resolucion', 'apreciacion', 'fabricante')),
            spec_pct_reading REAL,
            spec_step_coeff REAL,
            spec_fixed REAL,
            unit TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_quantities (
            id          TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            symbol      TEXT NOT NULL,
            name        TEXT NOT NULL,
            unit        TEXT NOT NULL,
            repeated    INTEGER NOT NULL DEFAULT 1,
            quantity    TEXT,
            position    INTEGER NOT NULL DEFAULT 0,
            UNIQUE(practice_id, symbol)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_results (
            id          TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            symbol      TEXT NOT NULL,
            name        TEXT NOT NULL,
            unit        TEXT NOT NULL,
            formula     TEXT NOT NULL,
            position    INTEGER NOT NULL DEFAULT 0,
            UNIQUE(practice_id, symbol)
        )
        "#,
    )
    .execute(pool)
    .await?;

    add_column_if_missing(
        pool,
        "practice_quantities",
        "is_given",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "submission_measurements", "value_u", "REAL").await?;
    add_column_if_missing(pool, "submission_measurements", "appreciation", "REAL").await?;
    add_column_if_missing(pool, "submission_measurements", "appreciation_unit", "TEXT").await?;
    add_column_if_missing(pool, "practice_quantities", "replicas_per_point", "INTEGER").await?;
    add_column_if_missing(
        pool,
        "practice_quantities",
        "per_point",
        "INTEGER NOT NULL DEFAULT 1",
    )
    .await?;
    add_column_if_missing(
        pool,
        "submission_measurements",
        "point_index",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "submission_measurements",
        "operator_index",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    add_column_if_missing(
        pool,
        "instrument_scales",
        "u_cal_pct",
        "REAL NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "instrument_scales",
        "u_cal_fixed",
        "REAL NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "practice_quantities", "default_value", "REAL").await?;
    add_column_if_missing(pool, "practice_quantities", "slot_count", "INTEGER").await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_parts (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            title TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_sections (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            part_id TEXT REFERENCES practice_parts(id) ON DELETE SET NULL,
            title TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0
        )
        "#,
    )
    .execute(pool)
    .await?;
    add_column_if_missing(pool, "practice_parts", "analysis_kind", "TEXT").await?;
    for table in ["practices", "practice_parts"] {
        add_column_if_missing(pool, table, "config_json", "TEXT NOT NULL DEFAULT '{}'").await?;
    }
    for table in ["practice_parts", "practice_sections"] {
        add_column_if_missing(pool, table, "help_text", "TEXT NOT NULL DEFAULT ''").await?;
    }
    add_column_if_missing(
        pool,
        "practice_quantities",
        "removed",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_versions (
            id TEXT PRIMARY KEY,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            number INTEGER NOT NULL,
            definition_json TEXT NOT NULL,
            published_at TEXT NOT NULL,
            published_by TEXT,
            UNIQUE(practice_id, number)
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS practice_version_updates (
            id TEXT PRIMARY KEY,
            version_id TEXT NOT NULL REFERENCES practice_versions(id) ON DELETE CASCADE,
            updated_at TEXT NOT NULL,
            updated_by TEXT
        )
        "#,
    )
    .execute(pool)
    .await?;
    add_column_if_missing(
        pool,
        "practices",
        "current_version_id",
        "TEXT REFERENCES practice_versions(id)",
    )
    .await?;
    add_column_if_missing(
        pool,
        "submissions",
        "practice_version_id",
        "TEXT REFERENCES practice_versions(id)",
    )
    .await?;
    for table in DISPLAY_SYMBOL_TABLES {
        add_column_if_missing(pool, table, "display_symbol", "TEXT NOT NULL DEFAULT ''").await?;
    }
    add_column_if_missing(
        pool,
        "practice_quantities",
        "label_mode",
        "TEXT NOT NULL DEFAULT 'nombre'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_quantities",
        "input_widget",
        "TEXT NOT NULL DEFAULT 'teclado'",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_results",
        "compare_with",
        "TEXT NOT NULL DEFAULT ''",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_intermediates",
        "show_live",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_intermediates",
        "on_means",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    for table in ["practice_quantities", "practice_results"] {
        add_column_if_missing(
            pool,
            table,
            "section_id",
            "TEXT REFERENCES practice_sections(id) ON DELETE SET NULL",
        )
        .await?;
    }
    add_column_if_missing(
        pool,
        "course_practices",
        "enabled",
        "BOOLEAN NOT NULL DEFAULT TRUE",
    )
    .await?;

    add_column_if_missing(pool, "submissions", "subgroup_number", "INTEGER").await?;
    add_column_if_missing(
        pool,
        "courses",
        "acceptance_window_hours",
        "REAL NOT NULL DEFAULT 4",
    )
    .await?;
    add_column_if_missing(
        pool,
        "courses",
        "u_sig_figs",
        "TEXT NOT NULL DEFAULT 'auto'",
    )
    .await?;
    add_column_if_missing(pool, "courses", "notation", "TEXT NOT NULL DEFAULT 'auto'").await?;
    add_column_if_missing(
        pool,
        "courses",
        "results_published",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "grade_categories", "min_pct", "REAL").await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS report_members (
            submission_id TEXT NOT NULL REFERENCES submissions(id) ON DELETE CASCADE,
            user_id       TEXT NOT NULL REFERENCES users(id)       ON DELETE CASCADE,
            role          TEXT NOT NULL CHECK(role   IN ('owner', 'member')),
            status        TEXT NOT NULL CHECK(status IN ('pending', 'accepted', 'expired')),
            invited_at    TEXT NOT NULL,
            accepted_at   TEXT,
            PRIMARY KEY(submission_id, user_id)
        )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_report_members_user ON report_members(user_id, status)",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        CREATE UNIQUE INDEX IF NOT EXISTS idx_submissions_report_unique
        ON submissions(practice_id, group_id, subgroup_number)
        WHERE subgroup_number IS NOT NULL
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO report_members (submission_id, user_id, role, status, invited_at, accepted_at)
        SELECT s.id, s.submitted_by_user_id, 'owner', 'accepted', s.submitted_at, s.submitted_at
        FROM submissions s
        WHERE s.submitted_by_user_id IS NOT NULL
          AND NOT EXISTS (
              SELECT 1 FROM report_members rm
              WHERE rm.submission_id = s.id AND rm.user_id = s.submitted_by_user_id
          )
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query(
        r#"
        UPDATE users
        SET email = CASE username
            WHEN 'admin' THEN 'admin@quantify.local'
            WHEN 'docente' THEN 'docente@quantify.local'
            WHEN 'estudiante' THEN 'estudiante@quantify.local'
        END
        WHERE (email IS NULL OR email = '') AND username IN ('admin', 'docente', 'estudiante')
        "#,
    )
    .execute(pool)
    .await?;

    sqlx::query("UPDATE users SET email = NULL WHERE email = ''")
        .execute(pool)
        .await?;
    sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_users_email_unique ON users(email)")
        .execute(pool)
        .await?;
    add_column_if_missing(pool, "users", "document", "TEXT").await?;
    add_column_if_missing(pool, "users", "initial_password_until", "TEXT").await?;
    add_column_if_missing(
        pool,
        "users",
        "must_change_password",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    sqlx::query("CREATE UNIQUE INDEX IF NOT EXISTS idx_users_document_unique ON users(document)")
        .execute(pool)
        .await?;

    add_column_if_missing(pool, "practice_results", "tolerance", "REAL").await?;
    add_column_if_missing(
        pool,
        "practice_results",
        "tails",
        "TEXT NOT NULL DEFAULT 'dos'",
    )
    .await?;
    add_column_if_missing(pool, "practice_results", "tolerance_u", "REAL").await?;

    add_column_if_missing(
        pool,
        "practice_results",
        "is_final",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    create_course_staff(pool).await?;

    add_column_if_missing(
        pool,
        "practice_aggregates",
        "is_final",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;

    add_column_if_missing(
        pool,
        "practice_quantities",
        "has_uncertainty",
        "INTEGER NOT NULL DEFAULT 1",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_results",
        "has_uncertainty",
        "INTEGER NOT NULL DEFAULT 1",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_aggregates",
        "has_uncertainty",
        "INTEGER NOT NULL DEFAULT 1",
    )
    .await?;

    add_column_if_missing(
        pool,
        "practice_quantities",
        "optional",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_quantities",
        "per_determination",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_quantities",
        "fixed",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "practice_quantities", "default_u", "REAL").await?;
    add_column_if_missing(
        pool,
        "practice_quantities",
        "given_k",
        "REAL NOT NULL DEFAULT 2",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_subgroup_assignments",
        "self_assigned",
        "BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .await?;
    add_column_if_missing(
        pool,
        "practice_subgroup_assignments",
        "report_id",
        "TEXT REFERENCES submissions(id) ON DELETE CASCADE",
    )
    .await?;
    add_column_if_missing(
        pool,
        "course_practices",
        "show_reference",
        "INTEGER NOT NULL DEFAULT 0",
    )
    .await?;
    add_column_if_missing(pool, "course_practices", "week_start", "TEXT").await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS group_practice_dates (
            group_id TEXT NOT NULL REFERENCES lab_groups(id) ON DELETE CASCADE,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            session_date TEXT,
            due_date TEXT,
            updated_by TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(group_id, practice_id)
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS attendance_overrides (
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            present INTEGER NOT NULL CHECK(present IN (0, 1)),
            updated_by TEXT REFERENCES users(id) ON DELETE SET NULL,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(course_id, practice_id, user_id)
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS reference_values (
            id TEXT PRIMARY KEY,
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            practice_id TEXT NOT NULL REFERENCES practices(id) ON DELETE CASCADE,
            result_id TEXT NOT NULL,
            group_id TEXT REFERENCES lab_groups(id) ON DELETE CASCADE,
            subgroup_number INTEGER,
            value REAL NOT NULL,
            u_expanded REAL,
            k REAL NOT NULL DEFAULT 2,
            CHECK (subgroup_number IS NULL OR group_id IS NOT NULL)
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_reference_values_level ON reference_values \
         (course_id, practice_id, result_id, COALESCE(group_id, ''), COALESCE(subgroup_number, 0))",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS files (
            id TEXT PRIMARY KEY,
            owner_kind TEXT NOT NULL,
            owner_id TEXT NOT NULL,
            original_name TEXT NOT NULL,
            ext TEXT NOT NULL,
            size INTEGER NOT NULL,
            uploaded_by TEXT REFERENCES users(id) ON DELETE SET NULL,
            created_at TEXT NOT NULL
        )
        "#,
    )
    .execute(pool)
    .await?;
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_files_owner ON files (owner_kind, owner_id)")
        .execute(pool)
        .await?;
    create_institutes(pool).await?;
    assign_default_institute(pool).await?;
    leave_general_when_grouped(pool).await?;
    group_grade_components(pool).await?;
    add_column_if_missing(
        pool,
        "grade_components",
        "practice_id",
        "TEXT REFERENCES practices(id) ON DELETE SET NULL",
    )
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_grade_components_practice ON grade_components(practice_id)",
    )
    .execute(pool)
    .await?;
    add_column_if_missing(
        pool,
        "grade_scores",
        "source",
        "TEXT NOT NULL DEFAULT 'manual' CHECK(source IN ('manual', 'informe'))",
    )
    .await
}

fn grade_components_sql(table: &str) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS {table} (
            id TEXT PRIMARY KEY,
            category_id TEXT NOT NULL REFERENCES grade_categories(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            max_points REAL NOT NULL,
            weight_points REAL,
            position INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL
        )"
    )
}

async fn group_grade_components(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut tx = super::begin_write(pool).await?;
    if !has_column(&mut tx, "grade_components", "kind").await? {
        return Ok(());
    }
    let statements = [
        "INSERT INTO grade_categories (id, course_id, kind, name, equal_items, total_points, \
         position, created_at) SELECT lower(hex(randomblob(16))), course_id, kind, \
         upper(substr(kind, 1, 1)) || substr(kind, 2), 0, NULL, \
         CASE kind WHEN 'pregunta' THEN 1 WHEN 'informe' THEN 2 ELSE 3 END, MIN(created_at) \
         FROM grade_components GROUP BY course_id, kind"
            .to_string(),
        grade_components_sql("grade_components_v2"),
        "INSERT INTO grade_components_v2 (id, category_id, name, max_points, weight_points, \
         position, created_at) SELECT gc.id, cat.id, gc.name, gc.max_points, gc.weight_points, \
         gc.position, gc.created_at FROM grade_components gc \
         JOIN grade_categories cat ON cat.course_id = gc.course_id AND cat.kind = gc.kind"
            .to_string(),
        "CREATE TABLE grade_scores_v2 (
            component_id TEXT NOT NULL REFERENCES grade_components_v2(id) ON DELETE CASCADE,
            student_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            raw_points REAL NOT NULL,
            comment TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(component_id, student_id)
        )"
        .to_string(),
        "INSERT INTO grade_scores_v2 SELECT component_id, student_id, raw_points, comment, updated_at FROM grade_scores"
            .to_string(),
        "DROP TABLE grade_scores".to_string(),
        "DROP TABLE grade_components".to_string(),
        "ALTER TABLE grade_components_v2 RENAME TO grade_components".to_string(),
        "ALTER TABLE grade_scores_v2 RENAME TO grade_scores".to_string(),
    ];
    for sql in statements {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn leave_general_when_grouped(pool: &SqlitePool) -> anyhow::Result<()> {
    let redundant = "SELECT gm.group_id, gm.user_id FROM group_members gm \
         JOIN lab_groups g ON g.id = gm.group_id AND g.name = 'General' \
         WHERE EXISTS (SELECT 1 FROM group_members o JOIN lab_groups og ON og.id = o.group_id \
                       WHERE o.user_id = gm.user_id AND og.course_id = g.course_id \
                         AND og.name <> 'General')";
    let mut tx = super::begin_write(pool).await?;
    for sql in [
        "DELETE FROM practice_subgroup_assignments WHERE (group_id, user_id) IN ({redundant}) \
         AND (report_id IS NULL OR report_id IN (SELECT rm.submission_id FROM report_members rm \
              WHERE rm.user_id = practice_subgroup_assignments.user_id AND rm.status = 'pending'))",
        "DELETE FROM report_members WHERE status = 'pending' AND EXISTS ( \
         SELECT 1 FROM submissions s WHERE s.id = report_members.submission_id \
         AND (s.group_id, report_members.user_id) IN ({redundant}))",
        "UPDATE users SET default_group_id = NULL \
         WHERE (default_group_id, id) IN ({redundant})",
        "DELETE FROM group_members WHERE (group_id, user_id) IN ({redundant})",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql.replace("{redundant}", redundant)))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn create_institutes(pool: &SqlitePool) -> anyhow::Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS institutes (id TEXT PRIMARY KEY, name TEXT NOT NULL, name_key TEXT NOT NULL UNIQUE, created_at TEXT NOT NULL)",
    )
    .execute(pool)
    .await?;
    for table in ["courses", "practices"] {
        add_column_if_missing(
            pool,
            table,
            "institute_id",
            "TEXT REFERENCES institutes(id)",
        )
        .await?;
    }
    let mut tx = super::begin_write(pool).await?;
    let exists: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'institute_staff'",
    )
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_some() {
        return Ok(());
    }
    sqlx::query(
        r#"
        CREATE TABLE institute_staff (
            institute_id TEXT NOT NULL REFERENCES institutes(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            manager INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            PRIMARY KEY(institute_id, user_id)
        )
        "#,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO institutes (id, name, name_key, created_at)          SELECT 'instituto', 'Instituto', 'instituto', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')          WHERE NOT EXISTS (SELECT 1 FROM institutes)",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO institute_staff (institute_id, user_id, manager, created_at)          SELECT (SELECT id FROM institutes ORDER BY created_at, id LIMIT 1), id, 0,          strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM users WHERE role = 'docente'",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn assign_default_institute(pool: &SqlitePool) -> anyhow::Result<()> {
    for table in ["courses", "practices"] {
        let sql = format!(
            "UPDATE {table} SET institute_id =              (SELECT id FROM institutes ORDER BY created_at, id LIMIT 1) WHERE institute_id IS NULL"
        );
        sqlx::query(sqlx::AssertSqlSafe(sql)).execute(pool).await?;
    }
    Ok(())
}

async fn rename_tables_to_subgroups(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut tx = super::begin_write(pool).await?;
    rename_column(&mut tx, "lab_groups", "table_count", "subgroup_count").await?;
    if has_column(&mut tx, "submissions", "subgroup_number").await?
        && has_column(&mut tx, "submissions", "table_number").await?
    {
        sqlx::query(
            r#"
            UPDATE submissions SET table_number = NULL
            WHERE subgroup_number IS NULL AND table_number IS NOT NULL
              AND EXISTS (
                SELECT 1 FROM submissions o
                WHERE o.id != submissions.id
                  AND o.practice_id = submissions.practice_id
                  AND o.group_id = submissions.group_id
                  AND COALESCE(o.subgroup_number, o.table_number) = submissions.table_number
                  AND (o.subgroup_number IS NOT NULL OR o.rowid < submissions.rowid)
              )
            "#,
        )
        .execute(&mut *tx)
        .await?;
    }
    rename_column(&mut tx, "submissions", "table_number", "subgroup_number").await?;
    if has_column(&mut tx, "practice_table_assignments", "table_number").await? {
        if has_column(&mut tx, "practice_subgroup_assignments", "subgroup_number").await? {
            for sql in [
                "INSERT OR IGNORE INTO practice_subgroup_assignments \
                 (course_id, practice_id, group_id, user_id, subgroup_number, created_at, updated_at) \
                 SELECT course_id, practice_id, group_id, user_id, table_number, created_at, updated_at \
                 FROM practice_table_assignments",
                "DROP TABLE practice_table_assignments",
            ] {
                sqlx::query(sql).execute(&mut *tx).await?;
            }
        } else {
            for sql in [
                "ALTER TABLE practice_table_assignments RENAME COLUMN table_number TO subgroup_number",
                "ALTER TABLE practice_table_assignments RENAME TO practice_subgroup_assignments",
            ] {
                sqlx::query(sql).execute(&mut *tx).await?;
            }
        }
        sqlx::query(
            "DELETE FROM practice_subgroup_assignments WHERE subgroup_number > \
             (SELECT subgroup_count FROM lab_groups g WHERE g.id = practice_subgroup_assignments.group_id)",
        )
        .execute(&mut *tx)
        .await?;
    }
    if has_column(&mut tx, "user_default_tables", "table_number").await? {
        if !has_column(&mut tx, "group_members", "subgroup_number").await? {
            sqlx::query("ALTER TABLE group_members ADD COLUMN subgroup_number INTEGER")
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query(
            r#"
            UPDATE group_members SET subgroup_number = COALESCE(subgroup_number, (
                SELECT udt.table_number FROM user_default_tables udt
                WHERE udt.user_id = group_members.user_id AND udt.group_id = group_members.group_id
            ))
            "#,
        )
        .execute(&mut *tx)
        .await?;
        for sql in [
            "DROP TABLE user_default_tables",
            "UPDATE group_members SET subgroup_number = NULL WHERE subgroup_number > \
             (SELECT subgroup_count FROM lab_groups g WHERE g.id = group_members.group_id)",
        ] {
            sqlx::query(sql).execute(&mut *tx).await?;
        }
    }
    for table in ["practice_subgroup_members", "practice_subgroups"] {
        let drop = format!("DROP TABLE IF EXISTS {table}");
        sqlx::query(sqlx::AssertSqlSafe(drop))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn rename_column(
    conn: &mut sqlx::SqliteConnection,
    table: &str,
    old: &str,
    new: &str,
) -> anyhow::Result<()> {
    if !has_column(conn, table, old).await? {
        return Ok(());
    }
    let sql = if has_column(conn, table, new).await? {
        vec![
            format!("UPDATE {table} SET {new} = COALESCE({new}, {old})"),
            format!("ALTER TABLE {table} DROP COLUMN {old}"),
        ]
    } else {
        vec![format!("ALTER TABLE {table} RENAME COLUMN {old} TO {new}")]
    };
    for statement in sql {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn has_column(
    conn: &mut sqlx::SqliteConnection,
    table: &str,
    column: &str,
) -> anyhow::Result<bool> {
    let pragma = format!("PRAGMA table_info({table})");
    let rows: Vec<(i64, String, String, i64, Option<String>, i64)> =
        sqlx::query_as(sqlx::AssertSqlSafe(pragma))
            .fetch_all(&mut *conn)
            .await?;
    Ok(rows.iter().any(|(_, name, _, _, _, _)| name == column))
}

async fn create_course_staff(pool: &SqlitePool) -> anyhow::Result<()> {
    let mut tx = super::begin_write(pool).await?;
    let exists: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'course_staff'",
    )
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_some() {
        return Ok(());
    }
    sqlx::query(
        r#"
        CREATE TABLE course_staff (
            course_id TEXT NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            manager INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            PRIMARY KEY(course_id, user_id)
        )
        "#,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"
        INSERT INTO course_staff (course_id, user_id, manager, created_at)
        SELECT c.id, u.id, 1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
        FROM courses c CROSS JOIN users u
        WHERE u.role = 'docente'
        "#,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) const DISPLAY_SYMBOL_TABLES: [&str; 5] = [
    "practice_quantities",
    "practice_results",
    "practice_intermediates",
    "practice_point_results",
    "practice_aggregates",
];

async fn add_column_if_missing(
    pool: &SqlitePool,
    table: &str,
    column: &str,
    definition: &str,
) -> anyhow::Result<()> {
    if has_column(&mut *pool.acquire().await?, table, column).await? {
        return Ok(());
    }

    let alter = format!("ALTER TABLE {table} ADD COLUMN {column} {definition}");
    sqlx::query(sqlx::AssertSqlSafe(alter))
        .execute(pool)
        .await?;
    Ok(())
}
