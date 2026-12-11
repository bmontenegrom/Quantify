use serde::{Deserialize, Serialize};

pub const DEFAULT_K: f64 = 2.0;

pub const CONFIDENCE_LEVELS: [f64; 5] = [68.27, 90.0, 95.0, 95.45, 99.0];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Coverage {
    K(f64),
    T(f64),
}

impl Coverage {
    /// El factor que expande u con ν grados de libertad: k, o t(⌊ν⌋, p) como la GUM; `None` si ν no sirve para t.
    ///
    /// ```
    /// use quantify::uncertainty::Coverage;
    /// assert_eq!(Coverage::K(3.0).factor(f64::NAN), Some(3.0));
    /// assert!((Coverage::T(95.0).factor(4.18).unwrap() - 2.7764).abs() < 1e-4);
    /// assert_eq!(Coverage::T(95.0).factor(f64::NAN), None);
    /// ```
    pub fn factor(self, nu: f64) -> Option<f64> {
        match self {
            Coverage::K(k) => Some(k),
            Coverage::T(p) => student_t(nu, p),
        }
    }

    /// El factor de las barras de error: k, o el cuantil normal del nivel.
    ///
    /// ```
    /// use quantify::uncertainty::Coverage;
    /// assert_eq!(Coverage::K(2.5).z(), 2.5);
    /// assert!((Coverage::T(95.0).z() - 1.959964).abs() < 1e-6);
    /// ```
    pub fn z(self) -> f64 {
        match self {
            Coverage::K(k) => k,
            Coverage::T(p) => student_t(f64::INFINITY, p).unwrap_or(DEFAULT_K),
        }
    }

    pub fn confidence(self) -> Option<f64> {
        match self {
            Coverage::K(_) => None,
            Coverage::T(p) => Some(p),
        }
    }

    pub fn k(self) -> f64 {
        match self {
            Coverage::K(k) => k,
            Coverage::T(_) => DEFAULT_K,
        }
    }
}

impl From<f64> for Coverage {
    fn from(k: f64) -> Self {
        Coverage::K(k)
    }
}

const NORMAL_NU: f64 = 1e5;

fn student_t(nu: f64, confidence: f64) -> Option<f64> {
    use statrs::distribution::{ContinuousCDF, Normal, StudentsT};
    let q = (1.0 + confidence / 100.0) / 2.0;
    if nu > NORMAL_NU {
        return Normal::new(0.0, 1.0).ok().map(|d| d.inverse_cdf(q));
    }
    StudentsT::new(0.0, 1.0, (nu + 1e-9).floor())
        .ok()
        .map(|d| d.inverse_cdf(q))
}

const MANUFACTURER_K: f64 = 2.0;

