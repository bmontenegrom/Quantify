use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use anyhow::Context;
use calamine::{Ods, Reader};
use chrono::Utc;
use serde::Serialize;
use sqlx::{SqliteConnection, SqlitePool};
use uuid::Uuid;

use super::{candidate, enroll_in_course, insert_group, join_group, CreateGroup, EnrollmentBlock};
use crate::users::{normalize_document, title_case, Role};

#[derive(Debug, Serialize)]
pub struct ImportRow {
    pub line: usize,
    pub document: String,
    pub name: String,
    pub group: String,
    pub status: &'static str,
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher: Option<EnrolledTeacher>,
}

#[derive(Debug, Serialize)]
pub struct EnrolledTeacher {
    pub id: String,
    pub name: String,
    pub stops_managing: bool,
}

pub type AcceptedTeachers = HashMap<String, bool>;

pub(super) fn accepts(accepted: &AcceptedTeachers, user_id: &str, stops_managing: bool) -> bool {
    accepted
        .get(user_id)
        .is_some_and(|stops| *stops || !stops_managing)
}

#[derive(Debug)]
pub enum NotAccepted {
    Import,
    Enrollment,
}

impl std::fmt::Display for NotAccepted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Import => {
                "Cambió alguna cuenta desde la vista previa: volvé a leer el archivo con «Vista previa» antes de confirmar."
            }
            Self::Enrollment => {
                "La cuenta de esa persona cambió y no se inscribió. Volvé a tocar «Inscribir» para ver el aviso actualizado."
            }
        })
    }
}

impl std::error::Error for NotAccepted {}

#[derive(Debug, Serialize)]
pub struct MissingMember {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Serialize)]
pub struct ImportReport {
    pub applied: bool,
    pub rows: Vec<ImportRow>,
    pub groups_to_create: Vec<String>,
    pub missing: Vec<MissingMember>,
}

pub const INITIAL_PASSWORD_DAYS: i64 = 30;

struct SheetRow {
    line: usize,
    group: String,
    document: String,
    name: String,
}

pub fn group_key(name: &str) -> String {
    fold(&name.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn fold(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            other => other,
        })
        .collect()
}

const MAX_CONTENT_BYTES: u64 = 20 * 1024 * 1024;

fn check_content_size(bytes: &[u8]) -> anyhow::Result<()> {
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).context("el archivo no es un ODS válido")?;
    let content = zip
        .by_name("content.xml")
        .context("el archivo no es un ODS válido")?;
    let size = std::io::copy(
        &mut std::io::Read::take(content, MAX_CONTENT_BYTES + 1),
        &mut std::io::sink(),
    )
    .context("el archivo no es un ODS válido")?;
    anyhow::ensure!(size <= MAX_CONTENT_BYTES, "el ODS es demasiado grande");
    Ok(())
}

fn read_sheet(bytes: &[u8]) -> anyhow::Result<Vec<SheetRow>> {
    check_content_size(bytes)?;
    let mut book = Ods::new(Cursor::new(bytes)).context("el archivo no es un ODS válido")?;
    let range = book
        .worksheet_range_at(0)
        .context("el ODS no tiene hojas")?
        .context("no se pudo leer la hoja del ODS")?;
    let first_row = range.start().map_or(0, |(row, _)| row as usize);
    let cells: Vec<Vec<String>> = range
        .rows()
        .map(|row| {
            row.iter()
                .map(|c| c.to_string().trim().to_string())
                .collect()
        })
        .collect();
    let column = |header: &[String], name: &str| header.iter().position(|h| fold(h) == name);
    let (start, group, document, name) = cells
        .iter()
        .enumerate()
        .find_map(|(i, header)| {
            Some((
                i,
                column(header, "horario")?,
                column(header, "documento")?,
                column(header, "nombre")?,
            ))
        })
        .context("no se encontró el encabezado Horario | Documento | Nombre")?;
    let cell = |row: &[String], i: usize| row.get(i).cloned().unwrap_or_default();
    Ok(cells
        .iter()
        .enumerate()
        .skip(start + 1)
        .filter(|(_, row)| !cell(row, document).is_empty() || !cell(row, name).is_empty())
        .map(|(i, row)| SheetRow {
            line: first_row + i + 1,
            group: cell(row, group),
            document: cell(row, document),
            name: cell(row, name),
        })
        .collect())
}

struct Course<'a> {
    id: &'a str,
    groups: HashMap<String, String>,
    created: Vec<String>,
}

impl Course<'_> {
    async fn group_id(
        &mut self,
        conn: &mut SqliteConnection,
        name: &str,
    ) -> anyhow::Result<String> {
        if let Some(id) = self.groups.get(&group_key(name)) {
            return Ok(id.clone());
        }
        let group = insert_group(
            conn,
            self.id,
            CreateGroup {
                name: name.to_string(),
                subgroup_count: None,
                group_type: None,
                ..Default::default()
            },
        )
        .await?;
        self.groups.insert(group_key(name), group.id.clone());
        self.created.push(name.to_string());
        Ok(group.id)
    }
}

