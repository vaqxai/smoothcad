//! k-smooth multiplicative arithmetic engine.
//!
//! Implements the model from "System zapisu multiplikatywnego i arytmetyka liczb k-gładkich":
//!  §1  exponent-vector representation  x <-> e_x in Z^n, isomorphism Phi_k
//!  §2  multiplicative group (D_k, ·) ~ (Z^n, +)
//!  §3  allowed addition: generalised GCD reduction + S-unit table lookup (O(1))
//!  §4  disallowed addition: Fermat/Euler congruence sieve, p-adic valuation, canonical embedding
//!  §7  structural penalty budget, early exit, Proportional Snap (continued fractions + vector neighbourhood)
//!  §8  local project unit U (metres only at the I/O boundary), §6.3 LCM projection onto Z.

use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// All primes up to the hard base limit `MAX_K` (= 97, 25 coordinates).
pub const MAX_K: u32 = 97;
pub const PRIMES: [u32; 25] = [
    2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
];

/// π(k): number of primes <= k.
pub fn prime_pi(k: u32) -> usize {
    PRIMES.iter().take_while(|&&p| p <= k).count()
}

fn sup(n: i64) -> String {
    const D: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    let mut s = String::new();
    if n < 0 {
        s.push('⁻');
    }
    for c in n.unsigned_abs().to_string().chars() {
        s.push(D[c.to_digit(10).unwrap() as usize]);
    }
    s
}

// ───────────────────────────── exact boundary rationals ─────────────────────────────

/// Exact rational used only at the I/O boundary (metres, millimetres, external catalogue sizes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q {
    pub n: BigInt,
    pub d: BigInt,
}

impl Q {
    pub fn new(n: impl Into<BigInt>, d: impl Into<BigInt>) -> Self {
        let (mut n, mut d) = (n.into(), d.into());
        assert!(!d.is_zero(), "zero denominator");
        if d.is_negative() {
            n = -n;
            d = -d;
        }
        let g = n.gcd(&d);
        if !g.is_zero() && !g.is_one() {
            n /= &g;
            d /= &g;
        }
        Q { n, d }
    }
    pub fn int(v: i64) -> Self {
        Q::new(v, 1)
    }
    /// Parse "84.59", "8459/100", "12", "-3.5" exactly (like Python's `Fraction(str)`).
    pub fn parse(s: &str) -> Option<Q> {
        let s = s.trim().replace(',', ".");
        if let Some((a, b)) = s.split_once('/') {
            let a = Q::parse(a)?;
            let b = Q::parse(b)?;
            if b.n.is_zero() {
                return None;
            }
            return Some(a.div(&b));
        }
        let (neg, body) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s.as_str()),
        };
        let (ip, fp) = body.split_once('.').unwrap_or((body, ""));
        if ip.is_empty() && fp.is_empty() {
            return None;
        }
        if !ip.chars().chain(fp.chars()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let digits = format!("{ip}{fp}");
        let n: BigInt = digits.parse().ok()?;
        let d = BigInt::from(10u32).pow(fp.len() as u32);
        Some(Q::new(if neg { -n } else { n }, d))
    }
    pub fn mul(&self, o: &Q) -> Q {
        Q::new(&self.n * &o.n, &self.d * &o.d)
    }
    pub fn div(&self, o: &Q) -> Q {
        Q::new(&self.n * &o.d, &self.d * &o.n)
    }
    pub fn add(&self, o: &Q) -> Q {
        Q::new(&self.n * &o.d + &o.n * &self.d, &self.d * &o.d)
    }
    pub fn sub(&self, o: &Q) -> Q {
        Q::new(&self.n * &o.d - &o.n * &self.d, &self.d * &o.d)
    }
    pub fn abs(&self) -> Q {
        Q::new(self.n.abs(), self.d.clone())
    }
    pub fn is_zero(&self) -> bool {
        self.n.is_zero()
    }
    /// Round half away from zero to an integer.
    pub fn round(&self) -> BigInt {
        let two = BigInt::from(2);
        let num = &self.n * &two + if self.n.is_negative() { -&self.d } else { self.d.clone() };
        let den = &self.d * &two;
        // truncating division toward zero
        let (q, _) = num.div_rem(&den);
        q
    }
    pub fn floor(&self) -> BigInt {
        self.n.div_floor(&self.d)
    }
    pub fn to_f64(&self) -> f64 {
        ratio_to_f64(&self.n, &self.d)
    }
    pub fn lt(&self, o: &Q) -> bool {
        &self.n * &o.d < &o.n * &self.d
    }
}

impl std::fmt::Display for Q {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.d.is_one() {
            write!(f, "{}", self.n)
        } else {
            write!(f, "{}/{}", self.n, self.d)
        }
    }
}

fn ratio_to_f64(n: &BigInt, d: &BigInt) -> f64 {
    // Scale both to keep ~60 significant bits, then divide in f64.
    let nb = n.bits() as i64;
    let db = d.bits() as i64;
    let shift_n = (nb - 60).max(0);
    let shift_d = (db - 60).max(0);
    let nf = (n >> shift_n as usize).to_f64().unwrap_or(f64::NAN);
    let df = (d >> shift_d as usize).to_f64().unwrap_or(f64::NAN);
    nf / df * 2f64.powi((shift_n - shift_d) as i32)
}

// ───────────────────────────── §1 exponent vectors ─────────────────────────────

/// A dimension in D_k ∪ {0}: either the zero dimension or an exponent vector over the prime base.
/// Coordinate i is the exponent of `PRIMES[i]`; missing trailing coordinates are 0
/// (that is exactly the canonical embedding ι of §4).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dim {
    Zero,
    V(Vec<i32>),
}

impl Default for Dim {
    fn default() -> Self {
        Dim::Zero
    }
}

