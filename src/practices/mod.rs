use crate::db::{PracticeQuantity, PracticeResult};
use serde::{Deserialize, Serialize};

fn double_option<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

pub const LABEL_MODES: [&str; 3] = [DEFAULT_LABEL_MODE, "simbolo", "nombre_simbolo"];
pub const INPUT_WIDGETS: [&str; 2] = [DEFAULT_INPUT_WIDGET, "cronometro"];
const DEFAULT_LABEL_MODE: &str = "nombre";
pub const DEFAULT_INPUT_WIDGET: &str = "teclado";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuantityInput {
    #[serde(default)]
    pub display_symbol: Option<String>,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub repeated: bool,
    pub quantity: Option<String>,
    #[serde(default)]
    pub is_given: bool,
    #[serde(default)]
    pub replicas_per_point: Option<i64>,
    #[serde(default = "default_true")]
    pub per_point: bool,
    #[serde(default = "default_true")]
    pub has_uncertainty: bool,
    #[serde(default)]
    pub optional: bool,
    #[serde(default, deserialize_with = "double_option")]
    pub default_value: Option<Option<f64>>,
    #[serde(default)]
    pub slot_count: Option<i64>,
    #[serde(default)]
    pub label_mode: Option<String>,
    #[serde(default)]
    pub input_widget: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub per_determination: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub default_u: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_k: Option<f64>,
}

impl QuantityInput {
    /// Una magnitud por determinación no es por punto, aunque el JSON diga lo contrario.
    ///
    /// ```
    /// let q = quantify::practices::QuantityInput { per_determination: true, ..Default::default() };
    /// assert!(q.per_point && !q.stored_per_point());
    /// ```
    pub fn stored_per_point(&self) -> bool {
        self.per_point && !self.per_determination
    }

    /// Por qué el valor fijo (o su U) no se puede guardar, o `None` si se puede.
    ///
    /// ```
    /// let q = quantify::practices::QuantityInput { is_given: true, fixed: true, default_value: Some(Some(9.8)), default_u: Some(Some(0.1)), ..Default::default() };
    /// assert_eq!(q.fixed_problem(), None);
    /// assert!(quantify::practices::QuantityInput { is_given: false, ..q.clone() }.fixed_problem().is_some());
    /// ```
    pub fn fixed_problem(&self) -> Option<&'static str> {
        let default_u = self.default_u.flatten();
        if default_u.is_some_and(|u| !(u.is_finite() && u >= 0.0)) {
            return Some("La U fija tiene que ser cero o positiva.");
        }
        if !self.fixed {
            return None;
        }
        if !self.is_given {
            return Some("Solo un dato de cátedra o una constante puede tener valor fijo.");
        }
        if self.slot_count.is_some() || self.per_determination {
            return Some("Un valor fijo no puede tener ranuras ni repetirse por determinación.");
        }
        if !self.default_value.flatten().is_some_and(f64::is_finite) {
            return Some("Un dato con valor fijo necesita el valor.");
        }
        if self.has_uncertainty && default_u.is_none() {
            return Some("Un dato de cátedra con valor fijo necesita su U (cero o positiva).");
        }
        None
    }

    /// Por qué el k de la U dada no se puede guardar, o `None` si se puede (o no viene).
    ///
    /// ```
    /// let q = |k| quantify::practices::QuantityInput { given_k: Some(k), ..Default::default() };
    /// assert!(q(1.96).given_k_problem().is_none() && q(5.0).given_k_problem().is_some());
    /// ```
    pub fn given_k_problem(&self) -> Option<&'static str> {
        self.given_k.filter(|&k| !valid_k(k)).map(|_| K_RANGE)
    }

    /// La magnitud física tal como se guarda: canónica, y vacía pasa a no declarada.
    ///
    /// ```
    /// let q = |s: &str| quantify::practices::QuantityInput { quantity: Some(s.into()), ..Default::default() };
    /// assert_eq!(q(" Tiempo ").magnitude().as_deref(), Some("tiempo"));
    /// assert_eq!(q("  ").magnitude(), None);
    /// ```
    pub fn magnitude(&self) -> Option<String> {
        self.quantity
            .as_deref()
            .map(crate::magnitudes::canonical)
            .filter(|q| !q.is_empty())
    }
}

