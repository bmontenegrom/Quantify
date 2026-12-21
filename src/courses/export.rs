use chrono::{DateTime, FixedOffset, Utc};
use sqlx::{FromRow, SqlitePool};
use std::collections::HashMap;

/// ```
/// use quantify::courses::csv_number;
/// assert_eq!(csv_number(Some(7.5)), "7,5");
/// assert_eq!(csv_number(Some(7.125)), "7,125");
/// assert_eq!(csv_number(Some(59.996)), "59,996");
/// assert_eq!(csv_number(Some(10.0)), "10");
/// assert_eq!(csv_number(Some(1.0 / 3.0)), "0,33333");
/// assert_eq!(csv_number(Some(1234.567)), "1234,6");
/// assert_eq!(csv_number(Some(1234567.0)), "1234600");
/// assert_eq!(csv_number(Some(1.03125)), "1,0313");
/// assert_eq!(csv_number(Some(2.00005)), "2,0001");
/// assert_eq!(csv_number(Some(1.00185)), "1,0019");
/// assert_eq!(csv_number(Some(-1.00185)), "-1,0019");
/// assert_eq!(csv_number(Some(99999.5)), "100000");
/// assert_eq!(csv_number(Some(0.000012345)), "0,000012345");
/// assert_eq!(csv_number(Some(-7.125)), "-7,125");
/// assert_eq!(csv_number(Some(-2.0)), "-2");
/// assert_eq!(csv_number(Some(-0.0)), "0");
/// assert_eq!(csv_number(None), "");
/// ```
pub fn csv_number(value: Option<f64>) -> String {
    let Some(value) = value.filter(|v| v.is_finite()) else {
        return String::new();
    };
    if value == 0.0 {
        return "0".into();
    }
    let shortest = format!("{:e}", value.abs());
    let (mantissa, exp) = shortest.split_once('e').expect("formato exponencial");
    let digits = mantissa.replace('.', "");
    let rounded = if digits.len() <= 5 {
        value
    } else {
        let exp: i32 = exp.parse().expect("exponente entero");
        let mut kept: u64 = digits[..5].parse().expect("dígitos");
        if digits.as_bytes()[5] >= b'5' {
            kept += 1;
        }
        let magnitude: f64 = format!("{kept}e{}", exp - 4)
            .parse()
            .expect("número válido");
        magnitude.copysign(value)
    };
    rounded.to_string().replace('.', ",")
}

/// ```
/// use quantify::courses::csv_pct;
/// assert_eq!(csv_pct(Some(79.996)), "79,99");
/// assert_eq!(csv_pct(Some(75.0)), "75");
/// assert_eq!(csv_pct(Some(33.333333)), "33,33");
/// assert_eq!(csv_pct(None), "");
/// ```
pub fn csv_pct(value: Option<f64>) -> String {
    csv_number(value.map(|v| (v * 100.0 + 1e-9).floor() / 100.0))
}

/// ```
/// use quantify::courses::csv_text;
/// assert_eq!(csv_text("=1+1"), "'=1+1");
/// assert_eq!(csv_text("-x"), "'-x");
/// assert_eq!(csv_text("＝x"), "'＝x");
/// assert_eq!(csv_text("Ana"), "Ana");
/// assert_eq!(csv_text(""), "");
/// ```
pub fn csv_text(value: &str) -> String {
    const TRIGGERS: [char; 11] = ['=', '+', '-', '@', '\t', '\r', '\n', '＝', '＋', '－', '＠'];
    if value.starts_with(TRIGGERS) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}

/// ```
/// use chrono::{TimeZone, Utc};
/// use quantify::courses::uy_datetime;
/// let dt = Utc.with_ymd_and_hms(2026, 3, 10, 2, 30, 0).unwrap();
/// assert_eq!(uy_datetime(dt), "09/03/2026 23:30");
/// ```
pub fn uy_datetime(dt: DateTime<Utc>) -> String {
    let uy = FixedOffset::west_opt(3 * 3600).expect("UTC-3 es un desfase válido");
    dt.with_timezone(&uy).format("%d/%m/%Y %H:%M").to_string()
}

/// ```
/// use quantify::courses::export_file_name;
/// assert_eq!(export_file_name("libreta", "Física I/II", "2026"), "libreta-Física I-II-2026.csv");
/// assert_eq!(export_file_name("entregas", "A:B*C?\"D<E>F|G", "1/2"), "entregas-A-B-C--D-E-F-G-1-2.csv");
/// assert_eq!(export_file_name("libreta", "Curso", ""), "libreta-Curso.csv");
/// ```
pub fn export_file_name(kind: &str, course: &str, term: &str) -> String {
    let name = if term.is_empty() {
        format!("{kind}-{course}.csv")
    } else {
        format!("{kind}-{course}-{term}.csv")
    };
    name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-")
}