impl Dim {
    pub fn one() -> Dim {
        Dim::V(vec![])
    }
    pub fn is_zero(&self) -> bool {
        matches!(self, Dim::Zero)
    }
    pub fn exps(&self) -> &[i32] {
        match self {
            Dim::Zero => &[],
            Dim::V(v) => v,
        }
    }
    pub fn e(&self, i: usize) -> i32 {
        self.exps().get(i).copied().unwrap_or(0)
    }
    /// Largest prime with a non-zero exponent (its smoothness order), 1 for the unit.
    pub fn order(&self) -> u32 {
        self.exps().iter().enumerate().rev().find(|(_, e)| **e != 0).map(|(i, _)| PRIMES[i]).unwrap_or(1)
    }
    fn norm(mut v: Vec<i32>) -> Dim {
        while v.last() == Some(&0) {
            v.pop();
        }
        Dim::V(v)
    }
    /// Pad (canonical embedding ι) to `n` coordinates.
    pub fn embed(&mut self, n: usize) {
        if let Dim::V(v) = self {
            if v.len() < n {
                v.resize(n, 0);
            }
        }
    }
    /// From a natural number known to be MAX_K-smooth; None if not smooth (or zero).
    pub fn from_u128(mut v: u128) -> Option<Dim> {
        if v == 0 {
            return None;
        }
        let mut e = vec![0; 25];
        for (i, &p) in PRIMES.iter().enumerate() {
            while v % p as u128 == 0 {
                v /= p as u128;
                e[i] += 1;
            }
        }
        (v == 1).then(|| Dim::norm(e))
    }
    pub fn int(v: u64) -> Dim {
        if v == 0 { Dim::Zero } else { Dim::from_u128(v as u128).expect("integer not 97-smooth") }
    }
    pub fn frac(n: u64, d: u64) -> Dim {
        Dim::int(n).div(&Dim::int(d))
    }

    /// §2 group operation ⊕ (multiplication of dimensions).
    pub fn mul(&self, o: &Dim) -> Dim {
        match (self, o) {
            (Dim::Zero, _) | (_, Dim::Zero) => Dim::Zero,
            (Dim::V(a), Dim::V(b)) => {
                let n = a.len().max(b.len());
                Dim::norm((0..n).map(|i| self.e(i) + o.e(i)).collect())
            }
        }
    }
    /// §2 inverse element (division).
    pub fn div(&self, o: &Dim) -> Dim {
        match (self, o) {
            (Dim::Zero, _) => Dim::Zero,
            (_, Dim::Zero) => panic!("division by the zero dimension"),
            (Dim::V(a), Dim::V(b)) => {
                let n = a.len().max(b.len());
                Dim::norm((0..n).map(|i| self.e(i) - o.e(i)).collect())
            }
        }
    }

    /// Φ_k: the exact fraction num/den.
    pub fn num_den(&self) -> (BigUint, BigUint) {
        let (mut n, mut d) = (BigUint::one(), BigUint::one());
        match self {
            Dim::Zero => (BigUint::zero(), BigUint::one()),
            Dim::V(v) => {
                for (i, &e) in v.iter().enumerate() {
                    let p = BigUint::from(PRIMES[i]);
                    if e > 0 {
                        n *= p.pow(e as u32);
                    } else if e < 0 {
                        d *= p.pow((-e) as u32);
                    }
                }
                (n, d)
            }
        }
    }
    pub fn to_q(&self) -> Q {
        let (n, d) = self.num_den();
        Q::new(BigInt::from_biguint(Sign::Plus, n), BigInt::from_biguint(Sign::Plus, d))
    }
    /// Lossy rendering-only conversion (the boundary of the system).
    pub fn to_f64(&self) -> f64 {
        match self {
            Dim::Zero => 0.0,
            Dim::V(v) => v.iter().enumerate().map(|(i, &e)| (PRIMES[i] as f64).powi(e)).product(),
        }
    }
    /// Weighted complexity Σ|e_i|·ln p_i (description length of the dimension).
    pub fn complexity(&self) -> f64 {
        self.exps().iter().enumerate().map(|(i, e)| e.unsigned_abs() as f64 * (PRIMES[i] as f64).ln()).sum()
    }
    pub fn fmt_frac(&self) -> String {
        match self {
            Dim::Zero => "0".into(),
            _ => {
                let (n, d) = self.num_den();
                if d.is_one() { n.to_string() } else { format!("{n}/{d}") }
            }
        }
    }
    /// "2¹·3²·5⁻¹" style.
    pub fn fmt_factors(&self) -> String {
        match self {
            Dim::Zero => "0".into(),
            Dim::V(v) => {
                let parts: Vec<String> = v
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| **e != 0)
                    .map(|(i, &e)| format!("{}{}", PRIMES[i], sup(e as i64)))
                    .collect();
                if parts.is_empty() { "1".into() } else { parts.join("·") }
            }
        }
    }
    /// "[1, 2, -1, 0]" padded to `n` coordinates.
    pub fn fmt_vec(&self, n: usize) -> String {
        match self {
            Dim::Zero => "∅ (zero dim)".into(),
            Dim::V(_) => {
                let n = n.max(self.exps().len());
                let s: Vec<String> = (0..n).map(|i| self.e(i).to_string()).collect();
                format!("[{}]", s.join(", "))
            }
        }
    }
    /// Exact comparison.
    pub fn cmp_value(&self, o: &Dim) -> std::cmp::Ordering {
        let (a, b) = (self.to_q(), o.to_q());
        (&a.n * &b.d).cmp(&(&b.n * &a.d))
    }
}

/// Generalised GCD: e_g = min(e_x, e_y) coordinatewise.
pub fn gen_gcd(x: &Dim, y: &Dim) -> Dim {
    let n = x.exps().len().max(y.exps().len());
    Dim::norm((0..n).map(|i| x.e(i).min(y.e(i))).collect())
}

/// Factor a small natural number over primes <= `cap`; None if it has a larger factor.
pub fn factor_small(mut v: u128, cap: u32) -> Option<Dim> {
    if v == 0 {
        return None;
    }
    let mut e = vec![0i32; 25];
    for (i, &p) in PRIMES.iter().enumerate() {
        if p > cap {
            break;
        }
        while v % p as u128 == 0 {
            v /= p as u128;
            e[i] += 1;
        }
    }
    (v == 1).then(|| Dim::norm(e))
}

fn factor_big(v: &BigUint, cap: u32) -> Option<Dim> {
    if let Some(s) = v.to_u128() {
        return factor_small(s, cap);
    }
    let mut v = v.clone();
    let mut e = vec![0i32; 25];
    for (i, &p) in PRIMES.iter().enumerate() {
        if p > cap {
            break;
        }
        let pb = BigUint::from(p);
        loop {
            let (q, r) = v.div_rem(&pb);
            if !r.is_zero() {
                break;
            }
            v = q;
            e[i] += 1;
        }
    }
    v.is_one().then(|| Dim::norm(e))
}

