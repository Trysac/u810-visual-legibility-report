//! Minimal JSON value, parser and serializer with size and depth limits.

use crate::Error;
use std::fmt::{self, Write as _};

/// Largest JSON text accepted, in bytes.
pub const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 32;

/// A JSON value. Objects keep their key order.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// The `null` literal.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number.
    Num(f64),
    /// A string.
    Str(String),
    /// An array.
    Arr(Vec<Json>),
    /// An object as ordered pairs.
    Obj(Vec<(String, Json)>),
}

/// Builds an object from ordered pairs.
#[must_use]
pub fn obj(items: Vec<(&str, Json)>) -> Json {
    Json::Obj(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

impl Json {
    /// Member of an object by key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(k, _)| k == key).map(|(_, x)| x),
            _ => None,
        }
    }

    /// The number, if this is a number.
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// The string, if this is a string.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    /// The items, if this is an array.
    #[must_use]
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(v) => Some(v),
            _ => None,
        }
    }

    /// The number as an exact unsigned 32-bit integer.
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        let x = self.as_f64()?;
        if !(0.0..=4_294_967_295.0).contains(&x) || x.fract() > 0.0 {
            return None;
        }
        let mut v = 0u32;
        for k in (0..32).rev() {
            let c = v | (1u32 << k);
            if f64::from(c) <= x {
                v = c;
            }
        }
        Some(v)
    }

    /// Parses a JSON text (at most 4 MiB, nesting depth 32).
    ///
    /// # Errors
    ///
    /// Returns `invalid-json` for malformed or oversized input.
    pub fn parse(text: &str) -> Result<Json, Error> {
        if text.len() > MAX_JSON_BYTES {
            return Err(Error::new("invalid-json", "JSON text is too large"));
        }
        let mut p = Parser {
            s: text.as_bytes(),
            i: 0,
        };
        let v = p.value(0)?;
        p.ws();
        if p.i != p.s.len() {
            return p.err("trailing data");
        }
        Ok(v)
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::new();
        write_json(self, &mut s)?;
        f.write_str(&s)
    }
}

fn write_json(j: &Json, out: &mut String) -> fmt::Result {
    match j {
        Json::Null => out.write_str("null"),
        Json::Bool(b) => write!(out, "{b}"),
        Json::Num(n) => {
            if n.is_finite() {
                write!(out, "{n}")
            } else {
                out.write_str("null")
            }
        }
        Json::Str(s) => write_string(s, out),
        Json::Arr(v) => {
            out.push('[');
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(x, out)?;
            }
            out.push(']');
            Ok(())
        }
        Json::Obj(v) => {
            out.push('{');
            for (i, (k, x)) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(k, out)?;
                out.push(':');
                write_json(x, out)?;
            }
            out.push('}');
            Ok(())
        }
    }
}

fn write_string(s: &str, out: &mut String) -> fmt::Result {
    let bs = char::from(92u8);
    out.push('"');
    for c in s.chars() {
        match u32::from(c) {
            34 => {
                out.push(bs);
                out.push('"');
            }
            92 => {
                out.push(bs);
                out.push(bs);
            }
            10 => {
                out.push(bs);
                out.push('n');
            }
            13 => {
                out.push(bs);
                out.push('r');
            }
            9 => {
                out.push(bs);
                out.push('t');
            }
            x if x < 32 => write!(out, "{bs}u{x:04x}")?,
            _ => out.push(c),
        }
    }
    out.push('"');
    Ok(())
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn err<T>(&self, m: &str) -> Result<T, Error> {
        Err(Error::new(
            "invalid-json",
            format!("{m} at byte {}", self.i),
        ))
    }

    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | 9 | 10 | 13) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn lit(&mut self, word: &str, v: Json) -> Result<Json, Error> {
        if self.s[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            self.err("bad literal")
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, Error> {
        if depth > MAX_DEPTH {
            return self.err("nesting too deep");
        }
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(34) => Ok(Json::Str(self.string()?)),
            Some(b't') => self.lit("true", Json::Bool(true)),
            Some(b'f') => self.lit("false", Json::Bool(false)),
            Some(b'n') => self.lit("null", Json::Null),
            Some(_) => self.number(),
            None => self.err("unexpected end"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, Error> {
        self.i += 1;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Obj(items));
        }
        loop {
            self.ws();
            if self.peek() != Some(34) {
                return self.err("expected a key");
            }
            let k = self.string()?;
            self.ws();
            if self.peek() != Some(b':') {
                return self.err("expected a colon");
            }
            self.i += 1;
            let v = self.value(depth + 1)?;
            items.push((k, v));
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(items));
                }
                _ => return self.err("expected a comma or a closing brace"),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, Error> {
        self.i += 1;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return self.err("expected a comma or a closing bracket"),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, Error> {
        let part = self.s.get(self.i..self.i + 4);
        let Some(part) = part.filter(|p| p.iter().all(u8::is_ascii_hexdigit)) else {
            return self.err("bad unicode escape");
        };
        self.i += 4;
        let text = std::str::from_utf8(part).unwrap_or("0");
        Ok(u32::from_str_radix(text, 16).unwrap_or(0))
    }

    fn string(&mut self) -> Result<String, Error> {
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(b) = self.peek() else {
                return self.err("unterminated string");
            };
            self.i += 1;
            match b {
                34 => break,
                92 => {
                    let Some(e) = self.peek() else {
                        return self.err("unterminated escape");
                    };
                    self.i += 1;
                    let ch = match e {
                        34 | 92 | b'/' => char::from(e),
                        b'n' => char::from(10u8),
                        b't' => char::from(9u8),
                        b'r' => char::from(13u8),
                        b'b' => char::from(8u8),
                        b'f' => char::from(12u8),
                        b'u' => self.unicode()?,
                        _ => return self.err("bad escape"),
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                0..=31 => return self.err("control character in string"),
                _ => out.push(b),
            }
        }
        String::from_utf8(out).or_else(|_| self.err("invalid UTF-8"))
    }

    fn unicode(&mut self) -> Result<char, Error> {
        let c = self.hex4()?;
        let ch = if (0xD800..0xDC00).contains(&c) {
            if self.s[self.i..].starts_with(&[92, b'u']) {
                self.i += 2;
                let d = self.hex4()?;
                if (0xDC00..0xE000).contains(&d) {
                    char::from_u32(0x10000 + ((c - 0xD800) << 10) + (d - 0xDC00))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            char::from_u32(c)
        };
        Ok(ch.unwrap_or('\u{FFFD}'))
    }

    fn number(&mut self) -> Result<Json, Error> {
        let start = self.i;
        if !matches!(self.peek(), Some(b'-' | b'0'..=b'9')) {
            return self.err("unexpected character");
        }
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E')
        ) {
            self.i += 1;
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
        match text.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(Json::Num(n)),
            _ => self.err("bad number"),
        }
    }
}