const SQRT_3: f64 = 1.732_050_807_568_877_2;
const SQRT_6: f64 = 2.449_489_742_783_178;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BModel {
    Resolucion,
    Apreciacion,
    Fabricante,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleSpec {
    pub b_model: BModel,
    pub step: f64,
    pub appreciation: Option<f64>,
    pub spec_pct_reading: f64,
    pub spec_step_coeff: f64,
    pub spec_fixed: f64,
    #[serde(default)]
    pub u_cal_pct: f64,
    #[serde(default)]
    pub u_cal_fixed: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuantityResult {
    pub n: usize,
    pub mean: f64,
    pub s: f64,
    pub u_a: f64,
    pub u_b: f64,
    pub u_c: f64,
    pub u_expanded: f64,
    #[serde(skip_serializing_if = "nu_undefined")]
    pub nu: f64,
}

/// Incertidumbre tipo A. Devuelve `(media, s_muestral, u_A)`.
///
/// ```
/// let (media, s, u_a) = quantify::uncertainty::type_a(&[1.0, 2.0, 3.0]);
/// assert_eq!(media, 2.0);
/// assert_eq!(s, 1.0); // varianza muestral = (1 + 0 + 1) / 2 = 1
/// assert!((u_a - 1.0 / 3.0_f64.sqrt()).abs() < 1e-12);
/// ```
pub fn type_a(values: &[f64]) -> (f64, f64, f64) {
    let n = values.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mean = values.iter().sum::<f64>() / n as f64;
    if n < 2 {
        return (mean, 0.0, 0.0);
    }
    let sum_sq = values
        .iter()
        .map(|value| {
            let d = value - mean;
            d * d
        })
        .sum::<f64>();
    let s = (sum_sq / (n as f64 - 1.0)).sqrt();
    let u_a = s / (n as f64).sqrt();
    (mean, s, u_a)
}

/// Incertidumbre tipo B de una lectura, evaluada en `value` (relevante para `Fabricante`).
///
/// ```
/// use quantify::uncertainty::{type_b, BModel, ScaleSpec};
/// // Tester ±(1% + 5 dgt) con step = 1, leyendo 100 -> U = 6, u_B = 3.
/// let spec = ScaleSpec {
///     b_model: BModel::Fabricante,
///     step: 1.0,
///     appreciation: None,
///     spec_pct_reading: 1.0,
///     spec_step_coeff: 5.0,
///     spec_fixed: 0.0,
///     u_cal_pct: 0.0,
///     u_cal_fixed: 0.0,
/// };
/// assert!((type_b(&spec, 100.0) - 3.0).abs() < 1e-12);
///
/// // Balanza de Hidrostatica: truncamiento R = 0.1 g en cuadratura con 3 % de calibracion.
/// let balanza = ScaleSpec {
///     b_model: BModel::Resolucion,
///     step: 0.1,
///     appreciation: None,
///     spec_pct_reading: 0.0,
///     spec_step_coeff: 0.0,
///     spec_fixed: 0.0,
///     u_cal_pct: 3.0,
///     u_cal_fixed: 0.0,
/// };
/// let base = 0.1 / (2.0 * 3.0_f64.sqrt());
/// let esperado = (base * base + (0.03 * 10.0) * (0.03 * 10.0)).sqrt();
/// assert!((type_b(&balanza, 10.0) - esperado).abs() < 1e-12);
/// ```
pub fn type_b(spec: &ScaleSpec, value: f64) -> f64 {
    let base = match spec.b_model {
        BModel::Resolucion => spec.step / (2.0 * SQRT_3),
        BModel::Apreciacion => spec.appreciation.unwrap_or(spec.step) / SQRT_6,
        BModel::Fabricante => {
            let u_spec = (spec.spec_pct_reading / 100.0) * value.abs()
                + spec.spec_step_coeff * spec.step
                + spec.spec_fixed;
            u_spec / MANUFACTURER_K
        }
    };
    let u_cal = (spec.u_cal_pct / 100.0) * value.abs();
    (base * base + u_cal * u_cal + spec.u_cal_fixed * spec.u_cal_fixed).sqrt()
}

/// Combina tipo A y tipo B en cuadratura.
///
/// ```
/// assert_eq!(quantify::uncertainty::combine(3.0, 4.0), 5.0);
/// ```
pub fn combine(u_a: f64, u_b: f64) -> f64 {
    (u_a * u_a + u_b * u_b).sqrt()
}

/// Incertidumbre expandida `U = k * u`.
///
/// ```
/// assert_eq!(quantify::uncertainty::expand(2.5, 2.0), 5.0);
/// ```
pub fn expand(u: f64, k: f64) -> f64 {
    k * u
}

/// Calcula el resultado completo de una magnitud medida con `values` replicas, expandido con `k`.
///
/// ```
/// // Sin instrumento (sin tipo B): u_c == u_A y U = 2 * u_A.
/// let r = quantify::uncertainty::measured_quantity(&[1.0, 2.0, 3.0], None, 2.0);
/// assert_eq!(r.n, 3);
/// assert_eq!(r.mean, 2.0);
/// assert_eq!(r.u_b, 0.0);
/// assert!((r.u_expanded - 2.0 / 3.0_f64.sqrt()).abs() < 1e-12);
/// ```
pub fn measured_quantity(values: &[f64], spec: Option<&ScaleSpec>, k: f64) -> QuantityResult {
    measured_with(values, k, |mean| {
        spec.map(|sp| type_b(sp, mean)).unwrap_or(0.0)
    })
}

/// Como [`measured_quantity`], con el tipo B calculado por `u_b` a partir de la media.
///
/// ```
/// let r = quantify::uncertainty::measured_with(&[2.0, 2.0], 3.0, |media| media / 100.0);
/// assert_eq!((r.mean, r.u_b, r.u_expanded), (2.0, 0.02, 0.06));
/// ```
pub fn measured_with(values: &[f64], k: f64, u_b: impl Fn(f64) -> f64) -> QuantityResult {
    let (mean, s, u_a) = type_a(values);
    let u_b = u_b(mean);
    let u_c = combine(u_a, u_b);
    QuantityResult {
        n: values.len(),
        mean,
        s,
        u_a,
        u_b,
        u_c,
        u_expanded: expand(u_c, k),
        nu: if values.is_empty() {
            f64::NAN
        } else {
            nu_of(
                u_c,
                welch_satterthwaite(&[(u_a, (values.len() - 1) as f64), (u_b, f64::INFINITY)]),
            )
        },
    }
}

/// Resultado de una magnitud dada por la cátedra como `valor ± U`, con U expandida con su propio `k`.
///
/// ```
/// use quantify::uncertainty::measured_given;
/// let r = measured_given(10.0, 2.0, 2.0);
/// assert_eq!((r.mean, r.u_expanded, r.u_c, r.u_a), (10.0, 2.0, 1.0, 0.0));
/// assert_eq!(measured_given(10.0, 2.0, 1.0).u_c, 2.0);
/// ```
pub fn measured_given(value: f64, u_expanded: f64, k: f64) -> QuantityResult {
    let u_c = u_expanded / k;
    QuantityResult {
        n: 1,
        mean: value,
        s: 0.0,
        u_a: 0.0,
        u_b: u_c,
        u_c,
        u_expanded,
        nu: nu_of(u_c + value, f64::INFINITY),
    }
}

/// La u combinada de un gradiente, con las entradas independientes y cada fuente compartida sumada en cuadratura.
///
/// ```
/// use quantify::uncertainty::propagated_u;
/// assert!((propagated_u(&[3.0, 2.0], &[0.1, 0.2], &[]) - 0.5).abs() < 1e-12);
/// let shared = [vec![(0, 1.0), (1, 1.0)]];
/// assert_eq!(propagated_u(&[1.0, -1.0], &[0.0, 0.0], &shared), 0.0);
/// assert_eq!(propagated_u(&[1.0, 1.0], &[0.0, 0.0], &shared), 2.0);
/// ```
pub fn propagated_u(gradient: &[f64], us: &[f64], factors: &[Vec<(usize, f64)>]) -> f64 {
    let independent = gradient
        .iter()
        .zip(us)
        .map(|(&g, &u)| unless_zero(g, u).powi(2))
        .sum::<f64>();
    let shared = factors
        .iter()
        .map(|factor| {
            factor
                .iter()
                .map(|&(i, l)| unless_zero(gradient[i], l))
                .sum::<f64>()
                .powi(2)
        })
        .sum::<f64>();
    (independent + shared).sqrt()
}

/// Grados de libertad efectivos de Welch–Satterthwaite para contribuciones `(c_i, ν_i)` en unidades de u.
///
/// ```
/// use quantify::uncertainty::welch_satterthwaite;
/// assert!((welch_satterthwaite(&[(1.0, 4.0), (1.0, 4.0)]) - 8.0).abs() < 1e-12);
/// assert_eq!(welch_satterthwaite(&[(1.0, f64::INFINITY)]), f64::INFINITY);
/// ```
pub fn welch_satterthwaite(contributions: &[(f64, f64)]) -> f64 {
    if contributions.iter().any(|(c, _)| c.is_nan()) {
        return f64::NAN;
    }
    let scale = contributions
        .iter()
        .fold(0.0_f64, |m, (c, _)| m.max(c.abs()));
    let u_c2 = contributions
        .iter()
        .map(|(c, _)| (c / scale).powi(2))
        .sum::<f64>();
    let denominator = contributions
        .iter()
        .filter(|&&(c, nu)| c != 0.0 && nu != f64::INFINITY)
        .map(|(c, nu)| (c / scale).powi(4) / nu)
        .sum::<f64>();
    if scale == 0.0 || denominator == 0.0 {
        f64::INFINITY
    } else {
        u_c2 * u_c2 / denominator
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Compatibility {
    pub statistic: f64,
    pub critical: f64,
    #[serde(skip_serializing_if = "nu_undefined")]
    pub nu: f64,
    pub tails: String,
    pub alpha: f64,
    pub compatible: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub with: String,
}

/// Prueba t de compatibilidad de `delta` (medido − teórico) con u estándar, ν de Welch–Satterthwaite y colas `dos`, `mayor` o `menor`.
///
/// ```
/// let c = quantify::uncertainty::compatibility(0.3, 0.1, 4.0, 0.0, f64::INFINITY, "dos", 5.0).unwrap();
/// assert!((c.statistic - 3.0).abs() < 1e-12 && (c.critical - 2.776).abs() < 1e-3 && !c.compatible);
/// ```
pub fn compatibility(
    delta: f64,
    u_meas: f64,
    nu_meas: f64,
    u_teo: f64,
    nu_teo: f64,
    tails: &str,
    alpha: f64,
) -> Option<Compatibility> {
    let u = u_meas.hypot(u_teo);
    if !(u > 0.0 && u.is_finite() && delta.is_finite() && alpha.is_finite()) {
        return None;
    }
    let statistic = delta / u;
    if !statistic.is_finite() {
        return None;
    }
    let nu = welch_satterthwaite(&[(u_meas, nu_meas), (u_teo, nu_teo)]);
    let tails = match tails {
        "mayor" | "menor" => tails,
        _ => "dos",
    };
    let confidence = if tails == "dos" {
        100.0 - alpha
    } else {
        100.0 - 2.0 * alpha
    };
    let nu = if (nu + 1e-9).floor() >= 1.0 {
        nu
    } else {
        f64::NAN
    };
    let critical = student_t(if nu.is_nan() { f64::INFINITY } else { nu }, confidence)?;
    let compatible = match tails {
        "mayor" => statistic <= critical,
        "menor" => statistic >= -critical,
        _ => statistic.abs() <= critical,
    };
    Some(Compatibility {
        statistic,
        critical,
        nu,
        tails: tails.to_string(),
        alpha,
        compatible,
        with: String::new(),
    })
}

/// Apartamiento % de `value` respecto de `ref_value` (`None` si la referencia es 0) y prueba de compatibilidad con la referencia, de ν infinito.
///
/// ```
/// let (dev, c) = quantify::uncertainty::reference_row(9.9, 0.03, f64::INFINITY, 9.8, 0.04, "dos", 5.0);
/// assert!((dev.unwrap() - 100.0 / 98.0).abs() < 1e-9 && (c.unwrap().statistic - 2.0).abs() < 1e-9);
/// ```
pub fn reference_row(
    value: f64,
    u: f64,
    nu: f64,
    ref_value: f64,
    ref_u: f64,
    tails: &str,
    alpha: f64,
) -> (Option<f64>, Option<Compatibility>) {
    let deviation = Some((value - ref_value) / ref_value.abs() * 100.0).filter(|d| d.is_finite());
    let compatibility = compatibility(value - ref_value, u, nu, ref_u, f64::INFINITY, tails, alpha);
    (deviation, compatibility)
}

/// El ν que acompaña a `u`: indefinido (NaN) si `u` no es finita; en JSON ∞ sale `null` y NaN se omite (en series, `"NaN"`).
///
/// ```
/// use quantify::uncertainty::nu_of;
/// assert!(nu_of(f64::NAN, 4.0).is_nan());
/// assert_eq!(nu_of(0.5, f64::INFINITY), f64::INFINITY);
/// ```
pub fn nu_of(u: f64, nu: f64) -> f64 {
    if u.is_finite() {
        nu
    } else {
        f64::NAN
    }
}

pub(crate) fn nu_undefined(nu: &f64) -> bool {
    nu.is_nan()
}

pub(crate) fn nu_total_undefined(nu: &Option<f64>) -> bool {
    nu.is_none_or(f64::is_nan)
}

pub(crate) fn serialize_nus<S: serde::Serializer>(nus: &[f64], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(nus.iter().map(|&nu| {
        if nu.is_nan() {
            serde_json::Value::from("NaN")
        } else {
            serde_json::Value::from(nu)
        }
    }))
}

pub(crate) fn unless_zero(w: f64, x: f64) -> f64 {
    if x == 0.0 || w == 0.0 {
        0.0
    } else {
        w * x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn type_a_sample_std_and_mean() {
        let (mean, s, u_a) = type_a(&[1.0, 2.0, 3.0]);
        assert!(close(mean, 2.0, 1e-12));
        assert!(close(s, 1.0, 1e-12));
        assert!(close(u_a, 1.0 / 3.0_f64.sqrt(), 1e-12));
    }

    #[test]
    fn type_a_single_value_has_no_dispersion() {
        let (mean, s, u_a) = type_a(&[5.0]);
        assert!(close(mean, 5.0, 1e-12));
        assert_eq!(s, 0.0);
        assert_eq!(u_a, 0.0);
    }

    #[test]
    fn type_b_resolucion_rectangular() {
        let spec = ScaleSpec {
            b_model: BModel::Resolucion,
            step: 0.01,
            appreciation: None,
            spec_pct_reading: 0.0,
            spec_step_coeff: 0.0,
            spec_fixed: 0.0,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
        };
        assert!(close(type_b(&spec, 1.23), 0.01 / (2.0 * SQRT_3), 1e-15));
    }

    #[test]
    fn type_b_apreciacion_triangular() {
        let spec = ScaleSpec {
            b_model: BModel::Apreciacion,
            step: 1.0,
            appreciation: Some(1.0),
            spec_pct_reading: 0.0,
            spec_step_coeff: 0.0,
            spec_fixed: 0.0,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
        };
        assert!(close(type_b(&spec, 10.0), 1.0 / SQRT_6, 1e-15));
    }

    #[test]
    fn type_b_fabricante_tester() {
        let spec = ScaleSpec {
            b_model: BModel::Fabricante,
            step: 1.0,
            appreciation: None,
            spec_pct_reading: 1.0,
            spec_step_coeff: 5.0,
            spec_fixed: 0.0,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
        };
        assert!(close(type_b(&spec, 100.0), 3.0, 1e-12));
    }

    #[test]
    fn type_b_fabricante_osciloscopio() {
        let spec = ScaleSpec {
            b_model: BModel::Fabricante,
            step: 2.0,
            appreciation: None,
            spec_pct_reading: 3.0,
            spec_step_coeff: 0.1,
            spec_fixed: 0.001,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
        };
        assert!(close(type_b(&spec, 5.0), 0.1755, 1e-12));
    }

    #[test]
    fn type_b_calibracion_se_suma_en_cuadratura() {
        let spec = ScaleSpec {
            b_model: BModel::Apreciacion,
            step: 0.001,
            appreciation: Some(0.001),
            spec_pct_reading: 0.0,
            spec_step_coeff: 0.0,
            spec_fixed: 0.0,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.001,
        };
        let base = 0.001 / SQRT_6;
        let esperado = (base * base + 0.001 * 0.001_f64).sqrt();
        assert!(close(type_b(&spec, 0.998), esperado, 1e-15));
        assert!(esperado > base && esperado > 0.001);
        assert!(esperado < base + 0.001);

        let brazos = ScaleSpec {
            step: 0.0,
            appreciation: None,
            b_model: BModel::Resolucion,
            u_cal_fixed: 0.0005,
            ..spec.clone()
        };
        assert!(close(type_b(&brazos, 0.09), 0.0005, 1e-15));

        let sin_cal = ScaleSpec {
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
            ..spec
        };
        assert!(close(type_b(&sin_cal, 0.998), base, 1e-15));
    }

    #[test]
    fn combine_and_expand() {
        assert!(close(combine(3.0, 4.0), 5.0, 1e-12));
        assert!(close(expand(2.5, DEFAULT_K), 5.0, 1e-12));
    }

    #[test]
    fn an_input_without_u_does_not_spoil_the_rest() {
        let u = propagated_u(&[f64::INFINITY, 2.0], &[0.0, 0.5], &[]);
        assert_eq!(u, 1.0);
    }

    #[test]
    fn measured_quantity_combines_a_and_b() {
        let spec = ScaleSpec {
            b_model: BModel::Resolucion,
            step: 0.0,
            appreciation: None,
            spec_pct_reading: 0.0,
            spec_step_coeff: 0.0,
            spec_fixed: 0.0,
            u_cal_pct: 0.0,
            u_cal_fixed: 0.0,
        };
        let r = measured_quantity(&[1.0, 2.0, 3.0], Some(&spec), DEFAULT_K);
        assert!(close(r.u_b, 0.0, 1e-15));
        assert!(close(r.u_c, 1.0 / 3.0_f64.sqrt(), 1e-12));
        assert!(close(r.u_expanded, 2.0 / 3.0_f64.sqrt(), 1e-12));
    }

    #[test]
    fn welch_satterthwaite_by_hand() {
        let nu = welch_satterthwaite(&[(3.0, 4.0), (4.0, 9.0)]);
        assert!(close(nu, 625.0 / (81.0 / 4.0 + 256.0 / 9.0), 1e-9));
        let nu = welch_satterthwaite(&[(3.0, 4.0), (4.0, f64::INFINITY)]);
        assert!(close(nu, 625.0 * 4.0 / 81.0, 1e-9));
        let all_inf = [(3.0, f64::INFINITY), (4.0, f64::INFINITY)];
        assert_eq!(welch_satterthwaite(&all_inf), f64::INFINITY);
        assert_eq!(
            welch_satterthwaite(&[(0.0, 4.0), (0.0, 1.0)]),
            f64::INFINITY
        );
        assert_eq!(welch_satterthwaite(&[(0.0, 0.0), (2.0, 3.0)]), 3.0);
        assert_eq!(welch_satterthwaite(&[]), f64::INFINITY);
        assert!(welch_satterthwaite(&[(1.0, f64::NAN), (1.0, 4.0)]).is_nan());
        assert!(welch_satterthwaite(&[(f64::NAN, 4.0)]).is_nan());
        assert!(welch_satterthwaite(&[(f64::NAN, 4.0), (1.0, 4.0)]).is_nan());
        assert_eq!(welch_satterthwaite(&[(0.0, f64::NAN), (1.0, 4.0)]), 4.0);
        assert!(close(welch_satterthwaite(&[(1e-100, 4.0)]), 4.0, 1e-12));
        assert!(close(welch_satterthwaite(&[(1e100, 4.0)]), 4.0, 1e-12));
        let tiny = welch_satterthwaite(&[(3e-200, 4.0), (4e-200, 9.0)]);
        assert!(close(tiny, 625.0 / (81.0 / 4.0 + 256.0 / 9.0), 1e-9));
    }

    #[test]
    fn measured_nu_is_n_minus_one_without_type_b() {
        let r = measured_quantity(&[1.0, 2.0, 3.0, 4.0, 6.0], None, DEFAULT_K);
        assert!(close(r.nu, 4.0, 1e-9));
        let with_b = measured_with(&[1.0, 2.0, 3.0, 4.0, 6.0], DEFAULT_K, |_| 1.0);
        let by_hand = with_b.u_c.powi(4) / (with_b.u_a.powi(4) / 4.0);
        assert!(close(with_b.nu, by_hand, 1e-9));
        assert!(with_b.nu > 4.0);
        assert_eq!(measured_quantity(&[2.0], None, DEFAULT_K).nu, f64::INFINITY);
        assert_eq!(measured_given(10.0, 2.0, 2.0).nu, f64::INFINITY);
        assert!(measured_given(10.0, f64::NAN, 2.0).nu.is_nan());
        assert!(measured_given(10.0, 2.0, 0.0).nu.is_nan());
        assert!(measured_given(f64::NAN, 0.0, 2.0).nu.is_nan());
    }

    #[test]
    fn compatibility_by_hand() {
        let inf = f64::INFINITY;
        let c = |delta, u_meas, nu_meas, tails, alpha| {
            compatibility(delta, u_meas, nu_meas, 0.0, inf, tails, alpha)
        };
        let no = c(0.3, 0.1, 4.0, "dos", 5.0).unwrap();
        assert!(close(no.statistic, 3.0, 1e-12) && close(no.critical, 2.7764, 1e-4));
        assert_eq!(
            (no.nu, no.tails.as_str(), no.alpha, no.compatible),
            (4.0, "dos", 5.0, false)
        );
        assert!(c(0.25, 0.1, 4.0, "dos", 5.0).unwrap().compatible);
        assert!(c(-0.25, 0.1, 4.0, "dos", 5.0).unwrap().compatible);
        assert!(!c(-0.3, 0.1, 4.0, "dos", 5.0).unwrap().compatible);
        assert!(close(
            c(0.3, 0.1, 4.0, "dos", 1.0).unwrap().critical,
            4.6041,
            1e-4
        ));

        let mayor = c(0.25, 0.1, 4.0, "mayor", 5.0).unwrap();
        assert!(close(mayor.critical, 2.1318, 1e-4) && !mayor.compatible);
        assert!(c(-0.3, 0.1, 4.0, "mayor", 5.0).unwrap().compatible);
        let menor = c(-0.25, 0.1, 4.0, "menor", 5.0).unwrap();
        assert!(close(menor.critical, 2.1318, 1e-4) && !menor.compatible);
        assert!(c(0.3, 0.1, 4.0, "menor", 5.0).unwrap().compatible);
        assert_eq!(c(0.3, 0.1, 4.0, "otra", 5.0).unwrap().tails, "dos");

        let normal = compatibility(0.19, 0.06, inf, 0.08, inf, "dos", 5.0).unwrap();
        assert!(close(normal.statistic, 1.9, 1e-12) && close(normal.critical, 1.959964, 1e-6));
        assert!(normal.compatible && normal.nu == inf);
        assert!(close(
            c(0.1, 0.1, inf, "mayor", 5.0).unwrap().critical,
            1.644854,
            1e-6
        ));
        assert!(close(
            c(0.1, 0.1, inf, "dos", 10.0).unwrap().critical,
            1.644854,
            1e-6
        ));

        let undefined = compatibility(0.3, 0.1, f64::NAN, 0.1, 4.0, "dos", 5.0).unwrap();
        assert!(undefined.nu.is_nan() && close(undefined.critical, 1.959964, 1e-6));
        assert!(serde_json::to_value(&undefined)
            .unwrap()
            .get("nu")
            .is_none());
        assert!(serde_json::to_value(&normal).unwrap()["nu"].is_null());

        let ws = compatibility(0.3, 0.1, 4.0, 0.1, 4.0, "dos", 5.0).unwrap();
        assert!(close(ws.nu, 8.0, 1e-12) && close(ws.statistic, 0.3 / 0.02_f64.sqrt(), 1e-12));

        let below_one = c(0.3, 0.1, 0.5, "dos", 5.0).unwrap();
        assert!(below_one.nu.is_nan() && close(below_one.critical, 1.959964, 1e-6));
        assert!(c(0.3, 0.1, 1.0, "dos", 5.0).unwrap().nu == 1.0);
        assert_eq!(c(1e308, 1e-308, 4.0, "dos", 5.0), None);
        assert_eq!(c(0.3, 0.0, 4.0, "dos", 5.0), None);
        assert_eq!(c(f64::NAN, 0.1, 4.0, "dos", 5.0), None);
        assert_eq!(compatibility(0.3, 0.1, 4.0, inf, 4.0, "dos", 5.0), None);
    }

    #[test]
    fn reference_row_by_hand() {
        let inf = f64::INFINITY;
        let (dev, ok) = reference_row(10.2, 0.1, inf, 10.0, 0.0, "dos", 5.0);
        assert!(close(dev.unwrap(), 2.0, 1e-9));
        let ok = ok.unwrap();
        assert!(close(ok.statistic, 2.0, 1e-9) && close(ok.critical, 1.959964, 1e-6));
        assert!(!ok.compatible && ok.nu == inf && ok.with.is_empty());
        let (dev, yes) = reference_row(-10.1, 0.06, inf, -10.0, 0.08, "dos", 5.0);
        assert!(close(dev.unwrap(), -1.0, 1e-9));
        let yes = yes.unwrap();
        assert!(close(yes.statistic, -1.0, 1e-9) && yes.compatible);
        let (dev, none) = reference_row(3.0, 0.0, inf, 3.0, 0.0, "dos", 5.0);
        assert!(close(dev.unwrap(), 0.0, 1e-12) && none.is_none());
        let (dev, zero_ref) = reference_row(0.5, 0.1, inf, 0.0, 0.0, "mayor", 5.0);
        assert!(dev.is_none() && zero_ref.unwrap().tails == "mayor");
        assert_eq!(
            reference_row(f64::NAN, 0.1, inf, 1.0, 0.1, "dos", 5.0),
            (None, None)
        );
    }

    #[test]
    fn student_t_matches_the_table() {
        let t = |nu| Coverage::T(95.0).factor(nu).unwrap();
        assert!(close(t(4.0), 2.7764, 1e-4));
        assert!(close(t(10.0), 2.2281, 1e-4));
        assert!(close(t(1.0), 12.706, 1e-3));
        assert!(close(t(f64::INFINITY), 1.959964, 1e-6));
        assert_eq!(t(2.9), t(2.0));
        assert_eq!(t(3.0 - 1e-12), t(3.0));
        assert_eq!(Coverage::T(95.0).factor(0.5), None);
        assert_eq!(t(100000.5), Coverage::T(95.0).z());
        assert!(close(Coverage::T(68.27).z(), 1.0, 1e-3));
        assert!(close(Coverage::T(95.45).z(), 2.0, 1e-3));
        assert_eq!(Coverage::T(95.0).factor(0.0), None);
        assert!(close(t(1e3), 1.962339, 1e-6));
        assert!(close(t(5e4), 1.960011, 1e-6));
        assert!(close(t(99999.0), 1.959988, 1e-5));
        for nu in [1e5, 1e7, 1e12, 1e60, f64::MAX] {
            assert!(close(t(nu), 1.959964, 1e-4), "{nu}");
        }
        assert!(close(
            Coverage::T(99.0).factor(2e6).unwrap(),
            2.575829,
            1e-5
        ));
        let same = measured_with(&[0.1, 0.1, 0.1], DEFAULT_K, |_| 0.01);
        assert!(same.nu > 1e30, "{}", same.nu);
        assert!(close(t(same.nu), 1.959964, 1e-6));
        assert_eq!(Coverage::T(95.0).k(), DEFAULT_K);
    }

    #[test]
    fn nu_serializes_null_when_infinite() {
        let r = measured_given(10.0, 2.0, 2.0);
        assert!(serde_json::to_value(&r).unwrap()["nu"].is_null());
        let finite = measured_quantity(&[1.0, 2.0, 3.0], None, DEFAULT_K);
        assert_eq!(serde_json::to_value(&finite).unwrap()["nu"], 2.0);
    }
}