impl Default for QuantityInput {
    /// Igual que el JSON sin esos campos: `per_point` y `has_uncertainty` arrancan en `true`.
    ///
    /// ```
    /// let q = quantify::practices::QuantityInput::default();
    /// assert!(q.per_point && q.has_uncertainty && !q.is_given);
    /// ```
    fn default() -> Self {
        Self {
            display_symbol: None,
            symbol: String::new(),
            name: String::new(),
            unit: String::new(),
            repeated: false,
            quantity: None,
            is_given: false,
            replicas_per_point: None,
            per_point: true,
            has_uncertainty: true,
            optional: false,
            default_value: None,
            slot_count: None,
            label_mode: None,
            input_widget: None,
            per_determination: false,
            fixed: false,
            default_u: None,
            given_k: None,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ResultInput {
    #[serde(default)]
    pub display_symbol: Option<String>,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    #[serde(default, deserialize_with = "double_option")]
    pub tolerance: Option<Option<f64>>,
    #[serde(default)]
    pub is_final: bool,
    #[serde(default = "default_true")]
    pub has_uncertainty: bool,
    #[serde(default)]
    pub compare_with: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tails: Option<String>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub tolerance_u: Option<Option<f64>>,
}

pub const TAILS: [&str; 3] = ["dos", "mayor", "menor"];
pub const TAILS_ERROR: &str = "Las colas tienen que ser «dos», «mayor» o «menor».";
pub const TOLERANCE_U_ERROR: &str = "La tolerancia de U no puede ser negativa.";

impl ResultInput {
    /// Revisa que las colas sean de la lista y que la tolerancia de U no sea negativa.
    ///
    /// ```
    /// let input = |tails: &str, u: f64| serde_json::from_value::<quantify::practices::ResultInput>(serde_json::json!({"symbol": "g", "name": "g", "unit": "", "formula": "1", "tails": tails, "tolerance_u": u})).unwrap();
    /// assert!(input("mayor", 5.0).validate_comparison().is_ok() && input("ambas", 5.0).validate_comparison().is_err() && input("dos", -1.0).validate_comparison().is_err());
    /// ```
    pub fn validate_comparison(&self) -> Result<(), &'static str> {
        if self.tails().is_some_and(|t| !TAILS.contains(&t)) {
            return Err(TAILS_ERROR);
        }
        if self.tolerance_u.flatten().is_some_and(|u| u < 0.0) {
            return Err(TOLERANCE_U_ERROR);
        }
        Ok(())
    }

    /// Las colas de la prueba, sin espacios alrededor.
    ///
    /// ```
    /// let input: quantify::practices::ResultInput = serde_json::from_value(serde_json::json!({"symbol": "g", "name": "g", "unit": "", "formula": "1", "tails": "mayor "})).unwrap();
    /// assert_eq!(input.tails(), Some("mayor"));
    /// ```
    pub fn tails(&self) -> Option<&str> {
        self.tails.as_deref().map(str::trim)
    }

    /// El mensurando con el que se compara, sin espacios alrededor.
    ///
    /// ```
    /// use quantify::practices::ResultInput;
    /// let input: ResultInput = serde_json::from_value(serde_json::json!({
    ///     "symbol": "V_t", "name": "V", "unit": "V", "formula": "2", "compare_with": " V "
    /// })).unwrap();
    /// assert_eq!(input.compare_with(), Some("V"));
    /// ```
    pub fn compare_with(&self) -> Option<&str> {
        self.compare_with.as_deref().map(str::trim)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PracticeDefinition {
    pub practice_id: String,
    pub description: String,
    pub status: String,
    pub analysis_kind: Option<String>,
    pub x_formula: Option<String>,
    pub y_formula: Option<String>,
    pub quantities: Vec<PracticeQuantity>,
    pub results: Vec<PracticeResult>,
    pub curves: Vec<PracticeCurve>,
    pub intermediates: Vec<PracticeIntermediate>,
    pub point_results: Vec<PracticePointResult>,
    pub aggregates: Vec<PracticeAggregate>,
    pub parts: Vec<PracticePart>,
    pub sections: Vec<PracticeSection>,
    pub display_symbols: std::collections::BTreeMap<String, String>,
    pub current_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub determinations: Option<Determinations>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expansion: Option<Expansion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<Compatibility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionConfig>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegressionConfig {
    pub weighted: bool,
}

pub const DEFAULT_ALPHA: f64 = 5.0;
pub const REGRESSION_KIND: &str = "regresion_lineal";
pub const ALPHAS: [f64; 3] = [1.0, 5.0, 10.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    pub alpha: f64,
}

impl Compatibility {
    /// Revisa que la significación sea 1 %, 5 % o 10 %.
    ///
    /// ```
    /// let c = |alpha| quantify::practices::Compatibility { alpha }.validate().is_ok();
    /// assert!(c(1.0) && c(10.0) && !c(2.5));
    /// ```
    pub fn validate(&self) -> Result<(), String> {
        if ALPHAS.contains(&self.alpha) {
            Ok(())
        } else {
            Err("La significación tiene que ser 1 %, 5 % o 10 %.".into())
        }
    }

    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }
}

const K_RANGE: &str = "El factor de cobertura k tiene que ser un número de 1 a 4.";

fn confidence_levels_error() -> String {
    let levels: Vec<String> = crate::uncertainty::CONFIDENCE_LEVELS
        .iter()
        .map(|p| format!("{} %", p.to_string().replace('.', ",")))
        .collect();
    let (last, rest) = levels.split_last().unwrap();
    format!(
        "El nivel de confianza de t de Student tiene que ser {} o {last}.",
        rest.join("; ")
    )
}

pub(crate) fn valid_k(k: f64) -> bool {
    (1.0..=4.0).contains(&k)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expansion {
    #[serde(default = "k_mode")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

fn k_mode() -> String {
    "k".into()
}

impl Expansion {
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Revisa que sea `{"mode": "k", "k"}` con 1 ≤ k ≤ 4 o `{"mode": "t", "confidence"}` con un nivel de la lista.
    ///
    /// ```
    /// let e = |mode: &str, k, confidence| quantify::practices::Expansion { mode: mode.into(), k, confidence };
    /// assert!(e("k", Some(1.96), None).validate().is_ok() && e("k", Some(4.5), None).validate().is_err() && e("t", None, Some(95.0)).validate().is_ok());
    /// ```
    pub fn validate(&self) -> Result<(), String> {
        match (self.mode.as_str(), self.k, self.confidence) {
            ("k", Some(k), None) if valid_k(k) => Ok(()),
            ("k", _, Some(_)) => Err("Con un factor k no se indica nivel de confianza.".into()),
            ("k", _, _) => Err(K_RANGE.into()),
            ("t", None, Some(p)) if crate::uncertainty::CONFIDENCE_LEVELS.contains(&p) => Ok(()),
            ("t", Some(_), _) => Err("Con t de Student no se indica factor k.".into()),
            ("t", _, _) => Err(confidence_levels_error()),
            _ => Err(
                "La incertidumbre expandida se configura con un factor k o con t de Student."
                    .into(),
            ),
        }
    }

    pub fn coverage(&self) -> Option<crate::uncertainty::Coverage> {
        use crate::uncertainty::Coverage;
        self.validate().ok()?;
        match self.mode.as_str() {
            "t" => self.confidence.map(Coverage::T),
            _ => self.k.map(Coverage::K),
        }
    }
}

impl From<crate::uncertainty::Coverage> for Expansion {
    fn from(c: crate::uncertainty::Coverage) -> Self {
        use crate::uncertainty::Coverage;
        match c {
            Coverage::K(k) => Expansion {
                mode: "k".into(),
                k: Some(k),
                confidence: None,
            },
            Coverage::T(p) => Expansion {
                mode: "t".into(),
                k: None,
                confidence: Some(p),
            },
        }
    }
}

impl PracticeDefinition {
    /// Cómo se expanden las incertidumbres: la expansión configurada si es válida, o k = 2.
    ///
    /// ```
    /// use quantify::practices::{Expansion, PracticeDefinition};
    /// use quantify::uncertainty::Coverage;
    /// let c = |mode: &str, k, confidence| PracticeDefinition { expansion: Some(Expansion { mode: mode.into(), k, confidence }), ..Default::default() }.coverage();
    /// assert_eq!((PracticeDefinition::default().coverage(), c("k", Some(3.0), None), c("t", None, Some(95.0))), (Coverage::K(2.0), Coverage::K(3.0), Coverage::T(95.0)));
    /// assert_eq!((c("k", Some(9.0), None), c("t", Some(3.0), None), c("t", None, Some(80.0))), (Coverage::K(2.0), Coverage::K(2.0), Coverage::K(2.0)));
    /// ```
    pub fn coverage(&self) -> crate::uncertainty::Coverage {
        self.expansion
            .as_ref()
            .and_then(Expansion::coverage)
            .unwrap_or(crate::uncertainty::Coverage::K(
                crate::uncertainty::DEFAULT_K,
            ))
    }

    /// La significación de las pruebas de compatibilidad en %: la configurada si es válida, o 5.
    ///
    /// ```
    /// use quantify::practices::{Compatibility, PracticeDefinition};
    /// let a = |alpha| PracticeDefinition { compatibility: Some(Compatibility { alpha }), ..Default::default() }.alpha();
    /// assert_eq!((PracticeDefinition::default().alpha(), a(1.0), a(3.0)), (5.0, 1.0, 5.0));
    /// ```
    pub fn alpha(&self) -> f64 {
        self.compatibility
            .as_ref()
            .filter(|c| c.is_valid())
            .map_or(DEFAULT_ALPHA, |c| c.alpha)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeterminationDisplay {
    #[default]
    Bloques,
    Pestanas,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Determinations {
    pub count: i64,
    pub label: String,
    #[serde(default)]
    pub average: bool,
    #[serde(default)]
    pub display: DeterminationDisplay,
}

impl Determinations {
    /// Revisa la cantidad (de 2 a `MAX_DETERMINATIONS`) y el nombre (hasta 40 caracteres).
    ///
    /// ```
    /// let d = |count| quantify::practices::Determinations { count, label: "Medida".into(), average: false, display: Default::default() };
    /// assert!(d(3).validate().is_ok() && d(1).validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), String> {
        if !(2..=MAX_DETERMINATIONS).contains(&self.count) {
            return Err(format!(
                "La cantidad de determinaciones tiene que ser de 2 a {MAX_DETERMINATIONS}."
            ));
        }
        let label = self.label.trim();
        if label.is_empty() || label.chars().count() > 40 {
            return Err(
                "Las determinaciones necesitan un nombre de hasta 40 caracteres (p. ej. «Medida»)."
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PracticeConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub determinations: Option<Determinations>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expansion: Option<Expansion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<Compatibility>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionConfig>,
}

impl PracticeConfig {
    /// Lee el `config_json` guardado, cada clave por separado; una vacía o ilegible queda sin configurar.
    ///
    /// ```
    /// let c = quantify::practices::PracticeConfig::parse(r#"{"determinations":{"count":3,"label":"Medida"},"expansion":{"mode":"k","k":3}}"#);
    /// assert_eq!((c.determinations.unwrap().count, c.expansion.unwrap().k), (3, Some(3.0)));
    /// ```
    pub fn parse(json: &str) -> Self {
        let value: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        fn field<T: serde::de::DeserializeOwned>(
            value: &serde_json::Value,
            key: &str,
        ) -> Option<T> {
            serde_json::from_value(value[key].clone()).ok().flatten()
        }
        Self {
            determinations: field(&value, "determinations"),
            expansion: field(&value, "expansion").filter(Expansion::is_valid),
            compatibility: field(&value, "compatibility").filter(Compatibility::is_valid),
            regression: field(&value, "regression"),
        }
    }

    /// Lo escribe como `config_json`; sin configuración queda `{}`.
    ///
    /// ```
    /// assert_eq!(quantify::practices::PracticeConfig::default().to_json(), "{}");
    /// ```
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticePart {
    pub id: String,
    pub practice_id: String,
    pub title: String,
    pub position: i64,
    pub analysis_kind: Option<String>,
    pub help_text: String,
    #[sqlx(skip)]
    pub effective_kind: String,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub determinations: Option<Determinations>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expansion: Option<Expansion>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regression: Option<RegressionConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticeSection {
    pub id: String,
    pub practice_id: String,
    pub part_id: Option<String>,
    pub title: String,
    pub position: i64,
    pub help_text: String,
    #[sqlx(skip)]
    pub quantities: Vec<String>,
    #[sqlx(skip)]
    pub results: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct PartInput {
    pub title: String,
    pub help_text: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SectionInput {
    pub title: String,
    #[serde(default)]
    pub part_id: Option<String>,
    pub help_text: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticeCurve {
    pub id: String,
    pub practice_id: String,
    pub position: i64,
    pub x_formula: String,
    pub y_formula: String,
    pub x_log: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CurveInput {
    pub x_formula: String,
    pub y_formula: String,
    #[serde(default)]
    pub x_log: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticeIntermediate {
    pub id: String,
    pub practice_id: String,
    pub position: i64,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    pub show_live: bool,
    pub on_means: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct IntermediateInput {
    #[serde(default)]
    pub display_symbol: Option<String>,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    #[serde(default)]
    pub show_live: bool,
    #[serde(default)]
    pub on_means: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticePointResult {
    pub id: String,
    pub practice_id: String,
    pub position: i64,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PointResultInput {
    #[serde(default)]
    pub display_symbol: Option<String>,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct PracticeAggregate {
    pub id: String,
    pub practice_id: String,
    pub position: i64,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    pub is_final: bool,
    pub has_uncertainty: bool,
}

impl Default for PracticeAggregate {
    /// Como en la base, un agregado lleva U salvo que se marque lo contrario.
    ///
    /// ```
    /// let a = quantify::practices::PracticeAggregate::default();
    /// assert!(a.has_uncertainty && !a.is_final);
    /// ```
    fn default() -> Self {
        Self {
            id: String::new(),
            practice_id: String::new(),
            position: 0,
            symbol: String::new(),
            name: String::new(),
            unit: String::new(),
            formula: String::new(),
            is_final: false,
            has_uncertainty: true,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AggregateInput {
    #[serde(default)]
    pub display_symbol: Option<String>,
    pub symbol: String,
    pub name: String,
    pub unit: String,
    pub formula: String,
    #[serde(default)]
    pub is_final: bool,
    #[serde(default = "default_true")]
    pub has_uncertainty: bool,
}

#[derive(Debug, Deserialize)]
pub struct NewPracticeInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub analysis_kind: String,
}

#[derive(Debug, Deserialize)]
pub struct PracticeInfoInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

mod changes;
mod crud;
mod display;
mod layout;
mod library;
mod lifecycle;
mod parts;
mod template;
#[cfg(test)]
mod tests;
mod versions;

pub use changes::*;
pub use crud::*;
pub use display::version_symbols;
pub use layout::*;
pub use library::*;
pub use lifecycle::*;
pub use parts::{
    comparison_conversion, is_point_based, ClientDefinition, CompareOptions, Comparison, Resolved,
    ScopedDeterminations,
};
pub use template::*;
pub use versions::*;
