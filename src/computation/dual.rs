use std::collections::HashMap;

use evalexpr::{Node, Operator, Value};

use super::formula::CONSTANTS;
use crate::uncertainty::unless_zero;

#[derive(Debug, Clone)]
pub(crate) struct Dual {
    pub v: f64,
    pub d: Vec<f64>,
    pub kink: bool,
}

impl Dual {
    pub(crate) fn constant(v: f64, n: usize) -> Self {
        Dual {
            v,
            d: vec![0.0; n],
            kink: false,
        }
    }

    pub(crate) fn variable(v: f64, index: usize, n: usize) -> Self {
        let mut d = vec![0.0; n];
        d[index] = 1.0;
        Dual { v, d, kink: false }
    }

    fn nan(n: usize) -> Self {
        Dual {
            v: f64::NAN,
            d: vec![f64::NAN; n],
            kink: false,
        }
    }

    fn chain(&self, v: f64, dv: f64) -> Self {
        Dual {
            v,
            d: self.d.iter().map(|&x| unless_zero(dv, x)).collect(),
            kink: self.kink,
        }
    }
}

fn mix(a: &Dual, wa: f64, b: &Dual, wb: f64, v: f64) -> Dual {
    Dual {
        v,
        d: a.d
            .iter()
            .zip(&b.d)
            .map(|(&x, &y)| unless_zero(wa, x) + unless_zero(wb, y))
            .collect(),
        kink: a.kink || b.kink,
    }
}

fn power(base: &Dual, exponent: &Dual) -> Dual {
    let v = base.v.powf(exponent.v);
    let by_base = if exponent.v == 0.0 {
        0.0
    } else {
        exponent.v * base.v.powf(exponent.v - 1.0)
    };
    let by_exponent = if v == 0.0 { 0.0 } else { base.v.ln() * v };
    mix(base, by_base, exponent, by_exponent, v)
}

pub(crate) type Weigh<'a> = &'a dyn Fn(&[f64]) -> f64;

pub(crate) fn eval_dual(
    node: &Node,
    bindings: &HashMap<&str, Dual>,
    n: usize,
    weigh: Weigh,
) -> Dual {
    let children = node.children();
    let child = |i: usize| {
        children
            .get(i)
            .map_or_else(|| Dual::nan(n), |c| eval_dual(c, bindings, n, weigh))
    };
    match node.operator() {
        Operator::RootNode if children.len() == 1 => child(0),
        Operator::Neg => {
            let a = child(0);
            a.chain(-a.v, -1.0)
        }
        op @ (Operator::Add
        | Operator::Sub
        | Operator::Mul
        | Operator::Div
        | Operator::Mod
        | Operator::Exp) => arithmetic(op, &child(0), &child(1)),
        Operator::Chain => child(children.len().saturating_sub(1)),
        Operator::Const {
            value: Value::Float(v),
        } => Dual::constant(*v, n),
        Operator::VariableIdentifierRead { identifier } => variable(identifier, bindings, n),
        Operator::FunctionIdentifier { identifier } => {
            let args: Vec<Dual> = arguments(children)
                .into_iter()
                .map(|a| eval_dual(a, bindings, n, weigh))
                .collect();
            function(identifier, &args, n, weigh)
        }
        _ => Dual::nan(n),
    }
}

fn arithmetic(op: &Operator, a: &Dual, b: &Dual) -> Dual {
    match op {
        Operator::Add => mix(a, 1.0, b, 1.0, a.v + b.v),
        Operator::Sub => mix(a, 1.0, b, -1.0, a.v - b.v),
        Operator::Mul => mix(a, b.v, b, a.v, a.v * b.v),
        Operator::Div => {
            let v = a.v / b.v;
            mix(a, 1.0 / b.v, b, -v / b.v, v)
        }
        Operator::Mod => remainder(a, b),
        Operator::Exp => power(a, b),
        _ => unreachable!(),
    }
}

fn remainder(a: &Dual, b: &Dual) -> Dual {
    let rest = a.v % b.v;
    let (wa, wb) = if rest == 0.0 && a.v != 0.0 {
        (f64::NAN, f64::NAN)
    } else {
        (1.0, -((a.v - rest) / b.v).round())
    };
    mix(a, wa, b, wb, rest)
}

