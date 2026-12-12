use super::PracticeDefinition;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqlitePool;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

const COSMETIC_KEYS: [&str; 11] = [
    "description",
    "name",
    "title",
    "help_text",
    "tolerance",
    "display_symbols",
    "label_mode",
    "input_widget",
    "compare_with",
    "show_live",
    "tolerance_u",
];
const VOLATILE_KEYS: [&str; 3] = ["status", "current_version", "position"];
const FREELY_ORDERED: [&str; 5] = [
    "quantities",
    "results",
    "parts",
    "sections",
    "point_results",
];

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftChangeKind {
    None,
    Cosmetic,
    Structural,
}

#[derive(Debug, PartialEq)]
pub struct DefinitionComparison {
    pub kind: DraftChangeKind,
    pub changes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DraftChanges {
    pub version: i64,
    pub kind: DraftChangeKind,
    pub changes: Vec<String>,
    pub fingerprint: String,
    pub submissions: i64,
    pub version_submissions: i64,
    pub last_update: Option<VersionUpdate>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct VersionUpdate {
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub updated_by: Option<String>,
}

struct Item {
    id: String,
    label: String,
    formula: Option<String>,
}

fn strip(value: &mut Value, keys: &[&str]) {
    match value {
        Value::Object(object) => {
            for key in keys {
                object.remove(*key);
            }
            object
                .iter_mut()
                .filter(|(key, _)| key.as_str() != "display_symbols")
                .for_each(|(_, v)| strip(v, keys));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| strip(v, keys)),
        _ => {}
    }
}

fn shape<T: Serialize>(value: &T, keys: &[&str]) -> anyhow::Result<Value> {
    let mut value = serde_json::to_value(value)?;
    strip(&mut value, keys);
    Ok(value)
}

fn sort_strings(value: Option<&mut Value>) {
    if let Some(Value::Array(items)) = value {
        items.sort_by_key(|item| item.to_string());
    }
}

fn ignoring_order(mut definition: Value) -> Value {
    for key in FREELY_ORDERED {
        if let Some(Value::Array(items)) = definition.get_mut(key) {
            items.sort_by_key(|item| item["id"].to_string());
            if key == "sections" {
                for section in items.iter_mut() {
                    sort_strings(section.get_mut("quantities"));
                    sort_strings(section.get_mut("results"));
                }
            }
        }
    }
    definition
}

fn without_determination_looks(definition: &PracticeDefinition) -> PracticeDefinition {
    let plain = |d: &mut Option<super::Determinations>| {
        if let Some(d) = d {
            d.label.clear();
            d.display = Default::default();
        }
    };
    let mut normal = with_effective_k(definition);
    plain(&mut normal.determinations);
    for part in &mut normal.parts {
        plain(&mut part.determinations);
    }
    normal
}

fn with_effective_k(definition: &PracticeDefinition) -> PracticeDefinition {
    let mut normal = definition.clone();
    for q in &mut normal.quantities {
        if !(q.is_given && q.has_uncertainty && super::valid_k(q.given_k)) {
            q.given_k = crate::uncertainty::DEFAULT_K;
        }
    }
    let used = definition.parts.is_empty() || has_content(&definition.shared_view());
    let default = crate::uncertainty::Coverage::K(crate::uncertainty::DEFAULT_K);
    normal.expansion =
        (used && definition.coverage() != default).then(|| definition.coverage().into());
    normal.compatibility =
        (definition.alpha() != super::DEFAULT_ALPHA).then(|| super::Compatibility {
            alpha: definition.alpha(),
        });
    let weighted = |r: &Option<super::RegressionConfig>| {
        r.as_ref()
            .is_some_and(|r| r.weighted)
            .then_some(super::RegressionConfig { weighted: true })
    };
    let regression = super::REGRESSION_KIND;
    normal.regression = weighted(&definition.regression).filter(|_| {
        definition.parts.is_empty() && definition.analysis_kind.as_deref() == Some(regression)
    });
    for (part, original) in normal.parts.iter_mut().zip(&definition.parts) {
        part.expansion = definition
            .part_has_content(original)
            .then(|| definition.part_view(original).coverage().into());
        part.regression = weighted(&definition.part_view(original).regression)
            .filter(|_| definition.part_kind(original) == regression);
    }
    normal
}

fn weighted(regression: &Option<super::RegressionConfig>) -> bool {
    regression.as_ref().is_some_and(|r| r.weighted)
}

fn regression_views(def: &PracticeDefinition) -> Vec<(Option<&super::PracticePart>, bool)> {
    if def.parts.is_empty() {
        let regression = def.analysis_kind.as_deref() == Some(super::REGRESSION_KIND);
        return regression
            .then_some((None, weighted(&def.regression)))
            .into_iter()
            .collect();
    }
    def.parts
        .iter()
        .filter(|p| def.part_kind(p) == super::REGRESSION_KIND)
        .map(|p| (Some(p), weighted(&def.part_view(p).regression)))
        .collect()
}

fn regression_changes(published: &PracticeDefinition, draft: &PracticeDefinition) -> Vec<String> {
    if published.analysis_kind != draft.analysis_kind {
        return Vec::new();
    }
    let label = |weighted: bool| if weighted { "ponderada" } else { "común" };
    let before = regression_views(published);
    let unmatched = before
        .first()
        .map_or(weighted(&published.regression), |(_, w)| *w);
    regression_views(draft)
        .into_iter()
        .filter_map(|(part, weighted)| {
            if part.is_some_and(|p| {
                !published.parts.is_empty() && published.parts.iter().all(|q| q.id != p.id)
            }) {
                return None;
            }
            let old = before
                .iter()
                .find(|(p, _)| p.map(|p| &p.id) == part.map(|p| &p.id))
                .map_or(unmatched, |(_, w)| *w);
            let change = format!("({} → {})", label(old), label(weighted));
            (old != weighted).then(|| match part {
                Some(p) => format!("Cambia la regresión de la parte {} {change}", p.title),
                None => format!("Cambia la regresión {change}"),
            })
        })
        .collect()
}

fn has_content(view: &PracticeDefinition) -> bool {
    !(view.quantities.is_empty()
        && view.results.is_empty()
        && view.intermediates.is_empty()
        && view.point_results.is_empty()
        && view.aggregates.is_empty())
}

fn coverage_text(c: crate::uncertainty::Coverage) -> String {
    let number = |x: f64| x.to_string().replace('.', ",");
    match c {
        crate::uncertainty::Coverage::K(k) => format!("k = {}", number(k)),
        crate::uncertainty::Coverage::T(p) => format!("t {} %", number(p)),
    }
}

fn k_changes(original: [&PracticeDefinition; 2], normal: [&PracticeDefinition; 2]) -> Vec<String> {
    let [published, draft] = original;
    let change = |from, to| format!("({} → {})", coverage_text(from), coverage_text(to));
    let practice_changed = published.coverage() != draft.coverage();
    let mut inherited = normal[0].expansion != normal[1].expansion;
    let mut parts = Vec::new();
    for new in &normal[1].parts {
        let Some(old) = normal[0].parts.iter().find(|p| p.id == new.id) else {
            continue;
        };
        let find = |def: &PracticeDefinition| def.parts.iter().find(|p| p.id == new.id).cloned();
        let (Some(old_part), Some(new_part)) = (find(published), find(draft)) else {
            continue;
        };
        let (from, to) = (
            published.part_view(&old_part).coverage(),
            draft.part_view(&new_part).coverage(),
        );
        if old.expansion == new.expansion || from == to {
            continue;
        }
        let own = [&old_part, &new_part]
            .iter()
            .any(|p| p.expansion.as_ref().is_some_and(super::Expansion::is_valid));
        if own || !practice_changed {
            parts.push(format!(
                "Cambia la incertidumbre expandida de la parte {} {}",
                new.title,
                change(from, to)
            ));
        } else {
            inherited = true;
        }
    }
    let practice = (practice_changed && inherited).then(|| {
        format!(
            "Cambia la incertidumbre expandida {}",
            change(published.coverage(), draft.coverage())
        )
    });
    practice.into_iter().chain(parts).collect()
}

fn structure(definition: &PracticeDefinition) -> anyhow::Result<Value> {
    let keys = [VOLATILE_KEYS.as_slice(), COSMETIC_KEYS.as_slice()].concat();
    Ok(ignoring_order(shape(
        &without_determination_looks(definition),
        &keys,
    )?))
}

fn section_members(definition: &PracticeDefinition) -> BTreeMap<&str, (Option<&str>, Vec<&str>)> {
    definition
        .sections
        .iter()
        .map(|section| {
            let quantities = section.quantities.iter().filter_map(|symbol| {
                let found = definition.quantities.iter().find(|q| &q.symbol == symbol);
                found.map(|q| q.id.as_str())
            });
            let results = section.results.iter().filter_map(|symbol| {
                let found = definition.results.iter().find(|r| &r.symbol == symbol);
                found.map(|r| r.id.as_str())
            });
            let mut members: Vec<&str> = quantities.chain(results).collect();
            members.sort_unstable();
            (section.id.as_str(), (section.part_id.as_deref(), members))
        })
        .collect()
}

pub fn draft_fingerprint(draft: &PracticeDefinition) -> anyhow::Result<String> {
    let mut hasher = DefaultHasher::new();
    shape(draft, &["status", "current_version"])?
        .to_string()
        .hash(&mut hasher);
    Ok(format!("{:x}", hasher.finish()))
}

fn diff_items<T: Serialize>(
    what: &str,
    order: Option<&str>,
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> Item,
    changes: &mut Vec<String>,
) -> anyhow::Result<()> {
    let ignored = [COSMETIC_KEYS.as_slice(), &["position", "tails"]].concat();
    let old: Vec<(Item, &T)> = before.iter().map(|x| (key(x), x)).collect();
    let new: Vec<Item> = after.iter().map(&key).collect();
    for (item, value) in new.iter().zip(after) {
        match old.iter().find(|(o, _)| o.id == item.id) {
            None => changes.push(format!("Se agrega {what} {}", item.label)),
            Some((o, _)) if o.formula != item.formula => {
                changes.push(format!("Cambia la fórmula de {}", item.label));
            }
            Some((_, previous)) if shape(*previous, &ignored)? != shape(value, &ignored)? => {
                changes.push(format!("Cambia {what} {}", item.label));
            }
            Some(_) => {}
        }
    }
    for (item, _) in &old {
        if !new.iter().any(|n| n.id == item.id) {
            changes.push(format!("Se quita {what} {}", item.label));
        }
    }
    if let Some(list) = order {
        let kept_old = old.iter().map(|(o, _)| o.id.as_str());
        let kept_old: Vec<&str> = kept_old
            .filter(|id| new.iter().any(|n| n.id == *id))
            .collect();
        let kept_new = new.iter().map(|n| n.id.as_str());
        let kept_new: Vec<&str> = kept_new.filter(|id| kept_old.contains(id)).collect();
        if kept_old != kept_new {
            changes.push(format!("Cambia el orden de {list}"));
        }
    }
    Ok(())
}

fn with_formula(id: &str, symbol: &str, formula: &str) -> Item {
    Item {
        id: id.to_string(),
        label: symbol.to_string(),
        formula: Some(formula.to_string()),
    }
}

fn list_changes(
    published: &PracticeDefinition,
    draft: &PracticeDefinition,
) -> anyhow::Result<Vec<String>> {
    let mut changes = Vec::new();
    if published.analysis_kind != draft.analysis_kind {
        changes.push("Cambia el tipo de análisis".to_string());
    }
    if (&published.x_formula, &published.y_formula) != (&draft.x_formula, &draft.y_formula) {
        changes.push("Cambian los ejes de la regresión".to_string());
    }
    let original = [published, draft];
    let (published, draft) = (
        &without_determination_looks(published),
        &without_determination_looks(draft),
    );
    if published.determinations != draft.determinations {
        changes.push("Cambian las determinaciones".to_string());
    }
    changes.extend(k_changes(original, [published, draft]));
    changes.extend(regression_changes(original[0], original[1]));
    let without_k = |parts: &[super::PracticePart]| -> Vec<super::PracticePart> {
        parts
            .iter()
            .map(|p| super::PracticePart {
                expansion: None,
                regression: None,
                ..p.clone()
            })
            .collect()
    };
    diff_items(
        "la parte",
        None,
        &without_k(&published.parts),
        &without_k(&draft.parts),
        |p| Item {
            id: p.id.clone(),
            label: p.title.clone(),
            formula: None,
        },
        &mut changes,
    )?;
    diff_items(
        "la magnitud",
        None,
        &published.quantities,
        &draft.quantities,
        |q| Item {
            id: q.id.clone(),
            label: q.symbol.clone(),
            formula: None,
        },
        &mut changes,
    )?;
    diff_items(
        "el mensurando",
        None,
        &published.results,
        &draft.results,
        |r| with_formula(&r.id, &r.symbol, &r.formula),
        &mut changes,
    )?;
    diff_items(
        "la intermedia",
        Some("las intermedias"),
        &published.intermediates,
        &draft.intermediates,
        |i| with_formula(&i.id, &i.symbol, &i.formula),
        &mut changes,
    )?;
    diff_items(
        "el resultado por punto",
        None,
        &published.point_results,
        &draft.point_results,
        |p| with_formula(&p.id, &p.symbol, &p.formula),
        &mut changes,
    )?;
    diff_items(
        "el agregado",
        Some("los agregados"),
        &published.aggregates,
        &draft.aggregates,
        |a| with_formula(&a.id, &a.symbol, &a.formula),
        &mut changes,
    )?;
    diff_items(
        "la curva",
        Some("las curvas"),
        &published.curves,
        &draft.curves,
        |c| Item {
            id: c.id.clone(),
            label: format!("{} vs {}", c.y_formula, c.x_formula),
            formula: None,
        },
        &mut changes,
    )?;
    if section_members(published) != section_members(draft) {
        changes.push("Cambia la organización en secciones".to_string());
    }
    Ok(changes)
}

fn tolerance_changes(published: &PracticeDefinition, draft: &PracticeDefinition) -> Vec<String> {
    let alpha = (published.alpha() != draft.alpha()).then(|| {
        format!(
            "Cambia la significación ({} % → {} %)",
            published.alpha(),
            draft.alpha()
        )
    });
    let results = draft.results.iter().flat_map(|result| {
        let before = published.results.iter().find(|r| r.id == result.id);
        [
            before
                .is_some_and(|r| r.tolerance != result.tolerance)
                .then(|| format!("Cambia la tolerancia de {}", result.symbol)),
            before
                .is_some_and(|r| r.tails != result.tails)
                .then(|| format!("Cambian las colas de {}", result.symbol)),
            before
                .is_some_and(|r| r.tolerance_u != result.tolerance_u)
                .then(|| format!("Cambia la tolerancia de U de {}", result.symbol)),
        ]
        .into_iter()
        .flatten()
    });
    alpha.into_iter().chain(results).collect()
}

fn display_changes(published: &PracticeDefinition, draft: &PracticeDefinition) -> Vec<String> {
    let before: std::collections::BTreeSet<&str> =
        super::display::version_symbols(published).collect();
    let after: std::collections::BTreeSet<&str> = super::display::version_symbols(draft).collect();
    let symbols = before
        .intersection(&after)
        .filter(|symbol| {
            published.display_symbols.get(**symbol) != draft.display_symbols.get(**symbol)
        })
        .map(|symbol| format!("Cambia cómo se muestra {symbol}"));
    let quantities = draft.quantities.iter().flat_map(|new| {
        let old = published.quantities.iter().find(|q| q.id == new.id);
        let label = old
            .filter(|q| q.label_mode != new.label_mode)
            .map(|_| format!("Cambia el rótulo de {}", new.symbol));
        let widget = old
            .filter(|q| q.input_widget != new.input_widget)
            .map(|_| format!("Cambia la entrada de {}", new.symbol));
        label.into_iter().chain(widget)
    });
    let comparisons = draft.results.iter().filter_map(|new| {
        let old = published.results.iter().find(|r| r.id == new.id)?;
        (old.compare_with != new.compare_with)
            .then(|| format!("Cambia con qué se compara {}", new.symbol))
    });
    let live = draft.intermediates.iter().filter_map(|new| {
        let old = published.intermediates.iter().find(|i| i.id == new.id)?;
        (old.show_live != new.show_live)
            .then(|| format!("Cambia si {} se muestra en vivo", new.symbol))
    });
    let part_help = draft.parts.iter().filter_map(|new| {
        let old = published.parts.iter().find(|p| p.id == new.id)?;
        (old.help_text != new.help_text)
            .then(|| format!("Cambia la ayuda de la parte {}", new.title))
    });
    let section_help = draft.sections.iter().filter_map(|new| {
        let old = published.sections.iter().find(|s| s.id == new.id)?;
        (old.help_text != new.help_text)
            .then(|| format!("Cambia la ayuda de la sección {}", new.title))
    });
    let looks =
        |d: Option<&super::Determinations>| d.map(|d| (d.label.trim().to_string(), d.display));
    let part_determinations = draft.parts.iter().filter_map(|new| {
        let old = published.parts.iter().find(|p| p.id == new.id)?;
        (old.determinations.is_some()
            && looks(old.determinations.as_ref()) != looks(new.determinations.as_ref()))
        .then_some(&new.determinations)
    });
    let determinations = std::iter::once(&draft.determinations)
        .filter(|_| {
            published.determinations.is_some()
                && looks(published.determinations.as_ref()) != looks(draft.determinations.as_ref())
        })
        .chain(part_determinations)
        .filter_map(|d| d.as_ref())
        .map(|d| {
            format!(
                "Cambia cómo se muestran las determinaciones ({})",
                d.label.trim()
            )
        });
    let description =
        (published.description != draft.description).then(|| "Cambia la descripción".to_string());
    description
        .into_iter()
        .chain(symbols)
        .chain(quantities)
        .chain(comparisons)
        .chain(live)
        .chain(part_help)
        .chain(section_help)
        .chain(determinations)
        .collect()
}

pub fn change_kind(
    published: &PracticeDefinition,
    draft: &PracticeDefinition,
) -> anyhow::Result<DraftChangeKind> {
    if structure(published)? != structure(draft)? {
        return Ok(DraftChangeKind::Structural);
    }
    Ok(
        if shape(&with_effective_k(published), &VOLATILE_KEYS)?
            == shape(&with_effective_k(draft), &VOLATILE_KEYS)?
        {
            DraftChangeKind::None
        } else {
            DraftChangeKind::Cosmetic
        },
    )
}

/// Compara una versión publicada con el borrador; nombres, títulos, tolerancias y orden son cosméticos.
///
/// ```
/// use quantify::db::PracticeResult;
/// use quantify::practices::{compare_definitions, DraftChangeKind, PracticeDefinition};
///
/// let result = PracticeResult {
///     id: "r".into(), practice_id: "p".into(), symbol: "g".into(), name: "g".into(),
///     unit: "m/s2".into(), formula: "2*L".into(), position: 0, tolerance: None,
///     is_final: true, has_uncertainty: true,
///     ..Default::default()
/// };
/// let published = PracticeDefinition { results: vec![result.clone()], ..Default::default() };
/// let kind = |draft: &PracticeDefinition| compare_definitions(&published, draft).unwrap().kind;
/// assert_eq!(kind(&published), DraftChangeKind::None);
///
/// let renamed = PracticeResult {
///     name: "Gravedad".into(), tolerance: Some(1.0), compare_with: "L".into(), ..result.clone()
/// };
/// let draft = PracticeDefinition { results: vec![renamed], ..Default::default() };
/// assert_eq!(kind(&draft), DraftChangeKind::Cosmetic);
///
/// let refactored = PracticeResult { formula: "3*L".into(), ..result };
/// let draft = PracticeDefinition { results: vec![refactored], ..Default::default() };
/// let comparison = compare_definitions(&published, &draft).unwrap();
/// assert_eq!(comparison.kind, DraftChangeKind::Structural);
/// assert_eq!(comparison.changes, ["Cambia la fórmula de g"]);
/// ```
pub fn compare_definitions(
    published: &PracticeDefinition,
    draft: &PracticeDefinition,
) -> anyhow::Result<DefinitionComparison> {
    let kind = change_kind(published, draft)?;
    let changes = match kind {
        DraftChangeKind::None => Vec::new(),
        DraftChangeKind::Cosmetic => [
            tolerance_changes(published, draft),
            display_changes(published, draft),
        ]
        .concat(),
        DraftChangeKind::Structural => [
            list_changes(published, draft)?,
            tolerance_changes(published, draft),
            display_changes(published, draft),
        ]
        .concat(),
    };
    Ok(DefinitionComparison { kind, changes })
}

pub async fn draft_changes(
    pool: &SqlitePool,
    practice_id: &str,
) -> anyhow::Result<Option<DraftChanges>> {
    let Some(current) = super::current_version(pool, practice_id).await? else {
        return Ok(None);
    };
    let Some(draft) = super::definition(pool, practice_id).await? else {
        return Ok(None);
    };
    let comparison = compare_definitions(&current.definition, &draft)?;
    let (submissions,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM submissions WHERE practice_id = ?1")
            .bind(practice_id)
            .fetch_one(pool)
            .await?;
    let (version_submissions,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM submissions WHERE practice_version_id = ?1")
            .bind(&current.id)
            .fetch_one(pool)
            .await?;
    let last_update: Option<VersionUpdate> = sqlx::query_as(
        "SELECT v.updated_at, u.display_name AS updated_by \
         FROM practice_version_updates v LEFT JOIN users u ON u.id = v.updated_by \
         WHERE v.version_id = ?1 ORDER BY v.updated_at DESC, v.rowid DESC LIMIT 1",
    )
    .bind(&current.id)
    .fetch_optional(pool)
    .await?;
    Ok(Some(DraftChanges {
        version: current.number,
        kind: comparison.kind,
        changes: comparison.changes,
        fingerprint: draft_fingerprint(&draft)?,
        submissions,
        version_submissions,
        last_update,
    }))
}