// ───────────────────────────── §3 S-unit table ─────────────────────────────

/// Core S-unit table for the base B_7 = {2,3,5,7} (hybrid strategy of §5.3: the O(1) table
/// covers the small core; everything else goes to the congruence sieve).
pub struct SUnitTable {
    /// (min(x',y'), max(x',y')) -> e_{z'}
    pub map: HashMap<(u64, u64), Dim>,
    pub core_k: u32,
}

impl SUnitTable {
    /// "Offline" construction: enumerate coprime pairs of 7-smooth numbers with 7-smooth sum.
    pub fn build(core_k: u32, bound: u64) -> SUnitTable {
        let base: Vec<u64> = PRIMES.iter().take_while(|&&p| p <= core_k).map(|&p| p as u64).collect();
        let mut smooth = vec![1u64];
        for &p in &base {
            let mut ext = Vec::new();
            for &s in &smooth {
                let mut v = s * p;
                while v <= bound {
                    ext.push(v);
                    v *= p;
                }
            }
            smooth.extend(ext);
        }
        smooth.sort_unstable();
        let is_smooth = |mut v: u64| {
            for &p in &base {
                while v % p == 0 {
                    v /= p;
                }
            }
            v == 1
        };
        let mut map = HashMap::new();
        for (i, &x) in smooth.iter().enumerate() {
            for &y in &smooth[i..] {
                let z = x + y;
                if z > bound {
                    break;
                }
                if x.gcd(&y) == 1 && is_smooth(z) {
                    map.insert((x, y), Dim::int(z));
                }
            }
        }
        SUnitTable { map, core_k }
    }
    pub fn global() -> &'static SUnitTable {
        static T: OnceLock<SUnitTable> = OnceLock::new();
        T.get_or_init(|| SUnitTable::build(7, 2_000_000))
    }
    fn lookup(&self, x: &Dim, y: &Dim) -> Option<&Dim> {
        if x.order() > self.core_k || y.order() > self.core_k {
            return None;
        }
        let xv = dim_u64(x)?;
        let yv = dim_u64(y)?;
        self.map.get(&(xv.min(yv), xv.max(yv)))
    }
}

fn dim_u64(d: &Dim) -> Option<u64> {
    let mut v: u64 = 1;
    for (i, &e) in d.exps().iter().enumerate() {
        if e < 0 {
            return None;
        }
        for _ in 0..e {
            v = v.checked_mul(PRIMES[i] as u64)?;
        }
    }
    Some(v)
}

// ───────────────────────────── §4 congruence sieve helpers ─────────────────────────────

fn powmod(mut b: u128, mut e: u128, m: u128) -> u128 {
    let mut r = 1 % m;
    b %= m;
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % m;
        }
        b = b * b % m;
        e >>= 1;
    }
    r
}

/// ∏ p_i^{e_i} mod q^m with Fermat/Euler exponent reduction (exponents mod φ(q^m) for p ≠ q).
fn eval_mod(x: &Dim, q: u32, m: u32) -> u128 {
    let qm = (q as u128).pow(m);
    let phi = (q as u128).pow(m - 1) * (q as u128 - 1);
    let mut r: u128 = 1 % qm;
    for (i, &e) in x.exps().iter().enumerate() {
        debug_assert!(e >= 0);
        if e == 0 {
            continue;
        }
        let p = PRIMES[i];
        let f = if p == q {
            if e as u32 >= m { 0 } else { (q as u128).pow(e as u32) }
        } else {
            powmod(p as u128, e as u128 % phi, qm)
        };
        r = r * f % qm;
    }
    r
}

#[derive(Clone, Debug, PartialEq)]
pub enum Method {
    /// One operand is 0, or x' = y' in a subtraction.
    Trivial,
    /// O(1) S-unit table hit (§3).
    Table,
    /// Congruence sieve (§4) succeeded within the penalty budget.
    Sieve,
}

#[derive(Clone, Debug)]
pub struct OpOk {
    pub result: Dim,
    pub new_k: u32,
    pub penalty: u32,
    pub method: Method,
    pub trace: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct OpErr {
    pub reason: String,
    pub trace: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SnapResult {
    pub y_cand: Dim,
    pub ok: OpOk,
    pub delta: f64,
}

#[derive(Clone, Debug)]
pub struct ValueSnap {
    pub dim: Dim,
    pub delta: Q,
    pub penalty: u32,
    pub source: &'static str,
}

// ───────────────────────────── the space D_k (context) ─────────────────────────────

/// The current smooth space D_k with its penalty budget (§7.2).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Space {
    pub k: u32,
    pub max_k: u32,
    pub penalty_budget: u32,
    pub total_penalty: u32,
}

impl Default for Space {
    fn default() -> Self {
        Space { k: 7, max_k: MAX_K, penalty_budget: 5, total_penalty: 0 }
    }
}

impl Space {
    pub fn n(&self) -> usize {
        prime_pi(self.k)
    }
    pub fn base(&self) -> &'static [u32] {
        &PRIMES[..self.n()]
    }
    pub fn remaining(&self) -> u32 {
        self.penalty_budget.saturating_sub(self.total_penalty)
    }
    /// Kara(k → k_new) = max(0, π(k_new) − π(k)).
    pub fn penalty_for(&self, k_new: u32) -> u32 {
        (prime_pi(k_new) as i64 - self.n() as i64).max(0) as u32
    }
    /// Largest admissible order given the remaining budget (early-exit threshold k_cap).
    pub fn k_cap(&self) -> u32 {
        let idx = (self.n() + self.remaining() as usize).min(prime_pi(self.max_k));
        PRIMES[idx - 1].max(self.k)
    }
    /// Apply an operation result: extend the base (the caller embeds registered vectors).
    pub fn commit(&mut self, ok: &OpOk) {
        self.upgrade(ok.new_k).expect("op was validated against the budget");
    }
    pub fn upgrade(&mut self, new_k: u32) -> Result<u32, String> {
        if new_k <= self.k {
            return Ok(0);
        }
        if new_k > self.max_k {
            return Err(format!("order {new_k} exceeds the base limit {}", self.max_k));
        }
        let pen = self.penalty_for(new_k);
        if self.total_penalty + pen > self.penalty_budget {
            return Err(format!("no penalty budget left for the jump to k={new_k} (cost {pen})"));
        }
        self.total_penalty += pen;
        self.k = PRIMES[prime_pi(new_k) - 1];
        Ok(pen)
    }