async fn other_group(
    conn: &mut SqliteConnection,
    course_id: &str,
    user_id: &str,
    group: &str,
) -> anyhow::Result<Option<String>> {
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT g.name FROM group_members gm JOIN lab_groups g ON g.id = gm.group_id \
         WHERE g.course_id = ?1 AND gm.user_id = ?2 AND g.name <> 'General'",
    )
    .bind(course_id)
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    let group = group_key(group);
    if names.iter().any(|name| group_key(name) == group) {
        return Ok(None);
    }
    Ok(names.into_iter().next())
}

pub(super) async fn in_group(
    conn: &mut SqliteConnection,
    group_id: &str,
    user_id: &str,
) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM group_members WHERE group_id = ?1 AND user_id = ?2)",
    )
    .bind(group_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

fn words(name: &str) -> HashSet<String> {
    fold(name)
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

struct Undocumented {
    display_name: String,
    email: Option<String>,
    words: HashSet<String>,
}

async fn undocumented_accounts(conn: &mut SqliteConnection) -> anyhow::Result<Vec<Undocumented>> {
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT display_name, email FROM users WHERE document IS NULL AND role <> 'admin'",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(display_name, email)| Undocumented {
            words: words(&display_name),
            display_name,
            email,
        })
        .filter(|account| account.words.len() >= 2)
        .collect())
}

fn block_message(block: EnrollmentBlock) -> &'static str {
    match block {
        EnrollmentBlock::Admin => "la cédula ya es de una cuenta de personal",
        EnrollmentBlock::ManagesInstitute => {
            "administra el instituto del curso: la inscribe un admin u otra persona que lo administre"
        }
        EnrollmentBlock::CourseStaff => {
            "es docente de este curso: para inscribirla, primero hay que quitarla del personal"
        }
        EnrollmentBlock::OwnReports => {
            "tiene entregas propias en este curso: no se puede inscribir mientras existan"
        }
    }
}

async fn create_student(
    conn: &mut SqliteConnection,
    document: &str,
    name: &str,
) -> anyhow::Result<String> {
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO users (id, username, email, display_name, role, password_hash, created_at, \
         document, must_change_password, initial_password_until) \n         VALUES (?1, ?1, NULL, ?3, 'estudiante', ?4, ?5, ?2, 1, ?6)",
    )
    .bind(&id)
    .bind(document)
    .bind(name)
    .bind("")
    .bind(Utc::now())
    .bind(Utc::now() + chrono::Duration::days(INITIAL_PASSWORD_DAYS))
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

