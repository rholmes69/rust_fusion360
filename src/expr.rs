//! Expressions for feature values and user parameters: numbers, parameter names,
//! `+ - * / ^`, parentheses, functions and optional unit suffixes.
//!
//! Lengths are millimetres and angles are degrees, so `10 mm`, `1 cm`, `0.5 in` and
//! `45 deg` all work. Example: `link_len / 2 + 3 mm`.

use std::collections::HashMap;

/// Parameter name -> value, used while evaluating.
pub type Vars = HashMap<String, f64>;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(char),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || ch == '.' {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            // exponent: 1e3, 2.5e-2
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') && i + 1 < c.len() && (c[i + 1].is_ascii_digit() || ((c[i + 1] == '-' || c[i + 1] == '+') && i + 2 < c.len() && c[i + 2].is_ascii_digit())) {
                i += 2;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = c[st..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("bad number '{t}'"))?));
        } else if ch.is_alphabetic() || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(c[st..i].iter().collect()));
        } else if "+-*/^(),".contains(ch) {
            out.push(Tok::Op(ch));
            i += 1;
        } else {
            return Err(format!("unexpected '{ch}'"));
        }
    }
    Ok(out)
}

/// Unit factor for a suffix, or None when the name is not a unit.
fn unit(name: &str) -> Option<f64> {
    Some(match name {
        "mm" => 1.0,
        "cm" => 10.0,
        "m" => 1000.0,
        "in" => 25.4,
        "deg" => 1.0,
        "rad" => 180.0 / std::f64::consts::PI,
        _ => return None,
    })
}

struct Parser<'a> {
    t: Vec<Tok>,
    i: usize,
    vars: &'a Vars,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Tok::Op(op)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                v += self.term()?;
            } else if self.eat('-') {
                v -= self.term()?;
            } else {
                return Ok(v);
            }
        }
    }
    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v *= self.unary()?;
            } else if self.eat('/') {
                let d = self.unary()?;
                if d == 0.0 {
                    return Err("division by zero".into());
                }
                v /= d;
            } else {
                return Ok(v);
            }
        }
    }
    fn unary(&mut self) -> Result<f64, String> {
        if self.eat('-') {
            return Ok(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }
    fn power(&mut self) -> Result<f64, String> {
        let b = self.atom()?;
        if self.eat('^') {
            let e = self.unary()?;
            return Ok(b.powf(e));
        }
        Ok(b)
    }
    fn atom(&mut self) -> Result<f64, String> {
        let v = match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => {
                self.i += 1;
                n
            }
            Some(Tok::Op('(')) => {
                self.i += 1;
                let v = self.expr()?;
                if !self.eat(')') {
                    return Err("missing ')'".into());
                }
                v
            }
            Some(Tok::Ident(name)) => {
                self.i += 1;
                if self.eat('(') {
                    let mut args = vec![];
                    if !self.eat(')') {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(')') {
                                break;
                            }
                            if !self.eat(',') {
                                return Err(format!("expected ',' or ')' in {name}()"));
                            }
                        }
                    }
                    call(&name, &args)?
                } else if let Some(v) = self.vars.get(&name) {
                    *v
                } else if name == "pi" {
                    std::f64::consts::PI
                } else {
                    return Err(format!("unknown parameter '{name}'"));
                }
            }
            Some(t) => return Err(format!("unexpected {t:?}")),
            None => return Err("expression ends too early".into()),
        };
        // a unit suffix right after a value: 10 mm, 2.5 cm, (a+b) in
        if let Some(Tok::Ident(u)) = self.peek() {
            if let Some(f) = unit(u) {
                if !self.vars.contains_key(u.as_str()) {
                    self.i += 1;
                    return Ok(v * f);
                }
            }
        }
        Ok(v)
    }
}