fn variable(identifier: &str, bindings: &HashMap<&str, Dual>, n: usize) -> Dual {
    match CONSTANTS.iter().find(|(name, _)| *name == identifier) {
        Some(&(_, v)) => Dual::constant(v, n),
        None => bindings
            .get(identifier)
            .cloned()
            .unwrap_or_else(|| Dual::nan(n)),
    }
}

fn arguments(children: &[Node]) -> Vec<&Node> {
    let mut node = match children.first() {
        Some(node) => node,
        None => return vec![],
    };
    while matches!(node.operator(), Operator::RootNode) && node.children().len() == 1 {
        node = &node.children()[0];
    }
    match node.operator() {
        Operator::Tuple => node.children().iter().collect(),
        _ => vec![node],
    }
}

fn same_gradient(a: &[f64], b: &[f64]) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| x == y || (x.is_nan() && y.is_nan()))
}

fn extreme(winner: &Dual, args: &[Dual], weigh: Weigh) -> Dual {
    let tied: Vec<&Dual> = args
        .iter()
        .filter(|a| a.v == winner.v && !std::ptr::eq(*a, winner))
        .collect();
    let u = |a: &Dual| {
        let u = weigh(&a.d);
        (!u.is_nan(), if u.is_nan() { 0.0 } else { u })
    };
    let chosen = tied
        .iter()
        .fold(winner, |best, a| if u(a) > u(best) { a } else { best });
    Dual {
        v: winner.v,
        d: chosen.d.clone(),
        kink: winner.kink
            || tied.iter().any(|a| {
                a.kink || (!same_gradient(&a.d, &winner.d) && (u(a).1 > 0.0 || u(winner).1 > 0.0))
            }),
    }
}

