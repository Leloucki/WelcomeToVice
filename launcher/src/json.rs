//! Just enough JSON for what GitHub and NVIDIA answer: values are read whole, then looked up by name.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, name: &str) -> &Value {
        match self {
            Value::Map(all) => all.iter().find(|(n, _)| n == name).map_or(&Value::Null, |(_, v)| v),
            _ => &Value::Null,
        }
    }
    pub fn at(&self, n: usize) -> &Value {
        match self {
            Value::List(all) => all.get(n).unwrap_or(&Value::Null),
            _ => &Value::Null,
        }
    }
    pub fn list(&self) -> &[Value] {
        match self {
            Value::List(all) => all,
            _ => &[],
        }
    }
    /// A text; a number or a yes/no as written.
    pub fn text(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            Value::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }
    pub fn yes(&self) -> bool {
        matches!(self, Value::Bool(true))
    }
    pub fn num(&self) -> f64 {
        match self {
            Value::Num(n) => *n,
            Value::Str(s) => s.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        }
    }
}

pub fn parse(text: &str) -> Option<Value> {
    let mut r = Reader { b: text.as_bytes(), at: 0 };
    let v = r.value(0)?;
    r.space();
    (r.at == r.b.len()).then_some(v)
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.at < self.b.len() && self.b[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        if self.b.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }
    fn word(&mut self, w: &str, v: Value) -> Option<Value> {
        self.b[self.at..].starts_with(w.as_bytes()).then(|| {
            self.at += w.len();
            v
        })
    }
    fn value(&mut self, depth: u32) -> Option<Value> {
        if depth > 64 {
            return None;
        }
        self.space();
        match *self.b.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut all = Vec::new();
                if self.eat(b'}') {
                    return Some(Value::Map(all));
                }
                loop {
                    self.space();
                    let name = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    all.push((name, self.value(depth + 1)?));
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b'}').then_some(Value::Map(all));
                }
            }
            b'[' => {
                self.at += 1;
                let mut all = Vec::new();
                if self.eat(b']') {
                    return Some(Value::List(all));
                }
                loop {
                    all.push(self.value(depth + 1)?);
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b']').then_some(Value::List(all));
                }
            }
            b'"' => self.string().map(Value::Str),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'n' => self.word("null", Value::Null),
            _ => {
                let from = self.at;
                while self.at < self.b.len() && matches!(self.b[self.at], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.at += 1;
                }
                std::str::from_utf8(&self.b[from..self.at]).ok()?.parse().ok().map(Value::Num)
            }
        }
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.at..self.at + 4)?).ok()?;
        self.at += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.b.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.at)?;
                    self.at += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..0xDC00).contains(&hi) && self.b[self.at..].starts_with(b"\\u") {
                                self.at += 2;
                                let lo = self.hex4()?;
                                0x10000 + ((hi - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF)
                            } else {
                                hi
                            };
                            char::from_u32(code).unwrap_or('\u{FFFD}')
                        }
                        other => other as char,
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                _ => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_github_answers() {
        let v = parse(r#"[{"tag_name":"v0.4.0","draft":false,"body":"a\r\nb é 😀","assets":[{"name":"x.exe","size":12,"digest":null}]}]"#).unwrap();
        let r = v.at(0);
        assert_eq!(r.get("tag_name").text(), "v0.4.0");
        assert!(!r.get("draft").yes());
        assert_eq!(r.get("body").text(), "a\r\nb é 😀");
        assert_eq!(r.get("assets").at(0).get("size").num(), 12.0);
        assert_eq!(r.get("assets").at(0).get("digest"), &Value::Null);
        assert_eq!(r.get("nothing").text(), "");
        assert!(parse("[1,").is_none());
        assert!(parse("{\"a\":1} x").is_none());
    }
}
