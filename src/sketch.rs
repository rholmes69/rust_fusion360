//! 2D sketches: points, lines, circles and arcs on a plane, held in place by
//! geometric constraints and driving dimensions, plus the closed profiles
//! (regions) that Extrude and Revolve turn into solids.
//!
//! Point 0 is always the sketch origin (fixed). Values are millimetres; angles degrees.

use crate::expr::{self, Vars};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

pub type V2 = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaneKind {
    /// Front plane (normal +Z)
    XY,
    /// Top / ground plane (normal +Y)
    XZ,
    /// Side plane (normal +X)
    YZ,
}

impl PlaneKind {
    pub const ALL: [PlaneKind; 3] = [PlaneKind::XZ, PlaneKind::XY, PlaneKind::YZ];
    pub fn label(self) -> &'static str {
        match self {
            PlaneKind::XY => "Front (XY)",
            PlaneKind::XZ => "Top (XZ)",
            PlaneKind::YZ => "Side (YZ)",
        }
    }
    /// World axes of the sketch's u, v and normal directions (Y is up in the world).
    pub fn frame(self) -> ([f64; 3], [f64; 3], [f64; 3]) {
        match self {
            PlaneKind::XY => ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]),
            PlaneKind::XZ => ([1., 0., 0.], [0., 0., -1.], [0., 1., 0.]),
            PlaneKind::YZ => ([0., 0., -1.], [0., 1., 0.], [1., 0., 0.]),
        }
    }
    /// Sketch (u, v) at height w above the plane -> world.
    pub fn to_world(self, u: f64, v: f64, w: f64) -> [f64; 3] {
        let (a, b, n) = self.frame();
        [0, 1, 2].map(|i| a[i] * u + b[i] * v + n[i] * w)
    }
    /// World -> (u, v, w)
    pub fn to_local(self, p: [f64; 3]) -> [f64; 3] {
        let (a, b, n) = self.frame();
        let d = |x: [f64; 3]| x[0] * p[0] + x[1] * p[1] + x[2] * p[2];
        [d(a), d(b), d(n)]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SPoint {
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub fixed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Entity {
    Line { a: usize, b: usize, #[serde(default)] construction: bool },
    Circle { c: usize, r: f64, #[serde(default)] construction: bool },
    /// Counter-clockwise from `a` to `b` around `c`.
    Arc { c: usize, a: usize, b: usize, #[serde(default)] construction: bool },
}

impl Entity {
    pub fn points(&self) -> Vec<usize> {
        match *self {
            Entity::Line { a, b, .. } => vec![a, b],
            Entity::Circle { c, .. } => vec![c],
            Entity::Arc { c, a, b, .. } => vec![c, a, b],
        }
    }
    pub fn is_construction(&self) -> bool {
        match *self {
            Entity::Line { construction, .. } | Entity::Circle { construction, .. } | Entity::Arc { construction, .. } => construction,
        }
    }
    pub fn set_construction(&mut self, on: bool) {
        match self {
            Entity::Line { construction, .. } | Entity::Circle { construction, .. } | Entity::Arc { construction, .. } => *construction = on,
        }
    }
}

/// Geometric constraints (no value) and dimensions (a value expression).
/// Indices refer to points (`p`, `a`, `b`) or entities (`line`, `circle`, `e1`, `e2`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Constraint {
    Coincident { a: usize, b: usize },
    Horizontal { line: usize },
    Vertical { line: usize },
    Parallel { e1: usize, e2: usize },
    Perpendicular { e1: usize, e2: usize },
    /// Equal length (lines) or radius (circles / arcs).
    Equal { e1: usize, e2: usize },
    PointOnLine { p: usize, line: usize },
    /// A line touching a circle or arc.
    Tangent { line: usize, circle: usize },
    Distance { a: usize, b: usize, value: String },
    HDistance { a: usize, b: usize, value: String },
    VDistance { a: usize, b: usize, value: String },
    Length { line: usize, value: String },
    Radius { circle: usize, value: String },
    Diameter { circle: usize, value: String },
    /// Angle between two lines, degrees.
    Angle { e1: usize, e2: usize, value: String },
}

impl Constraint {
    pub fn label(&self) -> String {
        match self {
            Constraint::Coincident { .. } => "Coincident".into(),
            Constraint::Horizontal { .. } => "Horizontal".into(),
            Constraint::Vertical { .. } => "Vertical".into(),
            Constraint::Parallel { .. } => "Parallel".into(),
            Constraint::Perpendicular { .. } => "Perpendicular".into(),
            Constraint::Equal { .. } => "Equal".into(),
            Constraint::PointOnLine { .. } => "Point on line".into(),
            Constraint::Tangent { .. } => "Tangent".into(),
            Constraint::Distance { .. } => "Distance".into(),
            Constraint::HDistance { .. } => "Horizontal distance".into(),
            Constraint::VDistance { .. } => "Vertical distance".into(),
            Constraint::Length { .. } => "Length".into(),
            Constraint::Radius { .. } => "Radius".into(),
            Constraint::Diameter { .. } => "Diameter".into(),
            Constraint::Angle { .. } => "Angle".into(),
        }
    }
    pub fn value(&self) -> Option<&String> {
        match self {
            Constraint::Distance { value, .. }
            | Constraint::HDistance { value, .. }
            | Constraint::VDistance { value, .. }
            | Constraint::Length { value, .. }
            | Constraint::Radius { value, .. }
            | Constraint::Diameter { value, .. }
            | Constraint::Angle { value, .. } => Some(value),
            _ => None,
        }
    }
    pub fn value_mut(&mut self) -> Option<&mut String> {
        match self {
            Constraint::Distance { value, .. }
            | Constraint::HDistance { value, .. }
            | Constraint::VDistance { value, .. }
            | Constraint::Length { value, .. }
            | Constraint::Radius { value, .. }
            | Constraint::Diameter { value, .. }
            | Constraint::Angle { value, .. } => Some(value),
            _ => None,
        }
    }
    fn point_refs(&self) -> Vec<usize> {
        match *self {
            Constraint::Coincident { a, b } | Constraint::Distance { a, b, .. } | Constraint::HDistance { a, b, .. } | Constraint::VDistance { a, b, .. } => vec![a, b],
            Constraint::PointOnLine { p, .. } => vec![p],
            _ => vec![],
        }
    }
    fn entity_refs(&self) -> Vec<usize> {
        match *self {
            Constraint::Horizontal { line } | Constraint::Vertical { line } | Constraint::Length { line, .. } => vec![line],
            Constraint::Radius { circle, .. } | Constraint::Diameter { circle, .. } => vec![circle],
            Constraint::Parallel { e1, e2 } | Constraint::Perpendicular { e1, e2 } | Constraint::Equal { e1, e2 } | Constraint::Angle { e1, e2, .. } => vec![e1, e2],
            Constraint::PointOnLine { line, .. } => vec![line],
            Constraint::Tangent { line, circle } => vec![line, circle],
            _ => vec![],
        }
    }
    fn remap(&mut self, pmap: &dyn Fn(usize) -> usize, emap: &dyn Fn(usize) -> usize) {
        match self {
            Constraint::Coincident { a, b } | Constraint::Distance { a, b, .. } | Constraint::HDistance { a, b, .. } | Constraint::VDistance { a, b, .. } => {
                *a = pmap(*a);
                *b = pmap(*b);
            }
            Constraint::PointOnLine { p, line } => {
                *p = pmap(*p);
                *line = emap(*line);
            }
            Constraint::Horizontal { line } | Constraint::Vertical { line } | Constraint::Length { line, .. } => *line = emap(*line),
            Constraint::Radius { circle, .. } | Constraint::Diameter { circle, .. } => *circle = emap(*circle),
            Constraint::Parallel { e1, e2 } | Constraint::Perpendicular { e1, e2 } | Constraint::Equal { e1, e2 } | Constraint::Angle { e1, e2, .. } => {
                *e1 = emap(*e1);
                *e2 = emap(*e2);
            }
            Constraint::Tangent { line, circle } => {
                *line = emap(*line);
                *circle = emap(*circle);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub plane: PlaneKind,
    /// Distance of the plane from the origin along its normal (expression).
    #[serde(default = "zero")]
    pub offset: String,
    pub points: Vec<SPoint>,
    pub entities: Vec<Entity>,
    pub constraints: Vec<Constraint>,
}

fn zero() -> String {
    "0".into()
}

impl Sketch {
    pub fn new(plane: PlaneKind) -> Self {
        Sketch { plane, offset: zero(), points: vec![SPoint { x: 0.0, y: 0.0, fixed: true }], entities: vec![], constraints: vec![] }
    }

    pub fn p(&self, i: usize) -> V2 {
        [self.points[i].x, self.points[i].y]
    }

    pub fn add_point(&mut self, p: V2) -> usize {
        self.points.push(SPoint { x: p[0], y: p[1], fixed: false });
        self.points.len() - 1
    }

    pub fn add_line(&mut self, a: usize, b: usize) -> usize {
        self.entities.push(Entity::Line { a, b, construction: false });
        self.entities.len() - 1
    }

    pub fn add_circle(&mut self, c: usize, r: f64) -> usize {
        self.entities.push(Entity::Circle { c, r, construction: false });
        self.entities.len() - 1
    }

    pub fn add_arc(&mut self, c: usize, a: usize, b: usize) -> usize {
        self.entities.push(Entity::Arc { c, a, b, construction: false });
        self.entities.len() - 1
    }

    /// An axis-aligned rectangle from two corners: 4 lines, 2 horizontal and 2 vertical.
    pub fn add_rect(&mut self, p0: V2, p1: V2) -> [usize; 4] {
        let a = self.add_point(p0);
        let b = self.add_point([p1[0], p0[1]]);
        let c = self.add_point(p1);
        let d = self.add_point([p0[0], p1[1]]);
        let l = [self.add_line(a, b), self.add_line(b, c), self.add_line(c, d), self.add_line(d, a)];
        self.constraints.push(Constraint::Horizontal { line: l[0] });
        self.constraints.push(Constraint::Vertical { line: l[1] });
        self.constraints.push(Constraint::Horizontal { line: l[2] });
        self.constraints.push(Constraint::Vertical { line: l[3] });
        l
    }

    /// Length of a line or radius of a circle / arc.
    pub fn size_of(&self, e: usize) -> f64 {
        match self.entities[e] {
            Entity::Line { a, b, .. } => dist(self.p(a), self.p(b)),
            Entity::Circle { r, .. } => r,
            Entity::Arc { c, a, .. } => dist(self.p(c), self.p(a)),
        }
    }

    /// Removes an entity, the constraints on it and points nothing uses any more.
    pub fn delete_entity(&mut self, e: usize) {
        self.entities.remove(e);
        self.constraints.retain(|c| !c.entity_refs().contains(&e));
        let emap = |i: usize| if i > e { i - 1 } else { i };
        for c in &mut self.constraints {
            c.remap(&|p| p, &emap);
        }
        self.prune_points();
    }

    pub fn delete_constraint(&mut self, i: usize) {
        if i < self.constraints.len() {
            self.constraints.remove(i);
        }
    }

    /// Deletes points (other than the origin) that no entity uses.
    fn prune_points(&mut self) {
        let mut used = vec![false; self.points.len()];
        used[0] = true;
        for e in &self.entities {
            for p in e.points() {
                used[p] = true;
            }
        }
        if used.iter().all(|u| *u) {
            return;
        }
        self.constraints.retain(|c| c.point_refs().iter().all(|&p| used[p]));
        let mut map = vec![usize::MAX; self.points.len()];
        let mut k = 0;
        for (i, u) in used.iter().enumerate() {
            if *u {
                map[i] = k;
                k += 1;
            }
        }
        let mut i = 0;
        self.points.retain(|_| {
            i += 1;
            used[i - 1]
        });
        let pm = |p: usize| map[p];
        for e in &mut self.entities {
            match e {
                Entity::Line { a, b, .. } => {
                    *a = pm(*a);
                    *b = pm(*b);
                }
                Entity::Circle { c, .. } => *c = pm(*c),
                Entity::Arc { c, a, b, .. } => {
                    *c = pm(*c);
                    *a = pm(*a);
                    *b = pm(*b);
                }
            }
        }
        for c in &mut self.constraints {
            c.remap(&pm, &|e| e);
        }
    }

    /// How many degrees of freedom are left (0 = fully constrained). Approximate: it
    /// counts variables minus independent equations from the Jacobian's rank.
    pub fn free_dof(&self, vars: &Vars) -> usize {
        let s = Solver::new(self, vars, None);
        let n = s.x.len();
        if n == 0 {
            return 0;
        }
        let j = s.jacobian(&s.x);
        n.saturating_sub(rank(&j, n))
    }
}

pub fn dist(a: V2, b: V2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

// ---------------------------------------------------------------- solver

/// Unknowns: x and y of every free point, then the radius of every circle.
struct Solver<'a> {
    sk: &'a Sketch,
    /// For each point: index of its x in the variable vector, or None when fixed.
    pvar: Vec<Option<usize>>,
    /// For each entity: index of the circle radius variable.
    rvar: Vec<Option<usize>>,
    x: Vec<f64>,
    values: Vec<Option<f64>>,
    pub errors: Vec<String>,
}

impl<'a> Solver<'a> {
    fn new(sk: &'a Sketch, vars: &Vars, dragged: Option<usize>) -> Self {
        let mut x = vec![];
        let mut pvar = vec![];
        for (i, p) in sk.points.iter().enumerate() {
            if p.fixed || i == 0 || Some(i) == dragged {
                pvar.push(None);
            } else {
                pvar.push(Some(x.len()));
                x.push(p.x);
                x.push(p.y);
            }
        }
        let mut rvar = vec![];
        for e in &sk.entities {
            if let Entity::Circle { r, .. } = e {
                rvar.push(Some(x.len()));
                x.push(*r);
            } else {
                rvar.push(None);
            }
        }
        let mut errors = vec![];
        let values = sk
            .constraints
            .iter()
            .map(|c| {
                c.value().map(|v| match expr::eval(v, vars) {
                    Ok(v) => v,
                    Err(e) => {
                        errors.push(format!("{}: {e}", c.label()));
                        f64::NAN
                    }
                })
            })
            .collect();
        Solver { sk, pvar, rvar, x, values, errors }
    }

    fn pt(&self, x: &[f64], i: usize) -> V2 {
        match self.pvar[i] {
            Some(k) => [x[k], x[k + 1]],
            None => self.sk.p(i),
        }
    }

    fn line(&self, x: &[f64], e: usize) -> Option<(V2, V2)> {
        match self.sk.entities.get(e)? {
            Entity::Line { a, b, .. } => Some((self.pt(x, *a), self.pt(x, *b))),
            _ => None,
        }
    }

    /// Centre and radius of a circle or arc.
    fn round(&self, x: &[f64], e: usize) -> Option<(V2, f64)> {
        match self.sk.entities.get(e)? {
            Entity::Circle { c, r, .. } => Some((self.pt(x, *c), self.rvar[e].map(|k| x[k]).unwrap_or(*r))),
            Entity::Arc { c, a, .. } => {
                let cc = self.pt(x, *c);
                Some((cc, dist(cc, self.pt(x, *a))))
            }
            _ => None,
        }
    }

    fn size(&self, x: &[f64], e: usize) -> Option<f64> {
        if let Some((a, b)) = self.line(x, e) {
            return Some(dist(a, b));
        }
        self.round(x, e).map(|(_, r)| r)
    }

    fn residuals(&self, x: &[f64]) -> Vec<f64> {
        let mut r = vec![];
        let dir = |a: V2, b: V2| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
            [d[0] / l, d[1] / l]
        };
        for (ci, c) in self.sk.constraints.iter().enumerate() {
            let val = self.values[ci].unwrap_or(0.0);
            if val.is_nan() {
                continue;
            }
            match *c {
                Constraint::Coincident { a, b } => {
                    let (p, q) = (self.pt(x, a), self.pt(x, b));
                    r.push(p[0] - q[0]);
                    r.push(p[1] - q[1]);
                }
                Constraint::Horizontal { line } => {
                    if let Some((a, b)) = self.line(x, line) {
                        r.push(a[1] - b[1]);
                    }
                }
                Constraint::Vertical { line } => {
                    if let Some((a, b)) = self.line(x, line) {
                        r.push(a[0] - b[0]);
                    }
                }
                Constraint::Parallel { e1, e2 } | Constraint::Perpendicular { e1, e2 } => {
                    if let (Some((a, b)), Some((c2, d))) = (self.line(x, e1), self.line(x, e2)) {
                        let (u, v) = (dir(a, b), dir(c2, d));
                        let par = matches!(c, Constraint::Parallel { .. });
                        r.push(if par { u[0] * v[1] - u[1] * v[0] } else { u[0] * v[0] + u[1] * v[1] } * 10.0);
                    }
                }
                Constraint::Equal { e1, e2 } => {
                    if let (Some(a), Some(b)) = (self.size(x, e1), self.size(x, e2)) {
                        r.push(a - b);
                    }
                }
                Constraint::PointOnLine { p, line } => {
                    if let Some((a, b)) = self.line(x, line) {
                        let q = self.pt(x, p);
                        let u = dir(a, b);
                        r.push(u[0] * (q[1] - a[1]) - u[1] * (q[0] - a[0]));
                    }
                }
                Constraint::Tangent { line, circle } => {
                    if let (Some((a, b)), Some((cc, rad))) = (self.line(x, line), self.round(x, circle)) {
                        let u = dir(a, b);
                        let d = u[0] * (cc[1] - a[1]) - u[1] * (cc[0] - a[0]);
                        r.push(d.abs() - rad);
                    }
                }
                Constraint::Distance { a, b, .. } => r.push(dist(self.pt(x, a), self.pt(x, b)) - val),
                Constraint::HDistance { a, b, .. } => {
                    let d = self.pt(x, b)[0] - self.pt(x, a)[0];
                    r.push(d.abs() - val.abs());
                }
                Constraint::VDistance { a, b, .. } => {
                    let d = self.pt(x, b)[1] - self.pt(x, a)[1];
                    r.push(d.abs() - val.abs());
                }
                Constraint::Length { line, .. } => {
                    if let Some((a, b)) = self.line(x, line) {
                        r.push(dist(a, b) - val);
                    }
                }
                Constraint::Radius { circle, .. } | Constraint::Diameter { circle, .. } => {
                    if let Some((_, rad)) = self.round(x, circle) {
                        let k = if matches!(c, Constraint::Diameter { .. }) { 2.0 } else { 1.0 };
                        r.push(rad * k - val);
                    }
                }
                Constraint::Angle { e1, e2, .. } => {
                    if let (Some((a, b)), Some((c2, d))) = (self.line(x, e1), self.line(x, e2)) {
                        let (u, v) = (dir(a, b), dir(c2, d));
                        let ang = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs();
                        r.push((ang - val.to_radians()) * 10.0);
                    }
                }
            }
        }
        // arcs keep both ends on the same radius
        for e in &self.sk.entities {
            if let Entity::Arc { c, a, b, .. } = *e {
                let cc = self.pt(x, c);
                r.push(dist(cc, self.pt(x, a)) - dist(cc, self.pt(x, b)));
            }
        }
        r
    }

    fn jacobian(&self, x: &[f64]) -> Vec<Vec<f64>> {
        let r0 = self.residuals(x);
        let n = x.len();
        let mut j = vec![vec![0.0; n]; r0.len()];
        let mut xp = x.to_vec();
        for k in 0..n {
            let h = 1e-7 * x[k].abs().max(1.0);
            xp[k] = x[k] + h;
            let r1 = self.residuals(&xp);
            xp[k] = x[k];
            for (i, row) in j.iter_mut().enumerate() {
                row[k] = (r1[i] - r0[i]) / h;
            }
        }
        j
    }

    /// Damped least squares (Levenberg-Marquardt). Small damping keeps unconstrained
    /// points close to where they were. Returns the final error.
    fn solve(&mut self) -> f64 {
        let n = self.x.len();
        let norm = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
        let mut err = norm(&self.residuals(&self.x));
        if n == 0 {
            return err.sqrt();
        }
        let mut lambda = 1e-3;
        for _ in 0..60 {
            if err < 1e-20 {
                break;
            }
            let r = self.residuals(&self.x);
            let j = self.jacobian(&self.x);
            // normal equations (J^T J + lambda I) dx = -J^T r
            let mut a = vec![vec![0.0; n]; n];
            let mut g = vec![0.0; n];
            for (i, row) in j.iter().enumerate() {
                for p in 0..n {
                    if row[p] == 0.0 {
                        continue;
                    }
                    g[p] -= row[p] * r[i];
                    for q in 0..n {
                        a[p][q] += row[p] * row[q];
                    }
                }
            }
            let mut improved = false;
            for _ in 0..12 {
                let mut m = a.clone();
                for (k, row) in m.iter_mut().enumerate() {
                    row[k] += lambda * (1.0 + a[k][k]);
                }
                let Some(dx) = gauss(m, g.clone()) else { break };
                let xn: Vec<f64> = self.x.iter().zip(&dx).map(|(a, b)| a + b).collect();
                let en = norm(&self.residuals(&xn));
                if en < err {
                    self.x = xn;
                    err = en;
                    lambda = (lambda * 0.3).max(1e-12);
                    improved = true;
                    break;
                }
                lambda *= 10.0;
            }
            if !improved {
                break;
            }
        }
        err.sqrt()
    }

}

fn write_back(sk: &mut Sketch, pvar: &[Option<usize>], rvar: &[Option<usize>], x: &[f64]) {
    for (i, v) in pvar.iter().enumerate() {
        if let Some(k) = *v {
            sk.points[i].x = x[k];
            sk.points[i].y = x[k + 1];
        }
    }
    for (e, v) in rvar.iter().enumerate() {
        if let (Some(k), Entity::Circle { r, .. }) = (*v, &mut sk.entities[e]) {
            *r = x[k].abs();
        }
    }
}

fn gauss(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs()))?;
        if a[p][c].abs() < 1e-14 {
            return None;
        }
        a.swap(c, p);
        b.swap(c, p);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r][k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r][r];
    }
    Some(x)
}

fn rank(j: &[Vec<f64>], n: usize) -> usize {
    let mut m: Vec<Vec<f64>> = j.to_vec();
    let mut rank = 0;
    for c in 0..n {
        let Some(p) = (rank..m.len()).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs())) else { break };
        if m[p][c].abs() < 1e-7 {
            continue;
        }
        m.swap(rank, p);
        for r in 0..m.len() {
            if r != rank {
                let f = m[r][c] / m[rank][c];
                for k in c..n {
                    m[r][k] -= f * m[rank][k];
                }
            }
        }
        rank += 1;
    }
    rank
}

