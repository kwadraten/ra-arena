//! Whitelisted expression tree used by UnitConfig workbooks. Parse once per
//! revision. An unavailable observation propagates only along evaluated arms.
use super::*;
use anyhow::{bail, ensure};
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Value {
    Integer(i64),
    Number(f64),
    Text(String),
}
use Value::*;
impl Value {
    pub fn numeric(&self) -> Option<f64> {
        match self {
            Integer(n) => Some(*n as f64),
            Number(n) => Some(*n),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Text(s) => Some(s),
            _ => None,
        }
    }
    fn truth(&self) -> bool {
        match self {
            Integer(n) => *n != 0,
            Number(n) => *n != 0.,
            Text(s) => !s.is_empty(),
        }
    }
    fn flag(f: bool) -> Self {
        Integer(i64::from(f))
    }
    fn compare(&self, rhs: &Self) -> Option<Ordering> {
        // An integer just above 2^53 can round *to* its floating neighbour.
        fn int_float(a: i64, b: f64) -> Option<Ordering> {
            if b >= -(i64::MIN as f64) {
                return Some(Ordering::Less);
            }
            if b < i64::MIN as f64 {
                return Some(Ordering::Greater);
            }
            match a.cmp(&(b as i64)) {
                Ordering::Equal => 0f64.partial_cmp(&b.fract()),
                order if !b.is_nan() => Some(order),
                _ => None,
            }
        }
        match (self, rhs) {
            (Integer(a), Integer(b)) => Some(a.cmp(b)),
            (Integer(a), Number(b)) => int_float(*a, *b),
            (Number(a), Integer(b)) => int_float(*b, *a).map(Ordering::reverse),
            (Number(a), Number(b)) => a.partial_cmp(b),
            (Text(a), Text(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
    // UnitFacts totals are integer sums. Cash projections and elapsed time
    // remain floats even on frames where their fractional part is zero.
    pub(super) fn fact(name: &str, n: f64) -> Self {
        match name {
            "EatenFieldsValue" | "OwnAndAlliedArmyValue" | "EnemyArmyValue"
            | "OwnAndAlliedLandArmyValue" | "EnemyLandArmyValue" | "EnemyAirValue"
            | "EnemyNonDesoInfantryValue" | "EnemyMobileAirValue" | "EnemyMobileAirKirovValue"
            | "OwnTankValue" | "NearestEnemyAntiAirValue" | "EnemyHasInfantryKillers"
            | "NoEnemyLandConnection" | "ConnectedSeaHasAlliedEnemy" => Self::integral(n),
            _ => Number(n),
        }
    }
    fn integral(n: f64) -> Self {
        if n >= i64::MIN as f64 && n < -(i64::MIN as f64) && n.fract() == 0. {
            Integer(n as i64)
        } else {
            Number(n)
        }
    }
}
#[derive(Clone, Debug)]
pub(super) enum Expr {
    Literal(Value),
    Name(String),
    Function(String, Vec<Expr>),
    Sign(char, Box<Expr>),
    Binary(char, Box<Expr>, Box<Expr>),
    Check(Box<Expr>, Vec<(String, Expr)>),
}
pub(super) trait Inputs {
    fn variable(&self, name: &str) -> Option<f64>;
    fn read(&self, name: &str) -> Option<Value> {
        self.variable(name).map(Number)
    }
    fn invoke(&self, _name: &str, _params: &[Value]) -> Option<f64> {
        None
    }
}
impl Expr {
    pub fn compile(source: &str) -> Result<Self> {
        let mut parser = Reader {
            text: source.trim(),
            nodes: 1, // ast.Expression
            depth: 0,
        };
        let tree = parser.parse(0)?;
        ensure!(parser.text.trim().is_empty(), "invalid suffix in {source}");
        Ok(tree)
    }
    pub fn evaluate(&self, ctx: &impl Inputs) -> Option<f64> {
        self.run(ctx)?.numeric().filter(|x| x.is_finite())
    }
    fn run(&self, ctx: &impl Inputs) -> Option<Value> {
        Some(match self {
            Self::Literal(a) => a.clone(),
            Self::Name(n) => ctx.read(n)?,
            Self::Sign(kind, x) => {
                let v = x.run(ctx)?;
                match kind {
                    '!' => Value::flag(!v.truth()),
                    '-' => match v {
                        Integer(n) => n.checked_neg().map_or_else(|| Number(-(n as f64)), Integer),
                        _ => Number(-v.numeric()?),
                    },
                    _ => { v.numeric()?; v }
                }
            }
            Self::Binary(kind, a, b) => {
                let x = a.run(ctx)?;
                match kind {
                    '&' => Value::flag(x.truth() && b.run(ctx)?.truth()),
                    '|' => Value::flag(x.truth() || b.run(ctx)?.truth()),
                    _ => {
                        let y = b.run(ctx)?;
                        if let (Integer(l), Integer(r)) = (&x, &y) {
                            let exact = match kind {
                                '+' => l.checked_add(*r),
                                '-' => l.checked_sub(*r),
                                '*' => l.checked_mul(*r),
                                _ => None,
                            };
                            if let Some(n) = exact {
                                return Some(Integer(n));
                            }
                        }
                        let (x, y) = (x.numeric()?, y.numeric()?);
                        Number(match kind {
                            '+' => x + y,
                            '-' => x - y,
                            '*' => x * y,
                            '/' if y != 0. => x / y,
                            _ => return None,
                        })
                    }
                }
            }
            Self::Check(a, rows) => {
                let mut prev = a.run(ctx)?;
                for (op, v) in rows {
                    let rhs = v.run(ctx)?;
                    let cmp = prev.compare(&rhs);
                    let yes = match op.as_str() {
                        "==" => cmp == Some(Ordering::Equal),
                        "!=" => cmp != Some(Ordering::Equal),
                        "<" => cmp?.is_lt(),
                        ">" => cmp?.is_gt(),
                        "<=" => cmp?.is_le(),
                        ">=" => cmp?.is_ge(),
                        _ => return None,
                    };
                    if !yes {
                        return Some(Value::flag(false));
                    }
                    prev = rhs;
                }
                Value::flag(true)
            }
            Self::Function(name, xs) => {
                let args = xs.iter().map(|x| x.run(ctx)).collect::<Option<Vec<_>>>()?;
                match (name.as_str(), args.as_slice()) {
                    ("floor" | "ceil", [Integer(n)]) => Integer(*n),
                    ("floor", [Number(x)]) if x.is_finite() => Value::integral(x.floor()),
                    ("ceil", [Number(x)]) if x.is_finite() => Value::integral(x.ceil()),
                    ("min" | "max", args) if args.len() >= 2 => {
                        // Python keeps the first item on ties, including signed zero.
                        let order = if name == "min" { Ordering::Less } else { Ordering::Greater };
                        let mut best = &args[0];
                        for next in &args[1..] {
                            if next.compare(best)? == order {
                                best = next;
                            }
                        }
                        best.clone()
                    }
                    ("min" | "max" | "floor" | "ceil", _) => return None,
                    _ => {
                        let n = ctx.invoke(name, &args)?;
                        match name.as_str() {
                            "EnemyCount" | "OwnCount" | "EnemyPlayers" | "EnemyNearBuildings"
                            | "EnemyHasAny" | "EnemyBuildingsWithinLand" | "EnemyArmyNearMain"
                            | "NearbyVulnerableInfantryHouse" => Value::integral(n),
                            _ => Number(n),
                        }
                    }
                }
            }
        })
    }
}
struct Reader<'a> {
    text: &'a str,
    nodes: usize,
    depth: usize,
}
fn letter(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}
fn part(c: char) -> bool {
    letter(c) || c.is_ascii_digit()
}
impl Reader<'_> {
    fn trim(&mut self) {
        self.text = self.text.trim_start();
    }
    fn starts(&self, s: &str) -> bool {
        self.text
            .strip_prefix(s)
            .is_some_and(|tail| !s.starts_with(letter) || !tail.starts_with(part))
    }
    fn take(&mut self, s: &str) -> bool {
        self.trim();
        if !self.starts(s) {
            return false;
        }
        self.text = &self.text[s.len()..];
        true
    }
    // Count the same nodes as ast.walk, including operators and Name.Load.
    fn add(&mut self, n: usize) -> Result<()> {
        self.nodes += n;
        ensure!(self.nodes <= 150, "expression too large");
        Ok(())
    }
    fn enter(&mut self) -> Result<()> {
        self.depth += 1;
        ensure!(self.depth <= 200, "expression too deeply nested");
        Ok(())
    }
    fn parse(&mut self, min: u8) -> Result<Expr> {
        self.trim();
        let mut left = if min <= 3 && self.take("not") {
            self.add(2)?;
            Expr::Sign('!', Box::new(self.parse(3)?))
        } else if self.take("-") {
            self.add(2)?;
            Expr::Sign('-', Box::new(self.parse(7)?))
        } else if self.take("+") {
            self.add(2)?;
            Expr::Sign('+', Box::new(self.parse(7)?))
        } else {
            self.value()?
        };
        // Parentheses start another parse, so (a < b) < c is not a chain.
        let mut prior = None;
        loop {
            self.trim();
            let Some((op, prec, kind)) = [
                ("or", 1, '|'),
                ("and", 2, '&'),
                ("==", 4, '?'),
                ("!=", 4, '?'),
                ("<=", 4, '?'),
                (">=", 4, '?'),
                ("<", 4, '?'),
                (">", 4, '?'),
                ("+", 5, '+'),
                ("-", 5, '-'),
                ("*", 6, '*'),
                ("/", 6, '/'),
            ]
            .into_iter()
            .find(|(op, n, _)| *n >= min && self.starts(op)) else {
                break;
            };
            self.text = &self.text[op.len()..];
            let continued = prior == Some(kind);
            self.add(match kind {
                '?' if continued => 1,
                '&' | '|' if continued => 0,
                _ => 2,
            })?;
            prior = Some(kind);
            let rhs = self.parse(prec + 1)?;
            if kind == '?' {
                if continued {
                    let Expr::Check(_, ref mut rows) = left else { unreachable!() };
                    rows.push((op.into(), rhs));
                } else {
                    left = Expr::Check(Box::new(left), vec![(op.into(), rhs)]);
                }
            } else {
                left = Expr::Binary(kind, Box::new(left), Box::new(rhs));
            }
        }
        Ok(left)
    }
    fn value(&mut self) -> Result<Expr> {
        self.trim();
        let Some(first) = self.text.chars().next() else {
            bail!("expression incomplete")
        };
        if self.take("(") {
            self.enter()?;
            let expr = self.parse(0)?;
            self.depth -= 1;
            ensure!(self.take(")"), "unclosed expression");
            return Ok(expr);
        }
        if matches!(first, '\'' | '"') {
            self.add(1)?;
            let mut t = String::new();
            let mut escape = false;
            for (i, c) in self.text.char_indices().skip(1) {
                if escape {
                    t.push(match c {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        _ => c,
                    });
                    escape = false;
                } else if c == '\\' {
                    escape = true
                } else if c == first {
                    self.text = &self.text[i + 1..];
                    return Ok(Expr::Literal(Text(t)));
                } else {
                    t.push(c);
                }
            }
            bail!("unclosed string")
        }
        if first.is_ascii_digit() || first == '.' {
            self.add(1)?;
            let base = match self.text.as_bytes() {
                [b'0', b'x' | b'X', ..] => Some(16u32),
                [b'0', b'o' | b'O', ..] => Some(8),
                [b'0', b'b' | b'B', ..] => Some(2),
                _ => None,
            };
            if let Some(radix) = base {
                let input = &self.text[2..];
                let n = input.bytes().take_while(|b| *b == b'_' || b.is_ascii_alphanumeric()).count();
                let digits = &input[..n];
                ensure!(!digits.ends_with('_') && !digits.contains("__"), "invalid digit separator");
                let digits = digits.replace('_', "");
                ensure!(!digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)), "invalid integer");
                let value = i64::from_str_radix(&digits, radix).map_or_else(
                    |_| Number(digits.chars().fold(0., |x, c| {
                        x * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())
                    })),
                    Integer,
                );
                self.text = &input[n..];
                return Ok(Expr::Literal(value));
            }
            let mut n = 0;
            let mut last = ' ';
            for c in self.text.chars() {
                if !(c.is_ascii_digit()
                    || matches!(c, '.' | 'e' | 'E' | '_')
                    || matches!(last, 'e' | 'E') && matches!(c, '+' | '-'))
                {
                    break;
                }
                n += 1;
                last = c;
            }
            let token = &self.text[..n];
            self.text = &self.text[n..];
            let bytes = token.as_bytes();
            for (i, _) in token.match_indices('_') {
                ensure!(
                    i > 0 && bytes[i - 1].is_ascii_digit()
                        && bytes.get(i + 1).is_some_and(u8::is_ascii_digit),
                    "invalid digit separator"
                );
            }
            let clean = token.replace('_', "");
            if !clean.contains(['.', 'e', 'E']) {
                ensure!(
                    clean.len() <= 4300 && (!clean.starts_with('0') || clean.trim_matches('0').is_empty()),
                    "invalid decimal integer"
                );
                if let Ok(n) = clean.parse::<i64>() {
                    return Ok(Expr::Literal(Integer(n)));
                }
            }
            return Ok(Expr::Literal(Number(clean.parse::<f64>()?)));
        }
        ensure!(letter(first), "invalid name");
        let n = self.text.find(|c| !part(c)).unwrap_or(self.text.len());
        let name = &self.text[..n];
        self.text = &self.text[n..];
        if matches!(name, "False" | "True") {
            self.add(1)?;
            return Ok(Expr::Literal(Value::flag(name == "True")));
        }
        ensure!(
            !matches!(name, "not" | "and" | "or" | "None"),
            "invalid keyword"
        );
        self.add(2)?;
        if !self.take("(") {
            return Ok(Expr::Name(name.into()));
        }
        self.add(1)?;
        self.enter()?;
        let mut args = vec![];
        while !self.take(")") {
            args.push(self.parse(0)?);
            if self.take(")") {
                break;
            }
            ensure!(self.take(","), "invalid function arguments");
        }
        self.depth -= 1;
        Ok(Expr::Function(name.into(), args))
    }
}