    /// Classify an exact external rational: is it in D_{k'} for an affordable k'?
    pub fn admit_q(&self, q: &Q) -> Result<(Dim, u32), String> {
        if q.is_zero() {
            return Ok((Dim::Zero, self.k));
        }
        let q = q.abs();
        let cap = self.k_cap();
        let n = factor_big(&q.n.magnitude().clone(), cap);
        let d = factor_big(&q.d.magnitude().clone(), cap);
        match (n, d) {
            (Some(n), Some(d)) => {
                let dim = n.div(&d);
                Ok((dim.clone(), dim.order().max(self.k)))
            }
            _ => Err(format!("{q} has a prime factor > k_cap = {cap} (budget left {})", self.remaining())),
        }
    }

    /// x ± y following §3 → §4 → §7.2. Pure: does not change the space; call `commit` to apply.
    /// Subtraction uses the metric d(x,y) = |x − y|.
    pub fn combine(&self, x: &Dim, y: &Dim, sub: bool) -> Result<OpOk, OpErr> {
        let op = if sub { "−" } else { "+" };
        let mut tr = Vec::new();
        tr.push(format!("{} {op} {}   (k={}, budget left {})", x.fmt_frac(), y.fmt_frac(), self.k, self.remaining()));
        let trivial = |r: Dim, tr: Vec<String>| Ok(OpOk { new_k: self.k, penalty: 0, result: r, method: Method::Trivial, trace: tr });
        match (x, y) {
            (Dim::Zero, Dim::Zero) => return trivial(Dim::Zero, tr),
            (Dim::Zero, v) | (v, Dim::Zero) => {
                tr.push("one operand is the zero dimension".into());
                return trivial(v.clone(), tr);
            }
            _ => {}
        }
        // Step 1: generalised GCD reduction.
        let g = gen_gcd(x, y);
        let xr = x.div(&g);
        let yr = y.div(&g);
        tr.push(format!("e_g = min(e_x, e_y) = {}  →  g = {}", g.fmt_vec(self.n()), g.fmt_frac()));
        tr.push(format!("x' = {} = {},  y' = {} = {}", xr.fmt_factors(), xr.fmt_frac(), yr.fmt_factors(), yr.fmt_frac()));
        if sub && xr == yr {
            tr.push("x' = y'  ⇒  d(x,y) = 0".into());
            return trivial(Dim::Zero, tr);
        }
        // Step 2: O(1) S-unit table (addition only; table is for x'+y'=z').
        if !sub {
            if let Some(z) = SUnitTable::global().lookup(&xr, &yr) {
                let new_k = z.order().max(self.k);
                let penalty = self.penalty_for(new_k);
                tr.push(format!("S-unit table hit: {} + {} = {} = {}", xr.fmt_frac(), yr.fmt_frac(), z.fmt_frac(), z.fmt_factors()));
                if new_k > self.k {
                    if penalty > self.remaining() || new_k > self.max_k {
                        tr.push(format!("jump k={}→{new_k} costs {penalty} > budget", self.k));
                        return Err(OpErr { reason: "S-unit jump exceeds the penalty budget".into(), trace: tr });
                    }
                    tr.push(format!("jump k={}→{new_k}, penalty {penalty}", self.k));
                }
                let result = g.mul(z);
                tr.push(format!("e_(x+y) = e_g ⊕ e_z' = {}", result.fmt_vec(prime_pi(new_k))));
                return Ok(OpOk { result, new_k, penalty, method: Method::Table, trace: tr });
            }
        } else if let Some(z) = {
            // x' − y' = z'  ⇔  min + z' = max : a table hit too.
            let (lo, hi) = if xr.cmp_value(&yr).is_lt() { (&xr, &yr) } else { (&yr, &xr) };
            let t = SUnitTable::global();
            // we need lo + z = hi; scan only when both are tiny
            match (dim_u64(lo), dim_u64(hi)) {
                (Some(l), Some(h)) if lo.order() <= t.core_k && hi.order() <= t.core_k => {
                    let z = h - l;
                    t.map.get(&(l.min(z), l.max(z))).filter(|r| dim_u64(r) == Some(h)).map(|_| Dim::int(z))
                }
                _ => None,
            }
        } {
            let new_k = z.order().max(self.k);
            let penalty = self.penalty_for(new_k);
            tr.push(format!("S-unit table hit: |x' − y'| = {} = {}", z.fmt_frac(), z.fmt_factors()));
            if penalty > self.remaining() || new_k > self.max_k {
                return Err(OpErr { reason: "S-unit jump exceeds the penalty budget".into(), trace: tr });
            }
            let result = g.mul(&z);
            return Ok(OpOk { result, new_k, penalty, method: Method::Table, trace: tr });
        }
        // Step 3: congruence sieve up to k_cap (early exit).
        let cap = self.k_cap();
        tr.push(format!("not in S-unit table → congruence sieve over q ≤ k_cap = {cap}"));
        let (xb, _) = xr.num_den();
        let (yb, _) = yr.num_den();
        let z_big = if sub { if xb > yb { &xb - &yb } else { &yb - &xb } } else { &xb + &yb };
        let mut found = vec![0i32; 25];
        let mut divided = BigUint::one();
        for (qi, &q) in PRIMES.iter().enumerate() {
            if q > cap {
                break;
            }
            let test = |m: u32| -> bool {
                let a = eval_mod(&xr, q, m);
                let b = eval_mod(&yr, q, m);
                let qm = (q as u128).pow(m);
                if sub { (a + qm - b) % qm == 0 } else { (a + b) % qm == 0 }
            };
            if !test(1) {
                continue;
            }
            // p-adic valuation via Euler's theorem with φ(q^m).
            let mut m = 1;
            while (q as u128).checked_pow(m + 1).is_some_and(|v| v < (1u128 << 62))
                && BigUint::from(q).pow(m + 1) <= z_big
                && test(m + 1)
            {
                m += 1;
            }
            found[qi] = m as i32;
            divided *= BigUint::from(q).pow(m);
            tr.push(format!("  q={q}: ({} mod {q} {op} {} mod {q}) ≡ 0  ⇒  v_{q}(z') = {m}", eval_mod(&xr, q, 1), eval_mod(&yr, q, 1)));
        }
        let residual = &z_big / &divided;
        if !residual.is_one() {
            let bits = residual.bits();
            let r_str = if bits <= 40 { residual.to_string() } else { format!("≈2^{bits}") };
            tr.push(format!("residual r = {r_str} > 1 has only prime factors > {cap}  ⇒  EARLY EXIT"));
            return Err(OpErr { reason: format!("sum leaves D_{cap} (residual {r_str}); rejected by the early-exit guard"), trace: tr });
        }
        let z = Dim::norm(found);
        let new_k = z.order().max(self.k);
        let penalty = self.penalty_for(new_k);
        tr.push(format!("z' = {} = {}", z.fmt_frac(), z.fmt_factors()));
        if new_k > self.k {
            tr.push(format!("k_new = {new_k}: canonical embedding ι adds {penalty} zero coordinate(s), penalty {penalty}"));
        }
        let result = g.mul(&z);
        tr.push(format!("e_(x{op}y) = e_g ⊕ e_z' = {}", result.fmt_vec(prime_pi(new_k))));
        Ok(OpOk { result, new_k, penalty, method: Method::Sieve, trace: tr })
    }