type Unary = (&'static str, fn(f64) -> f64, fn(f64) -> f64);

const UNARY: [Unary; 19] = [
    ("math::sqrt", f64::sqrt, |x| 0.5 / x.sqrt()),
    ("math::cbrt", f64::cbrt, |x| 1.0 / (3.0 * x.cbrt().powi(2))),
    ("math::ln", f64::ln, |x| 1.0 / x),
    ("math::log10", f64::log10, |x| {
        1.0 / (x * std::f64::consts::LN_10)
    }),
    ("math::log2", f64::log2, |x| {
        1.0 / (x * std::f64::consts::LN_2)
    }),
    ("math::exp", f64::exp, f64::exp),
    ("math::exp2", f64::exp2, |x| {
        x.exp2() * std::f64::consts::LN_2
    }),
    ("math::sin", f64::sin, f64::cos),
    ("math::cos", f64::cos, |x| -x.sin()),
    ("math::tan", f64::tan, |x| 1.0 / x.cos().powi(2)),
    ("math::asin", f64::asin, |x| 1.0 / (1.0 - x * x).sqrt()),
    ("math::acos", f64::acos, |x| -1.0 / (1.0 - x * x).sqrt()),
    ("math::atan", f64::atan, |x| 1.0 / (1.0 + x * x)),
    ("math::sinh", f64::sinh, f64::cosh),
    ("math::cosh", f64::cosh, f64::sinh),
    ("math::tanh", f64::tanh, |x| 1.0 - x.tanh().powi(2)),
    ("math::asinh", f64::asinh, |x| 1.0 / (x * x + 1.0).sqrt()),
    ("math::acosh", f64::acosh, |x| 1.0 / (x * x - 1.0).sqrt()),
    ("math::atanh", f64::atanh, |x| 1.0 / (1.0 - x * x)),
];

fn function(name: &str, args: &[Dual], n: usize, weigh: Weigh) -> Dual {
    if let Some(&(_, f, df)) = UNARY.iter().find(|(u, _, _)| *u == name) {
        return match args {
            [a] => a.chain(f(a.v), df(a.v)),
            _ => Dual::nan(n),
        };
    }
    match (name, args) {
        ("math::abs", [a]) => absolute(a, weigh),
        ("min", [first, ..]) => extreme(pick(first, args, |a, best| a < best), args, weigh),
        ("max", [first, ..]) => extreme(pick(first, args, |a, best| a > best), args, weigh),
        _ => binary_function(name, args).unwrap_or_else(|| Dual::nan(n)),
    }
}

fn absolute(a: &Dual, weigh: Weigh) -> Dual {
    if a.v == 0.0 {
        Dual {
            kink: weigh(&a.d) > 0.0,
            ..a.chain(0.0, 1.0)
        }
    } else {
        a.chain(a.v.abs(), a.v.signum())
    }
}

fn pick<'a>(first: &'a Dual, args: &'a [Dual], better: fn(f64, f64) -> bool) -> &'a Dual {
    args[1..].iter().fold(first, |best, a| {
        if best.v.is_nan() || better(a.v, best.v) {
            a
        } else {
            best
        }
    })
}

fn binary_function(name: &str, args: &[Dual]) -> Option<Dual> {
    Some(match (name, args) {
        ("math::pow", [base, exponent]) => power(base, exponent),
        ("math::hypot", [a, b]) => {
            let v = a.v.hypot(b.v);
            mix(a, a.v / v, b, b.v / v, v)
        }
        ("math::atan2", [y, x]) => {
            let r2 = x.v * x.v + y.v * y.v;
            mix(y, x.v / r2, x, -y.v / r2, y.v.atan2(x.v))
        }
        ("math::log", [x, base]) => {
            let ln_base = base.v.ln();
            let v = x.v.ln() / ln_base;
            mix(x, 1.0 / (x.v * ln_base), base, -v / (base.v * ln_base), v)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::computation::formula::{eval_compiled, parse};

    fn at(formula: &str, point: &[(&str, f64)]) -> (Dual, f64, Vec<f64>) {
        let tree = parse(formula).unwrap();
        let n = point.len();
        let bindings: HashMap<&str, Dual> = point
            .iter()
            .enumerate()
            .map(|(i, &(s, v))| (s, Dual::variable(v, i, n)))
            .collect();
        let ones = vec![1.0; n];
        let dual = eval_dual(&tree, &bindings, n, &|d| {
            crate::uncertainty::propagated_u(d, &ones, &[])
        });
        let plain = |values: &[f64]| {
            let map: HashMap<&str, f64> = point
                .iter()
                .map(|&(s, _)| s)
                .zip(values.iter().copied())
                .collect();
            eval_compiled(&tree, &map)
        };
        let means: Vec<f64> = point.iter().map(|&(_, v)| v).collect();
        let numeric = (0..n)
            .map(|i| {
                let h = 1e-6 * means[i].abs().max(1.0);
                let mut x = means.clone();
                x[i] += h;
                let up = plain(&x);
                x[i] -= 2.0 * h;
                (up - plain(&x)) / (2.0 * h)
            })
            .collect();
        (dual, plain(&means), numeric)
    }

    #[test]
    fn every_function_matches_its_value_and_a_numerical_derivative() {
        let cases: &[(&str, &[(&str, f64)])] = &[
            ("a + b*c - a/b", &[("a", 1.3), ("b", 0.7), ("c", 2.1)]),
            ("-a^b", &[("a", 1.3), ("b", 0.7)]),
            ("a^2", &[("a", -1.3)]),
            ("math::sqrt(a)", &[("a", 2.0)]),
            ("math::cbrt(a)", &[("a", 2.0)]),
            ("math::ln(a)", &[("a", 2.0)]),
            ("math::log10(a)", &[("a", 2.0)]),
            ("math::log2(a)", &[("a", 2.0)]),
            ("math::exp(a)", &[("a", 0.4)]),
            ("math::exp(-a)", &[("a", 0.4)]),
            ("math::exp2(a)", &[("a", 0.4)]),
            ("math::abs(a)", &[("a", -0.4)]),
            ("math::sin(a)", &[("a", 0.4)]),
            ("math::cos(a)", &[("a", 0.4)]),
            ("math::tan(a)", &[("a", 0.4)]),
            ("math::asin(a)", &[("a", 0.4)]),
            ("math::acos(a)", &[("a", 0.4)]),
            ("math::atan(a)", &[("a", 0.4)]),
            ("math::sinh(a)", &[("a", 0.4)]),
            ("math::cosh(a)", &[("a", 0.4)]),
            ("math::tanh(a)", &[("a", 0.4)]),
            ("math::asinh(a)", &[("a", 0.4)]),
            ("math::acosh(a)", &[("a", 1.4)]),
            ("math::atanh(a)", &[("a", 0.4)]),
            ("math::pow(a, b)", &[("a", 1.3), ("b", 0.7)]),
            ("math::hypot(a, b)", &[("a", 1.3), ("b", 0.7)]),
            ("math::atan2(a, b)", &[("a", 1.3), ("b", -0.7)]),
            ("math::log(a, b)", &[("a", 5.0), ("b", 3.0)]),
            ("min(a, b, c)", &[("a", 1.3), ("b", 0.7), ("c", 2.1)]),
            ("max(a, b, c)", &[("a", 1.3), ("b", 0.7), ("c", 2.1)]),
            ("2*pi*a + e", &[("a", 1.3)]),
            ("a % b", &[("a", 7.3), ("b", 2.1)]),
            ("a % b", &[("a", -7.3), ("b", 2.1)]),
        ];
        for (formula, point) in cases {
            let (dual, value, numeric) = at(formula, point);
            assert_eq!(dual.v, value, "{formula}");
            for (exact, approx) in dual.d.iter().zip(&numeric) {
                assert!(
                    (exact - approx).abs() < 1e-6 * approx.abs().max(1.0),
                    "{formula}: {exact} vs {approx}"
                );
            }
        }
    }

    fn u_of(
        formula: &str,
        point: &[(&str, f64)],
        us: &[f64],
        factors: &[Vec<(usize, f64)>],
    ) -> f64 {
        let (dual, _, _) = at(formula, point);
        crate::uncertainty::propagated_u(&dual.d, us, factors)
    }

    fn relative(a: f64, b: f64) -> f64 {
        (a - b).abs() / b.abs()
    }

    #[test]
    fn exact_derivatives_where_finite_differences_struggled() {
        assert!(
            relative(
                u_of("a + b", &[("a", 1e-17), ("b", 1.0)], &[0.3, 0.4], &[]),
                0.5
            ) < 1e-12
        );
        assert!(relative(u_of("math::sqrt(a)", &[("a", 1e-8)], &[0.1], &[]), 500.0) < 1e-12);
        assert_eq!(u_of("1e12 + (a - 1)^3", &[("a", 1.0)], &[0.01], &[]), 0.0);
        assert!(relative(u_of("1 + a", &[("a", 0.0)], &[1e-12], &[]), 1e-12) < 1e-12);
        assert!(relative(u_of("1/a", &[("a", 1e-8)], &[0.1], &[]), 1e15) < 1e-12);
        assert!(relative(u_of("1/a", &[("a", 1e-8)], &[1e-10], &[]), 1e6) < 1e-12);
        let shared = [vec![(0, 0.1), (1, -0.3)]];
        assert!(
            relative(
                u_of(
                    "(a - 1) + b",
                    &[("a", 1.0), ("b", 1e-17)],
                    &[0.0, 0.0],
                    &shared
                ),
                0.2
            ) < 1e-12
        );
        let (m, b): (f64, f64) = (0.997, 1.004);
        let tiny = [vec![(0, 0.005), (1, -1e-12)]];
        let analytic = ((2.0 - b) / (m * m) * 0.005 - 1e-12 / m).abs();
        assert!(
            relative(
                u_of("(2 - b)/m", &[("m", m), ("b", b)], &[0.0, 0.0], &tiny),
                analytic
            ) < 1e-12
        );
    }

    #[test]
    fn a_constant_exponent_does_not_need_the_log_of_the_base() {
        let (dual, _, _) = at("a^2", &[("a", -1.5)]);
        assert_eq!(dual.d, vec![-3.0]);
    }

    #[test]
    fn kinks_take_one_whole_branch_and_are_flagged() {
        let (dual, _, _) = at("math::abs(a - b)", &[("a", 1.0), ("b", 1.0)]);
        assert_eq!((dual.d, dual.kink), (vec![1.0, -1.0], true));
        let (dual, _, _) = at("max(0, a)", &[("a", 0.0)]);
        assert_eq!((dual.d, dual.kink), (vec![1.0], true));
        let (dual, _, _) = at("max(a, b)", &[("a", 12.5), ("b", 12.5)]);
        assert_eq!((dual.d, dual.kink), (vec![1.0, 0.0], true));
        for formula in ["max(a, b) + a", "max(b, a) + a"] {
            let (dual, _, _) = at(formula, &[("a", 2.0), ("b", 2.0)]);
            assert!(dual.kink, "{formula}");
        }
        let (dual, _, _) = at("max(a, 2*b)", &[("a", 2.0), ("b", 1.0)]);
        assert_eq!((dual.d, dual.kink), (vec![0.0, 2.0], true));
        let (dual, _, _) = at("2*max(2*a, b)", &[("a", 6.25), ("b", 12.5)]);
        assert_eq!((dual.d, dual.kink), (vec![4.0, 0.0], true));
        let (dual, _, _) = at("min(a, a)", &[("a", 2.0)]);
        assert_eq!((dual.d, dual.kink), (vec![1.0], false));
        let (dual, _, _) = at("max(a, b)", &[("a", 2.0), ("b", 1.0)]);
        assert_eq!((dual.d, dual.kink), (vec![1.0, 0.0], false));
        let (dual, _, _) = at("math::abs(a)", &[("a", -0.4)]);
        assert_eq!((dual.d, dual.kink), (vec![-1.0], false));
        let (dual, _, _) = at("max(a^b, c)", &[("a", -2.0), ("b", 2.0), ("c", 1.0)]);
        assert!(dual.d[1].is_nan() && !dual.kink);
    }

    #[test]
    fn a_tie_prefers_the_argument_with_a_known_uncertainty() {
        let (dual, _, _) = at("max(a^b, a^2)", &[("a", -2.0), ("b", 2.0)]);
        assert_eq!((dual.d, dual.kink), (vec![-4.0, 0.0], true));
        let (dual, _, _) = at("max(a^2, a^b)", &[("a", -2.0), ("b", 2.0)]);
        assert_eq!((dual.d, dual.kink), (vec![-4.0, 0.0], true));
        let (dual, _, _) = at("max(a^b, a^b + c)", &[("a", -2.0), ("b", 2.0), ("c", 0.0)]);
        assert!(dual.d[1].is_nan() && !dual.kink);
        let (dual, _, _) = at("min(a, b)", &[("a", 2.0), ("b", 2.0)]);
        assert_eq!(dual.d, vec![1.0, 0.0]);
    }

    #[test]
    fn an_abs_at_zero_without_uncertainty_is_not_a_kink() {
        let (dual, _, _) = at("math::abs(a - a)", &[("a", 1.0)]);
        assert!(!dual.kink);
    }

    #[test]
    fn a_nan_argument_of_min_or_max_is_skipped_as_in_evalexpr() {
        for formula in [
            "min(math::sqrt(z), b)",
            "min(b, math::sqrt(z))",
            "max(math::sqrt(z), b)",
        ] {
            let (dual, value, _) = at(formula, &[("z", -1.0), ("b", 2.0)]);
            assert_eq!((dual.v, value), (2.0, 2.0), "{formula}");
            assert_eq!(dual.d, vec![0.0, 1.0], "{formula}");
        }
    }

    #[test]
    fn a_zero_factor_cancels_an_infinite_slope() {
        let (dual, _, _) = at(
            "(a - b)*math::sqrt(c)",
            &[("a", 1.0), ("b", 1.0), ("c", 0.0)],
        );
        assert_eq!(dual.d, vec![0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_remainder_on_its_jump_has_no_derivative() {
        let (dual, _, _) = at("a % b", &[("a", 6.0), ("b", 2.0)]);
        assert!(dual.d.iter().all(|x| x.is_nan()));
        let (dual, _, _) = at("a % b", &[("a", 0.0), ("b", 360.0)]);
        assert_eq!(dual.d, vec![1.0, 0.0]);
        let (dual, value, _) = at("a % b", &[("a", 1.0), ("b", 0.1)]);
        assert_eq!(dual.v, value);
        assert_eq!(dual.d, vec![1.0, -9.0]);
    }

    #[test]
    fn a_chain_is_worth_its_last_expression() {
        let (dual, value, _) = at("a; 4*a^2", &[("a", 1.5)]);
        assert_eq!(dual.v, value);
        assert_eq!(dual.d, vec![12.0]);
    }

    #[test]
    fn powers_at_a_zero_base_take_their_limits() {
        for formula in ["a^0", "math::pow(a, 0)"] {
            let (dual, _, _) = at(formula, &[("a", 0.0)]);
            assert_eq!(dual.d, vec![0.0], "{formula}");
        }
        for formula in ["a^b", "math::pow(a, b)"] {
            let (dual, _, _) = at(formula, &[("a", 0.0), ("b", 2.0)]);
            assert_eq!(dual.d, vec![0.0, 0.0], "{formula}");
            let (dual, _, _) = at(formula, &[("a", 3.0), ("b", 0.0)]);
            assert_eq!(dual.d, vec![0.0, 3.0_f64.ln()], "{formula}");
        }
    }

    #[test]
    fn unknown_operators_give_nan() {
        let (dual, _, _) = at("a > 2", &[("a", 3.0)]);
        assert!(dual.v.is_nan());
    }
}