/// The result of solving a sketch.
#[derive(Clone, Debug, PartialEq)]
pub struct SolveReport {
    /// Remaining error (mm); near 0 when every constraint is met.
    pub error: f64,
    /// Constraint values that could not be evaluated.
    pub errors: Vec<String>,
}

impl SolveReport {
    pub fn ok(&self) -> bool {
        self.error < 1e-4 && self.errors.is_empty()
    }
}

/// Moves the sketch's points so its constraints hold. `dragged` is a point held
/// where it is (the user is dragging it).
pub fn solve(sk: &mut Sketch, vars: &Vars, dragged: Option<usize>) -> SolveReport {
    let mut s = Solver::new(sk, vars, dragged);
    let error = s.solve();
    let Solver { pvar, rvar, x, errors, .. } = s;
    write_back(sk, &pvar, &rvar, &x);
    SolveReport { error, errors }
}

// ---------------------------------------------------------------- profiles

/// A closed region: an outer loop (counter-clockwise) and holes (clockwise).
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub outer: Vec<V2>,
    pub holes: Vec<Vec<V2>>,
    /// Nesting depth of the outer loop (0 = not inside any other loop).
    pub depth: usize,
}

impl Profile {
    pub fn area(&self) -> f64 {
        area(&self.outer) + self.holes.iter().map(|h| area(h)).sum::<f64>()
    }
}