pub async fn import_members(
    pool: &SqlitePool,
    course_id: &str,
    bytes: &[u8],
    accepted: Option<&AcceptedTeachers>,
    only_plain: bool,
) -> anyhow::Result<ImportReport> {
    let sheet = read_sheet(bytes)?;
    let mut variants: HashMap<String, HashSet<(String, String)>> = HashMap::new();
    for row in &sheet {
        if let Some(document) = normalize_document(&row.document) {
            variants
                .entry(document)
                .or_default()
                .insert((group_key(&row.name), group_key(&row.group)));
        }
    }
    let mut first_line: HashMap<String, usize> = HashMap::new();
    let mut tx = crate::db::begin_write(pool).await?;
    super::ensure_course_open(&mut tx, course_id).await?;
    let groups: Vec<(String, String)> =
        sqlx::query_as("SELECT name, id FROM lab_groups WHERE course_id = ?1")
            .bind(course_id)
            .fetch_all(&mut *tx)
            .await?;
    let mut course = Course {
        id: course_id,
        groups: groups
            .into_iter()
            .map(|(name, id)| (group_key(&name), id))
            .collect(),
        created: Vec::new(),
    };
    let undocumented = undocumented_accounts(&mut tx).await?;
    let mut rows = Vec::with_capacity(sheet.len());
    for row in sheet {
        let name = title_case(&row.name);
        let group = row.group.split_whitespace().collect::<Vec<_>>().join(" ");
        let document = normalize_document(&row.document);
        let mut out = ImportRow {
            line: row.line,
            document: document.clone().unwrap_or(row.document),
            name: name.clone(),
            group: group.clone(),
            status: "error",
            message: None,
            teacher: None,
        };
        let problem = match &document {
            None => Some("la cédula falta o no es válida".to_string()),
            Some(_) if name.is_empty() => Some("falta el nombre".to_string()),
            Some(_) if group.is_empty() || group == "---" => Some("falta el horario".to_string()),
            Some(_) if group_key(&group) == "general" => {
                Some("el horario no puede llamarse General".to_string())
            }
            Some(d) if variants.get(d).is_some_and(|v| v.len() > 1) => {
                out.status = "aviso";
                Some("la cédula aparece más de una vez en el archivo con otros datos".to_string())
            }
            Some(d) if first_line.contains_key(d) => {
                out.status = "aviso";
                Some(format!("fila repetida: se toma la fila {}", first_line[d]))
            }
            Some(_) => None,
        };
        if let Some(message) = problem {
            out.message = Some(message);
            rows.push(out);
            continue;
        }
        let document = document.unwrap_or_default();
        let existing: Option<String> =
            sqlx::query_scalar("SELECT id FROM users WHERE document = ?1")
                .bind(&document)
                .fetch_optional(&mut *tx)
                .await?;
        let account = match &existing {
            Some(id) => candidate(&mut tx, course_id, id).await?,
            None => None,
        };
        let who = match &account {
            Some(a) if a.role == Role::Docente => format!("{} ", a.display_name),
            _ => String::new(),
        };
        if let Some(block) = account.as_ref().and_then(|a| a.block(only_plain)) {
            out.status = "aviso";
            out.message = Some(format!("{who}{}", block_message(block)));
            rows.push(out);
            continue;
        }
        let user_id = match existing {
            Some(id) => {
                if let Some(other) = other_group(&mut tx, course_id, &id, &group).await? {
                    out.status = "aviso";
                    out.message = Some(format!("{who}ya está en el grupo {other} del curso"));
                    rows.push(out);
                    continue;
                }
                id
            }
            None if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
            )
            .bind(&document)
            .fetch_one(&mut *tx)
            .await? =>
            {
                out.status = "aviso";
                out.message = Some("la cédula es el usuario de otra cuenta".to_string());
                rows.push(out);
                continue;
            }
            None => {
                let row_words = words(&name);
                if let Some(account) = undocumented.iter().find(|a| a.words.is_subset(&row_words)) {
                    out.status = "aviso";
                    out.message = Some(format!(
                        "puede ser la cuenta sin cédula de {} ({}): si es la misma persona, pedile al admin que le cargue la cédula y volvé a importar; si no, creá la cuenta a mano y pedile al admin que le cargue la cédula",
                        account.display_name,
                        account.email.as_deref().unwrap_or("sin email")
                    ));
                    rows.push(out);
                    continue;
                }
                out.status = "nuevo";
                create_student(&mut tx, &document, &name).await?
            }
        };
        let group_id = course.group_id(&mut tx, &group).await?;
        if let Some(account) = account {
            out.status = if account.enrolled && in_group(&mut tx, &group_id, &user_id).await? {
                "ya_inscripto"
            } else {
                "inscribir"
            };
            if account.role == Role::Docente && !account.enrolled {
                let also = if account.manages_institute {
                    " y deja de administrar este curso"
                } else {
                    ""
                };
                out.message = Some(format!(
                    "{who}es una cuenta docente: se inscribe como estudiante{also}"
                ));
                out.teacher = Some(EnrolledTeacher {
                    id: user_id.clone(),
                    name: account.display_name,
                    stops_managing: account.manages_institute,
                });
            }
        }
        join_group(&mut tx, &group_id, &user_id).await?;
        enroll_in_course(&mut tx, course_id, &user_id).await?;
        first_line.insert(document, row.line);
        rows.push(out);
    }
    let in_file: HashSet<&str> = rows.iter().map(|r| r.document.as_str()).collect();
    let members: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.document FROM course_members cm \
         JOIN users u ON u.id = cm.user_id \
         WHERE cm.course_id = ?1 AND u.role <> 'admin' ORDER BY u.display_name",
    )
    .bind(course_id)
    .fetch_all(&mut *tx)
    .await?;
    let missing = members
        .into_iter()
        .filter(|(_, _, document)| !document.as_deref().is_some_and(|d| in_file.contains(d)))
        .map(|(id, display_name, _)| MissingMember { id, display_name })
        .collect();
    if let Some(accepted) = accepted {
        let expected = |t: &EnrolledTeacher| accepts(accepted, &t.id, t.stops_managing);
        if !rows.iter().filter_map(|r| r.teacher.as_ref()).all(expected) {
            return Err(NotAccepted::Import.into());
        }
        tx.commit().await?;
    }
    Ok(ImportReport {
        applied: accepted.is_some(),
        rows,
        groups_to_create: course.created,
        missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn an_ods_whose_content_inflates_past_the_limit_is_rejected() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("content.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&vec![b' '; MAX_CONTENT_BYTES as usize + 1])
            .unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let error = read_sheet(&bytes).err().unwrap().to_string();
        assert_eq!(error, "el ODS es demasiado grande");
    }
}
