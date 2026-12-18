//! The expression grammar of declarative views: a string that starts with `=`
//! is parsed once, when the file loads, and evaluated on every render.
//!
//! ```text
//! =payload.title ?? 'Untitled'
//! =state('audio').muted ? 'volume-off' : 'volume'
//! =format('{} of {}', index + 1, len(payload.items))
//! =percent(live('audio').level)
//! ```
//!
//! Values are JSON values and behave as in JavaScript, the language QML
//! bindings were written in: `+` joins when either side is text, `&&` and
//! `||` give one of their operands, a missing field is `null` instead of an
//! error (`a.b.c` is `a?.b?.c`), and arithmetic on something that is not a
//! number gives `null`.

use std::fmt;

use serde_json::{Map, Number, Value};

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Literal(Value),
    /// A name: `payload`, `local`, `item`, `index`, `value`, or a `for` alias.
    Name(String),
    /// `a.b` and `a[b]`.
    Member(Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
    /// `[a, b]`.
    List(Vec<Expr>),
    Unary(UnaryOp, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    /// `a ? b : c`.
    Cond(Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    /// `??`: the right side when the left is `null`.
    Coalesce,
}

/// The functions an expression can call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    /// `state('module')`: the module's published state.
    State,
    /// `live('module')`: the last passing value the module sent.
    Live,
    /// `format('{} of {}', a, b)`: each `{}` takes the next argument as text;
    /// `{{` and `}}` are braces.
    Format,
    /// `round(x)` to a whole number, `round(x, n)` to `n` decimals.
    Round,
    /// `len(x)`: characters of text, items of a list, fields of an object.
    Len,
    /// `percent(x)`: `0.42` as `42%`.
    Percent,
    Min,
    Max,
}

impl Func {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "state" => Self::State,
            "live" => Self::Live,
            "format" => Self::Format,
            "round" => Self::Round,
            "len" => Self::Len,
            "percent" => Self::Percent,
            "min" => Self::Min,
            "max" => Self::Max,
            _ => return None,
        })
    }

    /// The numbers of arguments it takes.
    fn arity(self) -> (usize, usize) {
        match self {
            Self::State | Self::Live | Self::Len | Self::Percent => (1, 1),
            Self::Round => (1, 2),
            Self::Format => (1, usize::MAX),
            Self::Min | Self::Max => (1, usize::MAX),
        }
    }
}

/// Why an expression didn't parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub source: String,
    pub at: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "in expression {:?} at character {}: {}",
            self.source, self.at, self.message
        )
    }
}

impl std::error::Error for ParseError {}

// ---------------------------------------------------------------------------
// Tokens.

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Ident(String),
    Punct(&'static str),
}

/// Longest first, so `===` isn't read as `==` and `=`.
const PUNCTS: [&str; 25] = [
    "===", "!==", "??", "&&", "||", "==", "!=", "<=", ">=", ".", "[", "]", "(", ")", ",", "?", ":",
    "!", "-", "+", "*", "/", "%", "<", ">",
];

fn tokenize(source: &str) -> Result<Vec<(usize, Token)>, ParseError> {
    let error = |at: usize, message: &str| ParseError {
        source: source.to_owned(),
        at,
        message: message.to_owned(),
    };
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = at;
            while i < chars.len() && (chars[i].1.is_ascii_digit() || chars[i].1 == '.') {
                // `1.x` is a member access on a number nobody writes; a dot
                // followed by a digit belongs to the number.
                if chars[i].1 == '.' && !chars.get(i + 1).is_some_and(|(_, d)| d.is_ascii_digit())
                {
                    break;
                }
                i += 1;
            }
            let end = chars.get(i).map_or(source.len(), |(at, _)| *at);
            let number = source[start..end]
                .parse::<f64>()
                .map_err(|_| error(start, "not a number"))?;
            tokens.push((start, Token::Number(number)));
            continue;
        }
        if c == '\'' || c == '"' {
            let mut text = String::new();
            i += 1;
            loop {
                let Some(&(_, next)) = chars.get(i) else {
                    return Err(error(at, "text without its closing quote"));
                };
                i += 1;
                if next == c {
                    break;
                }
                if next == '\\' {
                    let Some(&(_, escaped)) = chars.get(i) else {
                        return Err(error(at, "text without its closing quote"));
                    };
                    i += 1;
                    text.push(match escaped {
                        'n' => '\n',
                        't' => '\t',
                        other => other,
                    });
                } else {
                    text.push(next);
                }
            }
            tokens.push((at, Token::Text(text)));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = at;
            while i < chars.len()
                && (chars[i].1.is_alphanumeric() || chars[i].1 == '_' || chars[i].1 == '$')
            {
                i += 1;
            }
            let end = chars.get(i).map_or(source.len(), |(at, _)| *at);
            tokens.push((start, Token::Ident(source[start..end].to_owned())));
            continue;
        }
        let rest = &source[at..];
        let Some(punct) = PUNCTS.iter().find(|p| rest.starts_with(**p)) else {
            return Err(error(at, &format!("unexpected {c:?}")));
        };
        tokens.push((at, Token::Punct(punct)));
        i += punct.chars().count();
    }
    Ok(tokens)
}