pub fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() * 0.5
}

pub fn inside(p: V2, poly: &[V2]) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// Points along an arc from angle a0 counter-clockwise to a1 (inclusive).
pub fn arc_points(c: V2, r: f64, a0: f64, a1: f64) -> Vec<V2> {
    let mut sweep = a1 - a0;
    while sweep <= 1e-9 {
        sweep += TAU;
    }
    let n = ((sweep / (TAU / 72.0)).ceil() as usize).max(2);
    (0..=n).map(|i| {
        let t = a0 + sweep * i as f64 / n as f64;
        [c[0] + r * t.cos(), c[1] + r * t.sin()]
    }).collect()
}

pub const CIRCLE_SEGS: usize = 72;

pub fn circle_points(c: V2, r: f64) -> Vec<V2> {
    (0..CIRCLE_SEGS).map(|i| {
        let t = TAU * i as f64 / CIRCLE_SEGS as f64;
        [c[0] + r * t.cos(), c[1] + r * t.sin()]
    }).collect()
}

/// The polyline of an entity, for drawing (circles are closed: first point repeated).
pub fn entity_polyline(sk: &Sketch, e: &Entity) -> Vec<V2> {
    match *e {
        Entity::Line { a, b, .. } => vec![sk.p(a), sk.p(b)],
        Entity::Circle { c, r, .. } => {
            let mut v = circle_points(sk.p(c), r);
            v.push(v[0]);
            v
        }
        Entity::Arc { c, a, b, .. } => {
            let (cc, pa, pb) = (sk.p(c), sk.p(a), sk.p(b));
            let r = dist(cc, pa);
            let ang = |p: V2| (p[1] - cc[1]).atan2(p[0] - cc[0]);
            arc_points(cc, r, ang(pa), ang(pb))
        }
    }
}