    /// §7.3 Proportional Snap for additive operations: search the vector neighbourhood
    /// N(e_y) = { e_y ± u_i } and its radius-2 closure (which contains the fine ratio moves
    /// e_y + u_i − u_j, i.e. y·p_i/p_j) for the y_cand closest to y such that x ± y_cand passes.
    /// The snap is a projection onto the *current* D_k: it never spends penalty budget.
    pub fn snap_combine(&self, x: &Dim, y: &Dim, sub: bool, max_radius: u32) -> Option<SnapResult> {
        let mut frozen = self.clone();
        frozen.penalty_budget = frozen.total_penalty;
        let n = self.n();
        let yf = y.to_f64();
        let mut frontier = vec![y.clone()];
        let mut seen = std::collections::HashSet::new();
        seen.insert(y.clone());
        let mut best: Option<SnapResult> = None;
        for _r in 1..=max_radius {
            let mut next = Vec::new();
            for c in &frontier {
                for i in 0..n {
                    for s in [1, -1] {
                        let mut u = vec![0; i + 1];
                        u[i] = s;
                        let cand = c.mul(&Dim::norm(u));
                        if seen.insert(cand.clone()) {
                            next.push(cand);
                        }
                    }
                }
            }
            for cand in &next {
                if let Ok(ok) = frozen.combine(x, cand, sub) {
                    if sub && ok.result.is_zero() {
                        continue;
                    }
                    let delta = (cand.to_f64() - yf).abs();
                    let better = match &best {
                        None => true,
                        Some(b) => delta < b.delta - 1e-12 || ((delta - b.delta).abs() <= 1e-12 && ok.penalty < b.ok.penalty),
                    };
                    if better {
                        best = Some(SnapResult { y_cand: cand.clone(), ok, delta });
                    }
                }
            }
            frontier = next;
        }
        // Extension: also consider the nearest nodes of the multiplicative grid (den ≤ 12) around y,
        // which are often far closer than the multiplicative neighbours y·p^±1.
        let reach = best.as_ref().map(|b| b.delta).unwrap_or(yf * 0.25 + 1.0).min(yf * 0.25 + 1.0);
        let mut nodes = frozen.grid_nodes(yf - reach, yf + reach, 12, 4000);
        nodes.sort_by(|p, q| (p.1 - yf).abs().total_cmp(&(q.1 - yf).abs()));
        for (cand, v) in nodes.into_iter().take(400) {
            let delta = (v - yf).abs();
            if best.as_ref().is_some_and(|b| delta >= b.delta) {
                break;
            }
            if let Ok(ok) = frozen.combine(x, &cand, sub) {
                if !(sub && ok.result.is_zero()) {
                    best = Some(SnapResult { y_cand: cand, ok, delta });
                    break;
                }
            }
        }
        best
    }