// ---------------------------------------------------------------------------
// Parser: precedence climbing.

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<(usize, Token)>,
    pos: usize,
}

impl Parser<'_> {
    fn error(&self, message: impl Into<String>) -> ParseError {
        let at = self
            .tokens
            .get(self.pos)
            .map_or(self.source.len(), |(at, _)| *at);
        ParseError {
            source: self.source.to_owned(),
            at,
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos).map(|(_, token)| token)
    }

    fn punct(&self) -> Option<&'static str> {
        match self.peek() {
            Some(Token::Punct(p)) => Some(p),
            _ => None,
        }
    }

    fn eat(&mut self, punct: &str) -> bool {
        if self.punct() == Some(punct) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, punct: &str) -> Result<(), ParseError> {
        if self.eat(punct) {
            Ok(())
        } else {
            Err(self.error(format!("expected {punct:?}")))
        }
    }

    fn expression(&mut self) -> Result<Expr, ParseError> {
        let test = self.binary(0)?;
        if self.eat("?") {
            let then = self.expression()?;
            self.expect(":")?;
            let otherwise = self.expression()?;
            return Ok(Expr::Cond(
                Box::new(test),
                Box::new(then),
                Box::new(otherwise),
            ));
        }
        Ok(test)
    }

    fn binary(&mut self, min: u8) -> Result<Expr, ParseError> {
        let mut left = self.unary()?;
        while let Some((op, level)) = self.punct().and_then(binary_op) {
            if level < min {
                break;
            }
            self.pos += 1;
            let right = self.binary(level + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        if self.eat("!") {
            return Ok(Expr::Unary(UnaryOp::Not, Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Expr::Unary(UnaryOp::Neg, Box::new(self.unary()?)));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, ParseError> {
        let mut expr = self.primary()?;
        loop {
            if self.eat(".") {
                match self.peek().cloned() {
                    Some(Token::Ident(name)) => {
                        self.pos += 1;
                        expr = Expr::Member(Box::new(expr), Box::new(Expr::Literal(name.into())));
                    }
                    _ => return Err(self.error("expected a field name after '.'")),
                }
            } else if self.eat("[") {
                let index = self.expression()?;
                self.expect("]")?;
                expr = Expr::Member(Box::new(expr), Box::new(index));
            } else {
                return Ok(expr);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let Some(token) = self.peek().cloned() else {
            return Err(self.error("unexpected end"));
        };
        self.pos += 1;
        match token {
            Token::Number(n) => Ok(Expr::Literal(number(n))),
            Token::Text(text) => Ok(Expr::Literal(Value::String(text))),
            Token::Ident(name) => match name.as_str() {
                "true" => Ok(Expr::Literal(Value::Bool(true))),
                "false" => Ok(Expr::Literal(Value::Bool(false))),
                "null" | "undefined" => Ok(Expr::Literal(Value::Null)),
                _ if self.punct() == Some("(") => {
                    self.pos -= 1;
                    let func = Func::parse(&name)
                        .ok_or_else(|| self.error(format!("no function named {name:?}")))?;
                    self.pos += 2;
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expression()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    let (least, most) = func.arity();
                    if args.len() < least || args.len() > most {
                        return Err(self.error(format!(
                            "{name} takes {}",
                            match (least, most) {
                                (l, m) if l == m => format!("{l} argument(s)"),
                                (l, usize::MAX) => format!("at least {l} argument(s)"),
                                (l, m) => format!("{l} to {m} arguments"),
                            }
                        )));
                    }
                    Ok(Expr::Call(func, args))
                }
                _ => Ok(Expr::Name(name)),
            },
            Token::Punct("[") => {
                let mut items = Vec::new();
                if !self.eat("]") {
                    loop {
                        items.push(self.expression()?);
                        if self.eat("]") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                Ok(Expr::List(items))
            }
            Token::Punct("(") => {
                let inner = self.expression()?;
                self.expect(")")?;
                Ok(inner)
            }
            Token::Punct(p) => {
                self.pos -= 1;
                Err(self.error(format!("unexpected {p:?}")))
            }
        }
    }
}

/// An operator and its binding strength; higher binds tighter.
fn binary_op(punct: &str) -> Option<(BinaryOp, u8)> {
    Some(match punct {
        "??" => (BinaryOp::Coalesce, 1),
        "||" => (BinaryOp::Or, 2),
        "&&" => (BinaryOp::And, 3),
        "==" | "===" => (BinaryOp::Eq, 4),
        "!=" | "!==" => (BinaryOp::Ne, 4),
        "<" => (BinaryOp::Lt, 5),
        "<=" => (BinaryOp::Le, 5),
        ">" => (BinaryOp::Gt, 5),
        ">=" => (BinaryOp::Ge, 5),
        "+" => (BinaryOp::Add, 6),
        "-" => (BinaryOp::Sub, 6),
        "*" => (BinaryOp::Mul, 7),
        "/" => (BinaryOp::Div, 7),
        "%" => (BinaryOp::Rem, 7),
        _ => return None,
    })
}

impl Expr {
    /// Parse the text after the `=`.
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let tokens = tokenize(source)?;
        let mut parser = Parser {
            source,
            tokens,
            pos: 0,
        };
        let expr = parser.expression()?;
        if parser.pos < parser.tokens.len() {
            return Err(parser.error("unexpected text after the expression"));
        }
        Ok(expr)
    }

    /// The modules this expression reads with `state(..)` and `live(..)`
    /// with a literal name, to watch them.
    pub fn modules(&self, states: &mut Vec<String>, lives: &mut Vec<String>) {
        match self {
            Expr::Literal(_) | Expr::Name(_) => {}
            Expr::Member(a, b) => {
                a.modules(states, lives);
                b.modules(states, lives);
            }
            Expr::Call(func, args) => {
                if let (Func::State | Func::Live, [Expr::Literal(Value::String(name))]) =
                    (func, args.as_slice())
                {
                    let list = if *func == Func::State {
                        &mut *states
                    } else {
                        &mut *lives
                    };
                    if !list.contains(name) {
                        list.push(name.clone());
                    }
                }
                for arg in args {
                    arg.modules(states, lives);
                }
            }
            Expr::Unary(_, a) => a.modules(states, lives),
            Expr::List(items) => {
                for item in items {
                    item.modules(states, lives);
                }
            }
            Expr::Binary(_, a, b) => {
                a.modules(states, lives);
                b.modules(states, lives);
            }
            Expr::Cond(a, b, c) => {
                a.modules(states, lives);
                b.modules(states, lives);
                c.modules(states, lives);
            }
        }
    }

    /// The value in `env`.
    pub fn eval(&self, env: &Env<'_>) -> Value {
        match self {
            Expr::Literal(value) => value.clone(),
            Expr::Name(name) => env.name(name),
            Expr::Member(of, key) => member(&of.eval(env), &key.eval(env)),
            Expr::Call(func, args) => call(*func, args, env),
            Expr::List(items) => Value::Array(items.iter().map(|item| item.eval(env)).collect()),
            Expr::Unary(UnaryOp::Not, a) => Value::Bool(!truthy(&a.eval(env))),
            Expr::Unary(UnaryOp::Neg, a) => to_number(&a.eval(env)).map_or(Value::Null, |n| number(-n)),
            Expr::Binary(op, a, b) => binary(*op, a, b, env),
            Expr::Cond(test, then, otherwise) => {
                if truthy(&test.eval(env)) {
                    then.eval(env)
                } else {
                    otherwise.eval(env)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluation.

/// What names and functions read.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub payload: &'a Value,
    pub local: &'a Map<String, Value>,
    /// `item`, `index`, `value` and `for` aliases, innermost last.
    pub vars: &'a [(String, Value)],
    pub state: &'a dyn Fn(&str) -> Option<Value>,
    pub live: &'a dyn Fn(&str) -> Option<Value>,
}

impl fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env")
            .field("payload", self.payload)
            .field("local", self.local)
            .field("vars", &self.vars)
            .finish_non_exhaustive()
    }
}

impl Env<'_> {
    fn name(&self, name: &str) -> Value {
        if let Some((_, value)) = self.vars.iter().rev().find(|(have, _)| have == name) {
            return value.clone();
        }
        match name {
            "payload" => self.payload.clone(),
            "local" => Value::Object(self.local.clone()),
            _ => Value::Null,
        }
    }
}

/// A number as JSON: whole numbers as integers, so they print without `.0`,
/// and `null` for what JSON can't hold (NaN, infinity).
pub fn number(n: f64) -> Value {
    if n.fract() == 0. && n.abs() < 9.0e15 {
        Value::Number(Number::from(n as i64))
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

/// JavaScript's truthiness.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A value as a number, as JavaScript's `Number(x)` reads text, booleans and
/// `null`. Lists and objects are not numbers.
pub fn to_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) if s.trim().is_empty() => Some(0.),
        Value::String(s) => s.trim().parse().ok(),
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// A value as text, as a view shows it: `null` is empty, numbers have no
/// trailing `.0`, lists and objects are their JSON.
pub fn to_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0. && f.abs() < 9.0e15 => (f as i64).to_string(),
            _ => n.to_string(),
        },
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn member(of: &Value, key: &Value) -> Value {
    match (of, key) {
        (Value::Object(fields), key) => fields.get(&to_text(key)).cloned().unwrap_or(Value::Null),
        (Value::Array(items), Value::String(name)) if name == "length" => number(items.len() as f64),
        (Value::String(text), Value::String(name)) if name == "length" => {
            number(text.chars().count() as f64)
        }
        (Value::Array(items), key) => to_number(key)
            .filter(|n| *n >= 0. && n.fract() == 0.)
            .and_then(|n| items.get(n as usize))
            .cloned()
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn binary(op: BinaryOp, a: &Expr, b: &Expr, env: &Env<'_>) -> Value {
    // The short-circuiting ones evaluate the right side only when needed.
    match op {
        BinaryOp::And => {
            let left = a.eval(env);
            return if truthy(&left) { b.eval(env) } else { left };
        }
        BinaryOp::Or => {
            let left = a.eval(env);
            return if truthy(&left) { left } else { b.eval(env) };
        }
        BinaryOp::Coalesce => {
            let left = a.eval(env);
            return if left.is_null() { b.eval(env) } else { left };
        }
        _ => {}
    }
    let (left, right) = (a.eval(env), b.eval(env));
    let numbers = || Some((to_number(&left)?, to_number(&right)?));
    let arithmetic = |f: fn(f64, f64) -> f64| numbers().map_or(Value::Null, |(x, y)| number(f(x, y)));
    match op {
        BinaryOp::Add => {
            if left.is_string() || right.is_string() {
                Value::String(to_text(&left) + &to_text(&right))
            } else {
                arithmetic(|x, y| x + y)
            }
        }
        BinaryOp::Sub => arithmetic(|x, y| x - y),
        BinaryOp::Mul => arithmetic(|x, y| x * y),
        BinaryOp::Div => arithmetic(|x, y| x / y),
        BinaryOp::Rem => arithmetic(|x, y| x % y),
        BinaryOp::Eq => Value::Bool(equal(&left, &right)),
        BinaryOp::Ne => Value::Bool(!equal(&left, &right)),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            let order = match (&left, &right) {
                (Value::String(x), Value::String(y)) => Some(x.cmp(y)),
                _ => numbers().and_then(|(x, y)| x.partial_cmp(&y)),
            };
            Value::Bool(order.is_some_and(|order| match op {
                BinaryOp::Lt => order.is_lt(),
                BinaryOp::Le => order.is_le(),
                BinaryOp::Gt => order.is_gt(),
                _ => order.is_ge(),
            }))
        }
        BinaryOp::And | BinaryOp::Or | BinaryOp::Coalesce => Value::Null,
    }
}

/// `==`: numbers by value (`1 == 1.0`), everything else structurally.
fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

fn call(func: Func, args: &[Expr], env: &Env<'_>) -> Value {
    let values: Vec<Value> = args.iter().map(|arg| arg.eval(env)).collect();
    let first = values.first().cloned().unwrap_or(Value::Null);
    match func {
        Func::State => (env.state)(&to_text(&first)).unwrap_or(Value::Null),
        Func::Live => (env.live)(&to_text(&first)).unwrap_or(Value::Null),
        Func::Format => Value::String(format_text(&to_text(&first), &values[1..])),
        Func::Round => {
            let Some(x) = to_number(&first) else {
                return Value::Null;
            };
            let digits = values.get(1).and_then(to_number).unwrap_or(0.).clamp(0., 12.);
            let scale = 10f64.powi(digits as i32);
            number((x * scale).round() / scale)
        }
        Func::Len => match &first {
            Value::String(s) => number(s.chars().count() as f64),
            Value::Array(items) => number(items.len() as f64),
            Value::Object(fields) => number(fields.len() as f64),
            _ => number(0.),
        },
        Func::Percent => to_number(&first).map_or(Value::Null, |x| {
            Value::String(format!("{}%", to_text(&number((x * 100.).round()))))
        }),
        Func::Min | Func::Max => {
            let numbers = values.iter().filter_map(to_number);
            let best = if func == Func::Min {
                numbers.fold(f64::INFINITY, f64::min)
            } else {
                numbers.fold(f64::NEG_INFINITY, f64::max)
            };
            if best.is_finite() {
                number(best)
            } else {
                Value::Null
            }
        }
    }
}

/// `format`'s template: `{}` takes the next argument, `{{` and `}}` are
/// braces. A `{}` past the last argument stays empty.
fn format_text(template: &str, args: &[Value]) -> String {
    let mut out = String::new();
    let mut next = args.iter();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('{', Some('{')) | ('}', Some('}')) => {
                chars.next();
                out.push(c);
            }
            ('{', Some('}')) => {
                chars.next();
                if let Some(arg) = next.next() {
                    out.push_str(&to_text(arg));
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn eval_with(source: &str, payload: &Value, vars: &[(String, Value)]) -> Value {
        let local = Map::from_iter([("open".to_owned(), json!(true))]);
        let state = |module: &str| (module == "audio").then(|| json!({"muted": false, "level": 0.42}));
        let live = |module: &str| (module == "audio").then(|| json!({"peak": 0.9}));
        let env = Env {
            payload,
            local: &local,
            vars,
            state: &state,
            live: &live,
        };
        Expr::parse(source).expect(source).eval(&env)
    }

    fn eval(source: &str) -> Value {
        let payload = json!({
            "title": "Song",
            "count": 3,
            "level": 0.25,
            "items": [{"name": "a"}, {"name": "b"}],
            "empty": "",
        });
        eval_with(source, &payload, &[])
    }

    #[test]
    fn paths_read_the_payload_and_missing_ones_are_null() {
        assert_eq!(eval("payload.title"), json!("Song"));
        assert_eq!(eval("payload.items[1].name"), json!("b"));
        assert_eq!(eval("payload['count']"), json!(3));
        assert_eq!(eval("payload.missing.deeper"), Value::Null);
        assert_eq!(eval("payload.items.length"), json!(2));
        assert_eq!(eval("local.open"), json!(true));
    }

    #[test]
    fn state_and_live_read_modules() {
        assert_eq!(eval("state('audio').level"), json!(0.42));
        assert_eq!(eval("state(\"nope\")"), Value::Null);
        assert_eq!(eval("live('audio').peak"), json!(0.9));
    }

    #[test]
    fn operators_follow_javascript() {
        assert_eq!(eval("1 + 2 * 3"), json!(7));
        assert_eq!(eval("(1 + 2) * 3"), json!(9));
        assert_eq!(eval("10 % 4 - 1"), json!(1));
        assert_eq!(eval("7 / 2"), json!(3.5));
        assert_eq!(eval("'n: ' + payload.count"), json!("n: 3"));
        assert_eq!(eval("payload.count > 2 && payload.count <= 3"), json!(true));
        assert_eq!(eval("payload.count == 3.0"), json!(true));
        assert_eq!(eval("payload.count === 3 && payload.count !== 4"), json!(true));
        assert_eq!(eval("payload.title != 'Song'"), json!(false));
        assert_eq!(eval("!payload.empty"), json!(true));
        assert_eq!(eval("-payload.level"), json!(-0.25));
        assert_eq!(eval("payload.empty || 'fallback'"), json!("fallback"));
        assert_eq!(eval("payload.title && payload.count"), json!(3));
        assert_eq!(eval("payload.missing ?? 'none'"), json!("none"));
        assert_eq!(eval("payload.empty ?? 'none'"), json!(""));
        assert_eq!(eval("'a' < 'b'"), json!(true));
        assert_eq!(eval("payload.items * 2"), Value::Null);
    }

    #[test]
    fn conditionals_nest_to_the_right() {
        assert_eq!(eval("payload.count > 5 ? 'many' : payload.count > 1 ? 'some' : 'one'"), json!("some"));
        assert_eq!(eval("payload.missing ? 1 : 2"), json!(2));
    }

    #[test]
    fn functions() {
        assert_eq!(eval("format('{} of {}', 1, payload.count)"), json!("1 of 3"));
        assert_eq!(eval("format('{{}} {}', 'x')"), json!("{} x"));
        assert_eq!(eval("format('{} {}', 'only')"), json!("only "));
        assert_eq!(eval("round(2.5)"), json!(3));
        assert_eq!(eval("round(2.71828, 2)"), json!(2.72));
        assert_eq!(eval("[1, payload.count, 'x'][1]"), json!(3));
        assert_eq!(eval("len([])"), json!(0));
        assert_eq!(eval("len(payload.items)"), json!(2));
        assert_eq!(eval("len(payload.title)"), json!(4));
        assert_eq!(eval("len(payload.missing)"), json!(0));
        assert_eq!(eval("percent(payload.level)"), json!("25%"));
        assert_eq!(eval("percent(state('audio').level)"), json!("42%"));
        assert_eq!(eval("min(3, 1, 2)"), json!(1));
        assert_eq!(eval("max(payload.count, 10)"), json!(10));
    }

    #[test]
    fn vars_shadow_innermost_first() {
        let vars = vec![
            ("item".to_owned(), json!({"name": "outer"})),
            ("index".to_owned(), json!(0)),
            ("item".to_owned(), json!({"name": "inner"})),
            ("index".to_owned(), json!(4)),
        ];
        assert_eq!(eval_with("item.name", &Value::Null, &vars), json!("inner"));
        assert_eq!(eval_with("index + 1", &Value::Null, &vars), json!(5));
        assert_eq!(eval_with("value", &Value::Null, &vars), Value::Null);
    }

    #[test]
    fn errors_point_at_the_problem() {
        let error = Expr::parse("payload.x +").unwrap_err();
        assert_eq!(error.message, "unexpected end");
        assert_eq!(error.at, 11);
        assert!(Expr::parse("nope(1)").unwrap_err().message.contains("no function"));
        assert!(Expr::parse("round()").unwrap_err().message.contains("round takes"));
        assert!(Expr::parse("'open").unwrap_err().message.contains("closing quote"));
        assert!(Expr::parse("a b").unwrap_err().message.contains("after the expression"));
        assert!(Expr::parse("a ? b").unwrap_err().message.contains("\":\""));
        assert!(Expr::parse("a # b").is_err());
    }

    #[test]
    fn greater_than_parses() {
        assert_eq!(eval("payload.count > 2"), json!(true));
        assert_eq!(eval("payload.count >= 3"), json!(true));
    }

    #[test]
    fn modules_are_collected() {
        let expr = Expr::parse("state('media').title ?? live('audio').x + state('media').y").unwrap();
        let (mut states, mut lives) = (Vec::new(), Vec::new());
        expr.modules(&mut states, &mut lives);
        assert_eq!(states, vec!["media"]);
        assert_eq!(lives, vec!["audio"]);
    }

    #[test]
    fn text_of_values() {
        assert_eq!(to_text(&json!(3.0)), "3");
        assert_eq!(to_text(&json!(0.5)), "0.5");
        assert_eq!(to_text(&Value::Null), "");
        assert_eq!(to_text(&json!([1])), "[1]");
    }
}