fn write_csv(header: Vec<String>, rows: Vec<Vec<String>>) -> anyhow::Result<Vec<u8>> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(b';')
        .terminator(csv::Terminator::CRLF)
        .quote_style(csv::QuoteStyle::Necessary)
        .from_writer(b"\xEF\xBB\xBF".to_vec());
    writer.write_record(&header)?;
    for row in rows {
        writer.write_record(&row)?;
    }
    Ok(writer.into_inner().map_err(|e| e.into_error())?)
}

fn document_cell(document: Option<String>, include_documents: bool) -> String {
    if include_documents {
        document.unwrap_or_else(|| "—".into())
    } else {
        String::new()
    }
}

pub async fn gradebook_csv(
    pool: &SqlitePool,
    course: super::Course,
    include_documents: bool,
) -> anyhow::Result<Vec<u8>> {
    let course_id = course.id.clone();
    let book = crate::submissions::course_gradebook(pool, course, None).await?;
    let documents: HashMap<String, Option<String>> = sqlx::query_as(
        "SELECT u.id, u.document FROM course_members cm JOIN users u ON u.id = cm.user_id \
         WHERE cm.course_id = ?1",
    )
    .bind(&course_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    let memberships: Vec<(String, String)> = sqlx::query_as(
        "SELECT gm.user_id, g.name FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
         WHERE g.course_id = ?1 AND g.name <> 'General' ORDER BY g.name",
    )
    .bind(&course_id)
    .fetch_all(pool)
    .await?;
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for (user, group) in memberships {
        groups.entry(user).or_default().push(group);
    }

    let categories: Vec<_> = book
        .categories
        .iter()
        .filter(|c| !c.items.is_empty())
        .collect();
    let mut header: Vec<String> = ["Cédula", "Nombre", "Email", "Grupos"]
        .map(String::from)
        .into();
    for category in &categories {
        for item in &category.items {
            header.push(format!(
                "{} · {} (/{})",
                category.name,
                item.name,
                csv_number(Some(item.max_points))
            ));
        }
    }
    for category in &categories {
        header.push(format!("{} (pts)", category.name));
        header.push(format!("{} %", category.name));
    }
    header.extend(["Total (pts)", "Total %", "Nota", "Estado"].map(String::from));
    for practice in &book.attendance_practices {
        header.push(format!("Asistencia · {}", practice.name));
    }
    header.push("Faltas".into());
    let header = header.iter().map(|h| csv_text(h)).collect();

    let rows = book
        .students
        .iter()
        .map(|summary| {
            let student = &summary.student;
            let document = documents.get(&student.id).cloned().flatten();
            let mut row = vec![
                csv_text(&document_cell(document, include_documents)),
                csv_text(&student.display_name),
                csv_text(student.email.as_deref().unwrap_or_default()),
                csv_text(
                    &groups
                        .get(&student.id)
                        .map(|g| g.join(", "))
                        .unwrap_or_default(),
                ),
            ];
            for category in &categories {
                for item in &category.items {
                    let raw = summary
                        .scores
                        .iter()
                        .find(|s| s.component_id == item.id)
                        .and_then(|s| s.raw_points);
                    row.push(csv_number(raw));
                }
            }
            for category in &categories {
                let total = summary
                    .totals_by_category
                    .iter()
                    .find(|t| t.category_id == category.id);
                row.push(csv_number(total.map(|t| t.points)));
                row.push(csv_pct(total.and_then(|t| t.pct)));
            }
            row.push(csv_number(Some(summary.total_points)));
            row.push(csv_pct(summary.total_pct));
            row.push(csv_text(summary.scale_label.as_deref().unwrap_or_default()));
            row.push(csv_text(summary.outcome.as_deref().unwrap_or_default()));
            for cell in &summary.attendance {
                row.push(
                    match cell.present {
                        Some(true) => "Asistió",
                        Some(false) => "Faltó",
                        None => "Pendiente",
                    }
                    .into(),
                );
            }
            let absences = summary
                .attendance
                .iter()
                .filter(|c| c.present == Some(false))
                .count();
            row.push(csv_number(Some(absences as f64)));
            row
        })
        .collect();
    write_csv(header, rows)
}

#[derive(FromRow)]
struct SubmissionRow {
    id: String,
    practice: String,
    group_name: String,
    subgroup_number: Option<i64>,
    subgroup_name: Option<String>,
    sender: String,
    sender_known: bool,
    student_name: String,
    status: String,
    submitted_at: DateTime<Utc>,
    score: Option<f64>,
    max_points: Option<f64>,
    entry_mode: String,
}

fn capitalized(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub async fn submissions_csv(
    pool: &SqlitePool,
    course_id: &str,
    include_documents: bool,
) -> anyhow::Result<Vec<u8>> {
    let submissions: Vec<SubmissionRow> = sqlx::query_as(
        "SELECT s.id, p.name AS practice, COALESCE(g.name, s.group_name) AS group_name, \
         s.subgroup_number, \
         (SELECT sn.name FROM subgroup_names sn WHERE sn.group_id = s.group_id \
          AND sn.number = s.subgroup_number) AS subgroup_name, \
         COALESCE(u.display_name, s.student_name) AS sender, \
         u.id IS NOT NULL AS sender_known, s.student_name, s.status, s.submitted_at, s.score, \
         (SELECT gc.max_points FROM grade_components gc \
          JOIN grade_categories cat ON cat.id = gc.category_id \
          WHERE cat.course_id = ?1 AND cat.kind = 'informe' AND gc.practice_id = s.practice_id) \
          AS max_points, \
         COALESCE(s.entry_mode, 'csv') AS entry_mode \
         FROM submissions s JOIN practices p ON p.id = s.practice_id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         LEFT JOIN users u ON u.id = s.submitted_by_user_id \
         WHERE COALESCE(s.course_id, g.course_id) = ?1 \
         ORDER BY p.name, group_name, s.subgroup_number, s.submitted_at",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    let members: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT rm.submission_id, u.display_name, u.document FROM report_members rm \
         JOIN users u ON u.id = rm.user_id \
         JOIN submissions s ON s.id = rm.submission_id \
         LEFT JOIN lab_groups g ON g.id = s.group_id \
         WHERE COALESCE(s.course_id, g.course_id) = ?1 AND rm.status = 'accepted' \
         ORDER BY u.display_name",
    )
    .bind(course_id)
    .fetch_all(pool)
    .await?;
    let mut by_submission: HashMap<String, (Vec<String>, Vec<Option<String>>)> = HashMap::new();
    for (submission, name, document) in members {
        let entry = by_submission.entry(submission).or_default();
        entry.0.push(name);
        entry.1.push(document);
    }

    let header = [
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
    .map(String::from)
    .into();
    let rows = submissions
        .into_iter()
        .map(|s| {
            let (names, documents) = by_submission.remove(&s.id).unwrap_or_else(|| {
                let name = if s.sender_known {
                    "—".into()
                } else {
                    s.student_name.clone()
                };
                (vec![name], vec![None])
            });
            let documents = if include_documents {
                documents
                    .into_iter()
                    .map(|d| d.unwrap_or_else(|| "—".into()))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                String::new()
            };
            let subgroup = match (s.subgroup_number, s.subgroup_name) {
                (Some(n), Some(name)) => format!("{n} · {name}"),
                (Some(n), None) => n.to_string(),
                (None, _) => String::new(),
            };
            vec![
                csv_text(&s.practice),
                csv_text(&s.group_name),
                csv_text(&subgroup),
                csv_text(&names.join(", ")),
                csv_text(&documents),
                csv_text(&s.sender),
                csv_text(&capitalized(&s.status)),
                uy_datetime(s.submitted_at),
                csv_number(s.score.filter(|_| s.status == "aprobada")),
                csv_number(s.max_points),
                if s.entry_mode == "form" {
                    "Formulario"
                } else {
                    "CSV"
                }
                .into(),
            ]
        })
        .collect();
    write_csv(header, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(bytes: &[u8]) -> Vec<Vec<String>> {
        assert!(bytes.starts_with(b"\xEF\xBB\xBF"));
        csv::ReaderBuilder::new()
            .delimiter(b';')
            .has_headers(false)
            .from_reader(&bytes[3..])
            .records()
            .map(|r| r.unwrap().iter().map(String::from).collect())
            .collect()
    }

    #[test]
    fn text_cells_get_formula_guard_numbers_do_not() {
        for trigger in [
            "=SUM(A1)", "+1", "-x", "@cmd", "\tx", "\rx", "\nx", "－x", "＠x",
        ] {
            assert_eq!(csv_text(trigger), format!("'{trigger}"));
        }
        assert_eq!(csv_number(Some(-3.5)), "-3,5");
        assert_eq!(csv_number(Some(0.0)), "0");
        assert_eq!(csv_number(Some(1234.567)), "1234,6");
    }

    #[test]
    fn awkward_text_stays_in_one_quoted_cell() {
        let tricky = "Grupo \"A\"; tarde\nsegundo";
        let bytes = write_csv(
            vec!["Nombre".into(), "Nota".into()],
            vec![vec![csv_text(tricky), csv_number(Some(7.5))]],
        )
        .unwrap();
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert_eq!(
            text,
            "Nombre;Nota\r\n\"Grupo \"\"A\"\"; tarde\nsegundo\";7,5\r\n"
        );
        assert_eq!(
            parse(&bytes),
            vec![vec!["Nombre", "Nota"], vec![tricky, "7,5"]]
        );
    }

    #[test]
    fn an_empty_export_keeps_bom_and_headers() {
        let bytes = write_csv(vec!["A".into(), "B".into()], vec![]).unwrap();
        assert_eq!(bytes, b"\xEF\xBB\xBFA;B\r\n");
    }
}