fn call(name: &str, a: &[f64]) -> Result<f64, String> {
    let need = |n: usize| if a.len() == n { Ok(()) } else { Err(format!("{name}() takes {n} value(s)")) };
    let r = |d: f64| d.to_radians();
    Ok(match name {
        "sin" => (need(1)?, r(a[0]).sin()).1,
        "cos" => (need(1)?, r(a[0]).cos()).1,
        "tan" => (need(1)?, r(a[0]).tan()).1,
        "asin" => (need(1)?, a[0].asin().to_degrees()).1,
        "acos" => (need(1)?, a[0].acos().to_degrees()).1,
        "atan" => (need(1)?, a[0].atan().to_degrees()).1,
        "sqrt" => (need(1)?, a[0].sqrt()).1,
        "abs" => (need(1)?, a[0].abs()).1,
        "round" => (need(1)?, a[0].round()).1,
        "floor" => (need(1)?, a[0].floor()).1,
        "ceil" => (need(1)?, a[0].ceil()).1,
        "min" if !a.is_empty() => a.iter().copied().fold(f64::INFINITY, f64::min),
        "max" if !a.is_empty() => a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        _ => return Err(format!("unknown function {name}()")),
    })
}

/// Evaluates an expression with the given parameters.
pub fn eval(src: &str, vars: &Vars) -> Result<f64, String> {
    let t = tokenize(src)?;
    if t.is_empty() {
        return Err("empty value".into());
    }
    let mut p = Parser { t, i: 0, vars };
    let v = p.expr()?;
    if p.i != p.t.len() {
        return Err(format!("unexpected {:?} in '{src}'", p.t[p.i]));
    }
    if !v.is_finite() {
        return Err(format!("'{src}' is not a finite number"));
    }
    Ok(v)
}

/// A valid parameter name: letter or `_` first, then letters, digits, `_`; not a unit or function.
pub fn valid_name(n: &str) -> bool {
    let mut c = n.chars();
    matches!(c.next(), Some(f) if f.is_alphabetic() || f == '_')
        && c.all(|ch| ch.is_alphanumeric() || ch == '_')
        && unit(n).is_none()
        && n != "pi"
}

/// Formats a number for an expression field: no trailing zeros.
pub fn fmt(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_and_precedence() {
        let v = Vars::new();
        assert_eq!(eval("1 + 2 * 3", &v).unwrap(), 7.0);
        assert_eq!(eval("(1 + 2) * 3", &v).unwrap(), 9.0);
        assert_eq!(eval("-2 ^ 2", &v).unwrap(), -4.0);
        assert_eq!(eval("2 ^ 3 ^ 2", &v).unwrap(), 512.0);
        assert_eq!(eval("1e2 / 4", &v).unwrap(), 25.0);
        assert!((eval("sin(30)", &v).unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(eval("max(1, 7, 3)", &v).unwrap(), 7.0);
    }

    #[test]
    fn parameters_and_units() {
        let mut v = Vars::new();
        v.insert("len".into(), 40.0);
        assert_eq!(eval("len / 2 + 3 mm", &v).unwrap(), 23.0);
        assert_eq!(eval("2 cm", &v).unwrap(), 20.0);
        assert!((eval("1 in", &v).unwrap() - 25.4).abs() < 1e-12);
        assert_eq!(eval("(len) mm", &v).unwrap(), 40.0);
        assert!(eval("width", &v).unwrap_err().contains("width"));
    }

    #[test]
    fn errors_are_reported() {
        let v = Vars::new();
        assert!(eval("", &v).is_err());
        assert!(eval("1 +", &v).is_err());
        assert!(eval("(1", &v).is_err());
        assert!(eval("1 / 0", &v).is_err());
        assert!(eval("3 $", &v).is_err());
        assert!(eval("1 2", &v).is_err());
    }

    #[test]
    fn names_and_format() {
        assert!(valid_name("link_len") && valid_name("_a1"));
        assert!(!valid_name("1a") && !valid_name("mm") && !valid_name("a-b") && !valid_name(""));
        assert_eq!(fmt(2.5), "2.5");
        assert_eq!(fmt(3.0), "3");
        assert_eq!(fmt(-0.00001), "0");
    }
}