/// Finds the closed regions of a sketch. Lines and arcs form a planar graph (points
/// closer than 1e-6 are joined); every bounded face is a loop. Circles are loops of
/// their own. Each loop becomes a profile together with the loops directly inside it.
pub fn profiles(sk: &Sketch) -> Vec<Profile> {
    let mut loops: Vec<Vec<V2>> = vec![];
    // cluster coincident points
    let n = sk.points.len();
    let mut node = vec![usize::MAX; n];
    let mut nodes: Vec<V2> = vec![];
    for i in 0..n {
        let p = sk.p(i);
        node[i] = match nodes.iter().position(|q| dist(*q, p) < 1e-6) {
            Some(k) => k,
            None => {
                nodes.push(p);
                nodes.len() - 1
            }
        };
    }
    // edges: (from node, to node, polyline from -> to)
    let mut edges: Vec<(usize, usize, Vec<V2>)> = vec![];
    for e in &sk.entities {
        if e.is_construction() {
            continue;
        }
        match *e {
            Entity::Line { a, b, .. } => {
                if node[a] != node[b] {
                    edges.push((node[a], node[b], vec![sk.p(a), sk.p(b)]));
                }
            }
            Entity::Arc { a, b, .. } => {
                let pl = entity_polyline(sk, e);
                if node[a] != node[b] {
                    edges.push((node[a], node[b], pl));
                } else {
                    let mut pl = pl;
                    pl.pop();
                    loops.push(pl);
                }
            }
            Entity::Circle { c, r, .. } => {
                if r > 1e-9 {
                    loops.push(circle_points(sk.p(c), r));
                }
            }
        }
    }
    // drop dangling edges (an end that touches nothing else) until none are left
    loop {
        let mut deg = vec![0; nodes.len()];
        for (a, b, _) in &edges {
            deg[*a] += 1;
            deg[*b] += 1;
        }
        let before = edges.len();
        edges.retain(|(a, b, _)| deg[*a] > 1 && deg[*b] > 1);
        if edges.len() == before {
            break;
        }
    }
    // half-edges: 2k = forward, 2k+1 = backward
    let he_from = |h: usize| if h % 2 == 0 { edges[h / 2].0 } else { edges[h / 2].1 };
    let he_poly = |h: usize| -> Vec<V2> {
        let mut p = edges[h / 2].2.clone();
        if h % 2 == 1 {
            p.reverse();
        }
        p
    };
    let mut out_of: Vec<Vec<(f64, usize)>> = vec![vec![]; nodes.len()];
    for h in 0..edges.len() * 2 {
        let p = he_poly(h);
        let (a, b) = (p[0], p[1]);
        out_of[he_from(h)].push(((b[1] - a[1]).atan2(b[0] - a[0]), h));
    }
    for v in &mut out_of {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let mut used = vec![false; edges.len() * 2];
    for start in 0..edges.len() * 2 {
        if used[start] {
            continue;
        }
        let mut poly: Vec<V2> = vec![];
        let mut h = start;
        let mut guard = 0;
        while !used[h] && guard < 100_000 {
            guard += 1;
            used[h] = true;
            let mut p = he_poly(h);
            p.pop();
            poly.extend(p);
            // next: around the end vertex, the half-edge just clockwise of the twin
            let twin = h ^ 1;
            let v = he_from(twin);
            let list = &out_of[v];
            let k = list.iter().position(|x| x.1 == twin).unwrap();
            h = list[(k + list.len() - 1) % list.len()].1;
        }
        if h == start && poly.len() >= 3 && area(&poly) > 1e-9 {
            loops.push(poly);
        }
    }
    // orient every loop counter-clockwise
    for l in &mut loops {
        if area(l) < 0.0 {
            l.reverse();
        }
    }
    // nesting: the smallest loop containing each loop is its parent
    let k = loops.len();
    let areas: Vec<f64> = loops.iter().map(|l| area(l)).collect();
    let contains = |a: usize, b: usize| a != b && areas[a] > areas[b] && loops[b].iter().all(|p| inside(*p, &loops[a]) || loops[a].iter().any(|q| dist(*q, *p) < 1e-6)) && inside(centroid(&loops[b]), &loops[a]);
    let parent: Vec<Option<usize>> = (0..k).map(|b| (0..k).filter(|&a| contains(a, b)).min_by(|&x, &y| areas[x].total_cmp(&areas[y]))).collect();
    let depth = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = parent[i] {
            d += 1;
            i = p;
            if d > k {
                break;
            }
        }
        d
    };
    let mut out: Vec<Profile> = (0..k)
        .map(|i| Profile {
            outer: loops[i].clone(),
            holes: (0..k).filter(|&j| parent[j] == Some(i)).map(|j| loops[j].iter().rev().copied().collect()).collect(),
            depth: depth(i),
        })
        .collect();
    out.sort_by(|a, b| b.area().abs().total_cmp(&a.area().abs()));
    out
}