    /// Nodes n/d of the dynamic multiplicative grid in [lo, hi] (n, d k-smooth, d ≤ max_den).
    pub fn grid_nodes(&self, lo: f64, hi: f64, max_den: u64, limit: usize) -> Vec<(Dim, f64)> {
        let mut out: Vec<(Dim, f64)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for d in smooth_dens(self.k, max_den) {
            let (n0, n1) = ((lo.max(0.0) * d as f64).ceil() as i64, (hi * d as f64).floor() as i64);
            if n1 - n0 > 2000 {
                continue;
            }
            for n in n0.max(0)..=n1 {
                let dim = if n == 0 {
                    Dim::Zero
                } else {
                    match factor_small(n as u128, self.k) {
                        Some(nd) => nd.div(&Dim::int(d)),
                        None => continue,
                    }
                };
                if seen.insert(dim.clone()) {
                    let v = n as f64 / d as f64;
                    out.push((dim, v));
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// §7.3 input snap: project an external rational α onto D_k using continued-fraction convergents
    /// and simple divisions with k-smooth denominators ≤ `max_den`. Sorted by δ = |α − α*|.
    pub fn snap_value(&self, alpha: &Q, max_den: u64, allow_penalty: bool) -> Vec<ValueSnap> {
        let alpha = alpha.abs();
        let cap = if allow_penalty { self.k_cap() } else { self.k };
        let mut out: Vec<ValueSnap> = Vec::new();
        let push = |n: &BigInt, d: &BigInt, src: &'static str, out: &mut Vec<ValueSnap>| {
            if d.is_zero() || n.is_negative() {
                return;
            }
            let cq = Q::new(n.clone(), d.clone());
            let dim = if cq.is_zero() {
                Dim::Zero
            } else {
                match (factor_big(cq.n.magnitude(), cap), factor_big(cq.d.magnitude(), cap)) {
                    (Some(a), Some(b)) => a.div(&b),
                    _ => return,
                }
            };
            if out.iter().any(|v| v.dim == dim) {
                return;
            }
            let penalty = self.penalty_for(dim.order());
            out.push(ValueSnap { delta: alpha.sub(&cq).abs(), dim, penalty, source: src });
        };
        // continued-fraction convergents p_m/q_m
        let (mut h0, mut h1) = (BigInt::zero(), BigInt::one());
        let (mut k0, mut k1) = (BigInt::one(), BigInt::zero());
        let mut r = alpha.clone();
        for _ in 0..40 {
            let a = r.floor();
            let h2 = &a * &h1 + &h0;
            let k2 = &a * &k1 + &k0;
            if k2 > BigInt::from(max_den) {
                break;
            }
            push(&h2, &k2, "continued fraction", &mut out);
            (h0, h1, k0, k1) = (h1, h2, k1, k2);
            let frac = r.sub(&Q::new(a, 1));
            if frac.is_zero() {
                break;
            }
            r = Q::new(frac.d, frac.n);
        }
        // simple divisions n/d with k-smooth d
        for d in 1..=max_den {
            if factor_small(d as u128, cap).is_none() {
                continue;
            }
            let db = BigInt::from(d);
            // nearest k-smooth numerators below and above α·d (scan outward)
            let base = alpha.mul(&Q::new(db.clone(), 1)).floor();
            for dir in [-1i64, 1] {
                let start = if dir < 0 { 0 } else { 1 };
                for step in start..2000i64 {
                    let n = &base + dir * step;
                    if n.is_negative() {
                        break;
                    }
                    let smooth = n.is_zero() || factor_big(n.magnitude(), cap).is_some();
                    if smooth {
                        push(&n, &db, "simple division", &mut out);
                        break;
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            if a.delta.lt(&b.delta) {
                std::cmp::Ordering::Less
            } else if b.delta.lt(&a.delta) {
                std::cmp::Ordering::Greater
            } else {
                a.penalty.cmp(&b.penalty).then(a.dim.complexity().total_cmp(&b.dim.complexity()))
            }
        });
        out
    }

    /// Dynamic multiplicative snap grid for the cursor: nearest node n/d (n, d k-smooth, d ≤ max_den)
    /// to `u` (in U). Returns (dim, value).
    pub fn snap_cursor(&self, u: f64, max_den: u64) -> (Dim, f64) {
        let u = u.max(0.0);
        let mut best = (Dim::Zero, 0.0f64);
        let mut best_err = u;
        for d in smooth_dens(self.k, max_den) {
            let c = (u * d as f64).round() as i64;
            for off in [0i64, -1, 1, -2, 2, -3, 3] {
                let n = c + off;
                if n <= 0 {
                    continue;
                }
                let v = n as f64 / d as f64;
                let err = (v - u).abs();
                if err < best_err - 1e-12 {
                    if let Some(nd) = factor_small(n as u128, self.k) {
                        best = (nd.div(&Dim::int(d)), v);
                        best_err = err;
                    }
                }
            }
        }
        best
    }

    /// The simplest grid node (smallest k-smooth denominator, then nearest) within `tol` of `u`;
    /// falls back to the nearest node when nothing simple is close enough.
    pub fn snap_simplest(&self, u: f64, max_den: u64, tol: f64) -> (Dim, f64) {
        let u = u.max(0.0);
        for d in smooth_dens(self.k, max_den) {
            let n = (u * d as f64).round() as i64;
            if n <= 0 {
                continue;
            }
            let v = n as f64 / d as f64;
            if (v - u).abs() <= tol
                && let Some(nd) = factor_small(n as u128, self.k)
            {
                return (nd.div(&Dim::int(d)), v);
            }
        }
        self.snap_cursor(u, max_den)
    }
}

/// k-smooth denominators up to `max_den`, ascending.
pub fn smooth_dens(k: u32, max_den: u64) -> Vec<u64> {
    (1..=max_den).filter(|&d| factor_small(d as u128, k).is_some()).collect()
}

/// §6.3 projection: M = ∏ p_i^{max(0, max_x(−e_x,i))} — the least common denominator of a subsystem.
pub fn lcm_projection<'a>(dims: impl Iterator<Item = &'a Dim>) -> Dim {
    let mut m = vec![0i32; 25];
    for d in dims {
        for (i, &e) in d.exps().iter().enumerate() {
            m[i] = m[i].max(-e);
        }
    }
    Dim::norm(m)
}

// ───────────────────────────── §8 local project unit ─────────────────────────────

/// The local project unit 1 U = L_m / (T·P). Metres live only here.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectUnit {
    pub plot_width_m: String,
    pub bays: u32,
    pub subdivisions: u32,
}

impl Default for ProjectUnit {
    fn default() -> Self {
        ProjectUnit { plot_width_m: "84.59".into(), bays: 21, subdivisions: 30 }
    }
}

impl ProjectUnit {
    pub fn width_q(&self) -> Q {
        Q::parse(&self.plot_width_m).unwrap_or(Q::int(1)).abs()
    }
    pub fn total_units(&self) -> u64 {
        self.bays as u64 * self.subdivisions as u64
    }
    /// Exact metres per U.
    pub fn unit_m(&self) -> Q {
        self.width_q().div(&Q::int(self.total_units().max(1) as i64))
    }
    pub fn unit_m_f64(&self) -> f64 {
        self.unit_m().to_f64()
    }
    /// Ψ(e_x) = Φ_k(e_x)·(1 U) in exact metres.
    pub fn to_m(&self, d: &Dim) -> Q {
        d.to_q().mul(&self.unit_m())
    }
    /// Exact metres → exact U.
    pub fn m_to_u(&self, m: &Q) -> Q {
        m.div(&self.unit_m())
    }
    /// Construction output: rounded mm and the discretisation error ε_mm.
    pub fn to_mm(&self, d: &Dim) -> (BigInt, f64) {
        let mm = self.to_m(d).mul(&Q::int(1000));
        let r = mm.round();
        let err = mm.sub(&Q::new(r.clone(), 1)).abs().to_f64();
        (r, err)
    }
    pub fn fmt_mm(&self, d: &Dim) -> String {
        let (r, e) = self.to_mm(d);
        format!("{r} mm (ε {e:.3})")
    }
}

/// Secondary (non-metric) unit ladder (§8): trakt = P U, moduł = 6 U, 1/4, 1/6, 1/7 U.
pub fn default_secondary_units(subdivisions: u32) -> Vec<(String, Dim)> {
    vec![
        ("trakt".into(), Dim::int(subdivisions as u64)),
        ("modul".into(), Dim::int(6)),
        ("jednostka".into(), Dim::one()),
        ("cwierc".into(), Dim::frac(1, 4)),
        ("szosta".into(), Dim::frac(1, 6)),
        ("siodma".into(), Dim::frac(1, 7)),
    ]
}


// ───────────────────────────── surds, slopes, consecutive smooth pairs ─────────────────────────────

/// A length L given exactly by its square L² ∈ D_k. Diagonals and rafters live here: L² = d²·(p²+q²)
/// is a pure group operation, L itself has half-integer exponents (an element of ½·Z^n).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surd {
    pub sq: Dim,
}

impl Surd {
    /// The exact value in D_k when every exponent of L² is even.
    pub fn exact(&self) -> Option<Dim> {
        match &self.sq {
            Dim::Zero => Some(Dim::Zero),
            Dim::V(v) => v.iter().all(|e| e % 2 == 0).then(|| Dim::norm(v.iter().map(|e| e / 2).collect())),
        }
    }
    pub fn to_f64(&self) -> f64 {
        self.sq.to_f64().sqrt()
    }
    pub fn mul(&self, d: &Dim) -> Surd {
        Surd { sq: self.sq.mul(&d.mul(d)) }
    }
    /// Split L = s·√r with r square-free (r ∈ D_k has exponents 0/1).
    pub fn split(&self) -> (Dim, Dim) {
        let v = self.sq.exps();
        if self.sq.is_zero() {
            return (Dim::Zero, Dim::one());
        }
        let s = Dim::norm(v.iter().map(|e| e.div_euclid(2)).collect());
        let r = Dim::norm(v.iter().map(|e| e.rem_euclid(2)).collect());
        (s, r)
    }
    /// "12·√2" or the exact value.
    pub fn fmt(&self) -> String {
        if let Some(e) = self.exact() {
            return e.fmt_frac();
        }
        let (s, r) = self.split();
        if s == Dim::one() { format!("√{}", r.fmt_frac()) } else { format!("{}·√{}", s.fmt_frac(), r.fmt_frac()) }
    }
}

/// Directions q:p (x-leg : y-leg, coprime, both k-smooth) whose hypotenuse norm p²+q² is k-smooth, so a
/// diagonal of leg unit d has the exact length L = d·√(p²+q²). Includes 1:1 (√2), 2:1 (√5), 4:3 (5 —
/// Pythagorean, exact), 24:7 (25, exact) … The axes are not included. Sorted by angle in (0°, 90°).
pub fn smooth_slopes(k: u32, max_leg: u64) -> Vec<(u64, u64)> {
    let mut out = vec![];
    for q in 1..=max_leg {
        for p in 1..=max_leg {
            if num_integer::gcd(p, q) != 1 {
                continue;
            }
            let ok = |v: u64| factor_small(v as u128, k).is_some();
            if ok(p) && ok(q) && ok(p * p + q * q) {
                out.push((q, p));
            }
        }
    }
    out.sort_by(|a, b| (a.1 as f64).atan2(a.0 as f64).total_cmp(&(b.1 as f64).atan2(b.0 as f64)));
    out
}

/// Størmer pairs: n with both n and n−1 k-smooth (finitely many for every k). A stair with n risers has
/// n−1 treads, so riser = H·n⁻¹ and run = going·(n−1) are then both pure group operations.
pub fn stormer(k: u32, lo: u64, hi: u64) -> Vec<u64> {
    (lo.max(2)..=hi).filter(|&n| factor_small(n as u128, k).is_some() && factor_small((n - 1) as u128, k).is_some()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smooth_list(k: u32, bound: u64) -> Vec<u64> {
        (1..=bound).filter(|&v| factor_small(v as u128, k).is_some()).collect()
    }

    #[test]
    fn group_axioms_and_phi() {
        let a = Dim::frac(22, 7);
        assert_eq!(a.fmt_frac(), "22/7");
        assert_eq!(a.exps(), &[1, 0, 0, -1, 1]);
        assert_eq!(a.mul(&Dim::one().div(&a)), Dim::one());
        assert_eq!(Dim::int(630).exps(), &[1, 2, 1, 1]);
    }

    #[test]
    fn sunit_counts_match_paper() {
        let t = SUnitTable::global();
        let five: Vec<_> = t
            .map
            .iter()
            .filter(|((x, y), z)| Dim::int(*x).order() <= 5 && Dim::int(*y).order() <= 5 && z.order() <= 5)
            .collect();
        assert_eq!(five.len(), 17, "17 S-unit solutions for {{2,3,5}}");
        let five_to_seven = t.map.iter().filter(|((x, y), _)| Dim::int(*x).order() <= 5 && Dim::int(*y).order() <= 5).count();
        assert_eq!(five_to_seven, 38, "38 pairs of 5-smooth numbers with 7-smooth sum");
        println!("7-smooth S-unit solutions: {}", t.map.len());
    }

    #[test]
    fn sieve_statistics_match_paper() {
        // §7.1: unordered coprime pairs of 5-smooth numbers with x'+y' <= 100000.
        let s = smooth_list(5, 100_000);
        let mut total = 0;
        let mut le97 = 0;
        let mut prime_sums = 0;
        for (i, &x) in s.iter().enumerate() {
            for &y in &s[i..] {
                if x + y > 100_000 {
                    break;
                }
                if x.gcd(&y) != 1 {
                    continue;
                }
                total += 1;
                let z = x + y;
                if factor_small(z as u128, 97).is_some() {
                    le97 += 1;
                }
                if (2..).take_while(|d| d * d <= z).all(|d| z % d != 0) {
                    prime_sums += 1;
                }
            }
        }
        assert_eq!(total, 2072);
        assert_eq!(le97, 459);
        assert_eq!(prime_sums, 762);
    }

    #[test]
    fn combine_table_sieve_and_early_exit() {
        let mut sp = Space::default(); // k=7, budget 5
        // 1 + 1 = 2 via table
        let r = sp.combine(&Dim::one(), &Dim::one(), false).unwrap();
        assert_eq!(r.method, Method::Table);
        assert_eq!(r.result, Dim::int(2));
        // 630/3 + 630/7 = 210 + 90 = 300 : g = 30, 7 + 3 = 10
        let r = sp.combine(&Dim::int(210), &Dim::int(90), false).unwrap();
        assert_eq!(r.result, Dim::int(300));
        // 8 + 3 = 11  → sieve, upgrade to k=11, penalty 1
        let r = sp.combine(&Dim::int(8), &Dim::int(3), false).unwrap();
        assert_eq!(r.method, Method::Sieve);
        assert_eq!(r.result, Dim::int(11));
        assert_eq!((r.new_k, r.penalty), (11, 1));
        sp.commit(&r);
        assert_eq!(sp.k, 11);
        // 125 + 128 = 253 = 11·23 → needs k=23 → π(23)-π(11)=4 > 4 left? left = 4 → allowed exactly.
        let r = sp.combine(&Dim::int(125), &Dim::int(128), false).unwrap();
        assert_eq!(r.result, Dim::int(253));
        assert_eq!(r.penalty, 4);
        // 1 + 4096 = 4097 = 17·241 → early exit
        let e = sp.combine(&Dim::one(), &Dim::int(4096), false).unwrap_err();
        assert!(e.reason.contains("early-exit"), "{}", e.reason);
        // subtraction metric
        let r = sp.combine(&Dim::int(9), &Dim::int(16), true).unwrap();
        assert_eq!(r.result, Dim::int(7));
        assert_eq!(sp.combine(&Dim::frac(1, 3), &Dim::frac(2, 6), true).unwrap().result, Dim::Zero);
        // fractions: 1/3 + 1/6 = 1/2
        assert_eq!(sp.combine(&Dim::frac(1, 3), &Dim::frac(1, 6), false).unwrap().result, Dim::frac(1, 2));
    }

    #[test]
    fn sieve_agrees_with_bruteforce() {
        let sp = Space { k: 7, max_k: 97, penalty_budget: 30, total_penalty: 0 };
        let s = smooth_list(7, 400);
        for &x in &s {
            for &y in &s {
                for sub in [false, true] {
                    let z = if sub { (x as i64 - y as i64).unsigned_abs() } else { x + y };
                    let got = sp.combine(&Dim::int(x), &Dim::int(y), sub);
                    match (z, factor_small(z as u128, 97)) {
                        (0, _) => assert_eq!(got.unwrap().result, Dim::Zero),
                        (_, Some(d)) => assert_eq!(got.unwrap().result, d, "{x} {sub} {y}"),
                        (_, None) => assert!(got.is_err()),
                    }
                }
            }
        }
    }

    #[test]
    fn project_unit_and_snap() {
        let pu = ProjectUnit::default();
        assert_eq!(pu.unit_m().to_string(), "8459/63000");
        let (mm, _) = pu.to_mm(&Dim::int(630));
        assert_eq!(mm.to_string(), "84590");
        // snap a 900 mm door into U
        let sp = Space::default();
        let a = pu.m_to_u(&Q::parse("0.9").unwrap());
        let best = &sp.snap_value(&a, 64, false)[0];
        assert!(best.delta.to_f64() < 0.02, "{}", best.delta);
        assert!(best.dim.order() <= 7);
        // snap: 294 − 120 = 174 = 2·3·29 leaves D_7 → the nearest y_cand with a 7-smooth difference
        let s = sp.snap_combine(&Dim::int(120), &Dim::int(294), true, 2).unwrap();
        assert!(s.ok.result.order() <= 7 && s.y_cand.order() <= 7);
        // optimal among all grid nodes (den ≤ 12): no closer node gives a 7-smooth difference
        for (c, v) in sp.grid_nodes(294.0 - s.delta + 1e-9, 294.0 + s.delta - 1e-9, 12, 100_000) {
            let frozen = Space { penalty_budget: 0, ..sp.clone() };
            assert!(frozen.combine(&Dim::int(120), &c, true).is_err(), "closer node {v} passes");
        }
        assert_eq!(s.y_cand, Dim::int(288));
        // cursor snap
        let (d, v) = sp.snap_cursor(10.49, 6);
        assert!((v - 10.5).abs() < 1e-9, "{v}");
        assert_eq!(d, Dim::frac(21, 2));
        // LCM projection
        let m = lcm_projection([Dim::frac(1, 6), Dim::frac(5, 4), Dim::frac(2, 7)].iter());
        assert_eq!(m, Dim::int(84));
    }

    #[test]
    fn q_parse_round() {
        assert_eq!(Q::parse("84.59").unwrap().to_string(), "8459/100");
        assert_eq!(Q::parse("22/7").unwrap().to_string(), "22/7");
        assert_eq!(Q::new(5, 2).round().to_string(), "3");
        assert_eq!(Q::new(-5, 2).round().to_string(), "-3");
        assert_eq!(Q::new(7, 3).round().to_string(), "2");
    }

    #[test]
    fn surds_slopes_stormer() {
        let d = Dim::int(10);
        // 4:3 is Pythagorean → exact 5·d
        let l = Surd { sq: d.mul(&d) };
        assert_eq!(l.exact(), Some(Dim::int(10)));
        let l2 = Surd { sq: d.mul(&d).mul(&Dim::int(25)) };
        assert_eq!(l2.exact(), Some(Dim::int(50)));
        let l3 = Surd { sq: d.mul(&d).mul(&Dim::int(2)) };
        assert_eq!(l3.exact(), None);
        assert_eq!(l3.fmt(), "10·√2");
        let sl = smooth_slopes(7, 24);
        for s in [(1, 1), (2, 1), (1, 2), (4, 3), (3, 4), (24, 7), (7, 24), (3, 1), (7, 1)] {
            assert!(sl.contains(&s), "{s:?}");
        }
        assert!(!sl.contains(&(3, 2)), "13 is not 7-smooth");
        assert_eq!(stormer(7, 10, 30), vec![10, 15, 16, 21, 25, 28]);
    }
}