pub fn centroid(p: &[V2]) -> V2 {
    let a = area(p);
    if a.abs() < 1e-12 {
        let n = p.len() as f64;
        return [p.iter().map(|q| q[0]).sum::<f64>() / n, p.iter().map(|q| q[1]).sum::<f64>() / n];
    }
    let n = p.len();
    let (mut cx, mut cy) = (0.0, 0.0);
    for i in 0..n {
        let (a0, b0) = (p[i], p[(i + 1) % n]);
        let c = a0[0] * b0[1] - b0[0] * a0[1];
        cx += (a0[0] + b0[0]) * c;
        cy += (a0[1] + b0[1]) * c;
    }
    [cx / (6.0 * a), cy / (6.0 * a)]
}

/// Default profiles for Extrude: the regions at even nesting depth, so a circle
/// inside a rectangle makes a plate with a hole.
pub fn default_profiles(profs: &[Profile]) -> Vec<usize> {
    (0..profs.len()).filter(|&i| profs[i].depth % 2 == 0).collect()
}

/// The same choice from the profiles' nesting depths alone.
pub fn default_profiles_from_depths(depths: &[usize]) -> Vec<usize> {
    (0..depths.len()).filter(|&i| depths[i] % 2 == 0).collect()
}

/// Angle helper for UI code: direction from a to b in degrees.
#[allow(dead_code)]
pub fn angle_deg(a: V2, b: V2) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0]) * 180.0 / PI
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_sketch(w: f64, h: f64) -> (Sketch, [usize; 4]) {
        let mut s = Sketch::new(PlaneKind::XZ);
        let l = s.add_rect([0.0, 0.0], [w, h]);
        (s, l)
    }

    #[test]
    fn plane_frames_are_right_handed() {
        for k in PlaneKind::ALL {
            let (u, v, n) = k.frame();
            let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            assert_eq!(c, n, "{k:?}");
            let w = k.to_world(1.0, 2.0, 3.0);
            assert_eq!(k.to_local(w), [1.0, 2.0, 3.0]);
        }
    }

    #[test]
    fn dimensions_drive_a_rectangle() {
        let (mut s, l) = rect_sketch(10.0, 5.0);
        // the first corner sits on the origin
        s.constraints.push(Constraint::Coincident { a: 0, b: 1 });
        s.constraints.push(Constraint::Length { line: l[0], value: "w".into() });
        s.constraints.push(Constraint::Length { line: l[1], value: "w / 2 + 1".into() });
        let mut vars = Vars::new();
        vars.insert("w".into(), 40.0);
        let rep = solve(&mut s, &vars, None);
        assert!(rep.ok(), "{rep:?}");
        assert!((s.size_of(l[0]) - 40.0).abs() < 1e-6);
        assert!((s.size_of(l[1]) - 21.0).abs() < 1e-6);
        assert!((s.points[1].x).abs() < 1e-6 && (s.points[1].y).abs() < 1e-6);
        // still a rectangle
        assert!((s.p(2)[1] - s.p(1)[1]).abs() < 1e-6);
        assert!((s.p(3)[0] - s.p(2)[0]).abs() < 1e-6);
        assert_eq!(s.free_dof(&vars), 0, "fully constrained");
    }

    #[test]
    fn under_constrained_counts_free_dof() {
        let (s, _) = rect_sketch(10.0, 5.0);
        // 4 points (8 vars) - 4 constraints = 4 free (position and size)
        assert_eq!(s.free_dof(&Vars::new()), 4);
    }

    #[test]
    fn circle_constraints_and_tangent() {
        let mut s = Sketch::new(PlaneKind::XY);
        let c = s.add_point([5.0, 5.0]);
        let ci = s.add_circle(c, 3.0);
        s.constraints.push(Constraint::Diameter { circle: ci, value: "12".into() });
        let a = s.add_point([-20.0, 0.0]);
        let b = s.add_point([20.0, 0.0]);
        let li = s.add_line(a, b);
        s.constraints.push(Constraint::Horizontal { line: li });
        s.constraints.push(Constraint::Tangent { line: li, circle: ci });
        let rep = solve(&mut s, &Vars::new(), None);
        assert!(rep.ok(), "{rep:?}");
        assert!((s.size_of(ci) - 6.0).abs() < 1e-6);
        assert!(((s.p(c)[1] - s.p(a)[1]).abs() - 6.0).abs() < 1e-6);
    }

    #[test]
    fn angle_parallel_and_perpendicular() {
        let mut s = Sketch::new(PlaneKind::XY);
        let p: Vec<usize> = [[0.0, 0.0], [10.0, 1.0], [0.0, 5.0], [10.0, 7.0], [3.0, 0.0], [4.0, 9.0]].iter().map(|q| s.add_point(*q)).collect();
        let l1 = s.add_line(p[0], p[1]);
        let l2 = s.add_line(p[2], p[3]);
        let l3 = s.add_line(p[4], p[5]);
        s.constraints.push(Constraint::Angle { e1: l1, e2: l2, value: "0".into() });
        s.constraints.push(Constraint::Horizontal { line: l1 });
        s.constraints.push(Constraint::Perpendicular { e1: l1, e2: l3 });
        let rep = solve(&mut s, &Vars::new(), None);
        assert!(rep.ok(), "{rep:?}");
        assert!((s.p(p[3])[1] - s.p(p[2])[1]).abs() < 1e-6);
        assert!((s.p(p[5])[0] - s.p(p[4])[0]).abs() < 1e-6);
    }

    #[test]
    fn bad_dimension_is_reported() {
        let (mut s, l) = rect_sketch(10.0, 5.0);
        s.constraints.push(Constraint::Length { line: l[0], value: "nope + 1".into() });
        let rep = solve(&mut s, &Vars::new(), None);
        assert!(!rep.ok());
        assert!(rep.errors[0].contains("nope"));
    }

    #[test]
    fn dragging_keeps_the_dragged_point() {
        let (mut s, _) = rect_sketch(10.0, 5.0);
        s.points[3].x = 20.0;
        s.points[3].y = 8.0;
        solve(&mut s, &Vars::new(), Some(3));
        assert_eq!(s.p(3), [20.0, 8.0]);
        assert!((s.p(2)[0] - 20.0).abs() < 1e-6, "the vertical neighbour follows");
    }

    #[test]
    fn rectangle_with_circle_is_a_plate_with_a_hole() {
        let (mut s, _) = rect_sketch(40.0, 20.0);
        let c = s.add_point([20.0, 10.0]);
        s.add_circle(c, 4.0);
        let pr = profiles(&s);
        assert_eq!(pr.len(), 2);
        assert_eq!(pr[0].holes.len(), 1);
        assert_eq!(pr[0].depth, 0);
        assert_eq!(pr[1].depth, 1);
        let expect = 800.0 - std::f64::consts::PI * 16.0;
        assert!((pr[0].area() - expect).abs() < 1.0, "{}", pr[0].area());
        assert_eq!(default_profiles(&pr), vec![0]);
    }

    #[test]
    fn a_line_splits_a_rectangle_into_two_regions() {
        let (mut s, _) = rect_sketch(40.0, 20.0);
        // split at x = 10 using the existing corner points' edges: new points on top/bottom
        let a = s.add_point([10.0, 0.0]);
        let b = s.add_point([10.0, 20.0]);
        // rebuild the outline through the split points
        s.entities.clear();
        s.constraints.clear();
        let (p1, p2, p3, p4) = (1, 2, 3, 4);
        for (x, y) in [(p1, a), (a, p2), (p2, p3), (p3, b), (b, p4), (p4, p1), (a, b)] {
            s.add_line(x, y);
        }
        let pr = profiles(&s);
        assert_eq!(pr.len(), 2, "{pr:?}");
        let mut areas: Vec<f64> = pr.iter().map(|p| p.area()).collect();
        areas.sort_by(|a, b| a.total_cmp(b));
        assert!((areas[0] - 200.0).abs() < 1e-6 && (areas[1] - 600.0).abs() < 1e-6, "{areas:?}");
    }

    #[test]
    fn open_chains_and_construction_lines_make_no_profile() {
        let mut s = Sketch::new(PlaneKind::XY);
        let a = s.add_point([0.0, 0.0]);
        let b = s.add_point([5.0, 0.0]);
        let c = s.add_point([5.0, 5.0]);
        s.add_line(a, b);
        s.add_line(b, c);
        assert!(profiles(&s).is_empty());
        let l = s.add_line(c, a);
        assert_eq!(profiles(&s).len(), 1);
        s.entities[l].set_construction(true);
        assert!(profiles(&s).is_empty());
    }

    #[test]
    fn slot_from_arcs_and_lines() {
        // a stadium: two lines and two half-circle arcs
        let mut s = Sketch::new(PlaneKind::XY);
        let c1 = s.add_point([0.0, 0.0]);
        let c2 = s.add_point([20.0, 0.0]);
        let p = [[0.0, -5.0], [20.0, -5.0], [20.0, 5.0], [0.0, 5.0]].map(|q| s.add_point(q));
        s.add_line(p[0], p[1]);
        s.add_arc(c2, p[1], p[2]);
        s.add_line(p[2], p[3]);
        s.add_arc(c1, p[3], p[0]);
        let pr = profiles(&s);
        assert_eq!(pr.len(), 1);
        let expect = 200.0 + std::f64::consts::PI * 25.0;
        assert!((pr[0].area() - expect).abs() < 0.5, "{}", pr[0].area());
    }

    #[test]
    fn deleting_an_entity_cleans_up() {
        let (mut s, l) = rect_sketch(10.0, 5.0);
        s.constraints.push(Constraint::Length { line: l[3], value: "5".into() });
        s.delete_entity(l[0]);
        assert_eq!(s.entities.len(), 3);
        assert_eq!(s.points.len(), 5, "all corners still used");
        assert!(s.constraints.iter().all(|c| c.entity_refs().iter().all(|&e| e < 3)));
        assert!(matches!(s.constraints.last(), Some(Constraint::Length { line: 2, .. })));
        s.delete_entity(0);
        s.delete_entity(0);
        assert_eq!(s.points.len(), 3, "origin plus the last line's ends");
        // the last line ran from the 4th corner back to the 1st
        assert!(matches!(s.entities[0], Entity::Line { a: 2, b: 1, .. }), "{:?}", s.entities[0]);
    }
}
