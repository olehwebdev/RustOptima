//! Minimal reader and writer for Valve's text KeyValues format (VDF), as used
//! by Steam's `localconfig.vdf`. Keeps key order, so a round trip only
//! normalizes whitespace.

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Obj(Obj),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Obj(pub Vec<(String, Value)>);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid VDF near byte {0}")]
pub struct ParseError(pub usize);

impl Obj {
    /// Case-insensitive lookup, like Steam itself.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.0
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    /// Follows a path of nested objects.
    pub fn path(&self, path: &[&str]) -> Option<&Value> {
        let (first, rest) = path.split_first()?;
        let v = self.get(first)?;
        match (rest.is_empty(), v) {
            (true, v) => Some(v),
            (false, Value::Obj(o)) => o.path(rest),
            _ => None,
        }
    }

    pub fn get_str(&self, path: &[&str]) -> Option<&str> {
        match self.path(path)? {
            Value::Str(s) => Some(s),
            Value::Obj(_) => None,
        }
    }

    /// Sets a string at `path`, creating objects on the way. `None` removes it.
    pub fn set_str(&mut self, path: &[&str], value: Option<&str>) {
        let Some((last, parents)) = path.split_last() else {
            return;
        };
        let mut obj = self;
        for key in parents {
            if !matches!(obj.get(key), Some(Value::Obj(_))) {
                if value.is_none() {
                    return;
                }
                obj.0.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
                obj.0.push((key.to_string(), Value::Obj(Obj::default())));
            }
            obj = match obj.get_mut(key) {
                Some(Value::Obj(o)) => o,
                _ => unreachable!(),
            };
        }
        match value {
            Some(v) => match obj.get_mut(last) {
                Some(slot) => *slot = Value::Str(v.to_string()),
                None => obj.0.push((last.to_string(), Value::Str(v.to_string()))),
            },
            None => obj.0.retain(|(k, _)| !k.eq_ignore_ascii_case(last)),
        }
    }

    /// Removes the string at `path`, then any objects on the path that are
    /// left empty, so undoing a value we created leaves no trace. The
    /// file's root object (`path[0]`) is always kept.
    pub fn remove_and_prune(&mut self, path: &[&str]) {
        self.prune(path, true);
    }

    fn prune(&mut self, path: &[&str], keep: bool) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        if rest.is_empty() {
            self.0.retain(|(k, _)| !k.eq_ignore_ascii_case(first));
            return;
        }
        if let Some(Value::Obj(child)) = self.get_mut(first) {
            child.prune(rest, false);
            if child.0.is_empty() && !keep {
                self.0.retain(|(k, _)| !k.eq_ignore_ascii_case(first));
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Obj, ParseError> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    let obj = p.object(true)?;
    Ok(obj)
}

pub fn to_string(obj: &Obj) -> String {
    let mut out = String::new();
    write_obj(&mut out, obj, 0);
    out
}

fn write_obj(out: &mut String, obj: &Obj, depth: usize) {
    let tabs = "\t".repeat(depth);
    for (k, v) in &obj.0 {
        match v {
            Value::Str(s) => {
                let _ = writeln!(out, "{tabs}\"{}\"\t\t\"{}\"", escape(k), escape(s));
            }
            Value::Obj(o) => {
                let _ = writeln!(out, "{tabs}\"{}\"\n{tabs}{{", escape(k));
                write_obj(out, o, depth + 1);
                let _ = writeln!(out, "{tabs}}}");
            }
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn skip(&mut self) {
        loop {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"//") {
                while self.i < self.s.len() && self.s[self.i] != b'\n' {
                    self.i += 1;
                }
            } else {
                return;
            }
        }
    }

    fn object(&mut self, top: bool) -> Result<Obj, ParseError> {
        let mut obj = Obj::default();
        loop {
            self.skip();
            match self.s.get(self.i) {
                None if top => return Ok(obj),
                None => return Err(ParseError(self.i)),
                Some(b'}') if !top => {
                    self.i += 1;
                    return Ok(obj);
                }
                Some(_) => {
                    let key = self.string()?;
                    self.skip();
                    let value = if self.s.get(self.i) == Some(&b'{') {
                        self.i += 1;
                        Value::Obj(self.object(false)?)
                    } else {
                        Value::Str(self.string()?)
                    };
                    obj.0.push((key, value));
                }
            }
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        let mut out = Vec::new();
        if self.s.get(self.i) == Some(&b'"') {
            self.i += 1;
            loop {
                match self.s.get(self.i) {
                    None => return Err(ParseError(self.i)),
                    Some(b'"') => {
                        self.i += 1;
                        break;
                    }
                    Some(b'\\') => {
                        let c = *self.s.get(self.i + 1).ok_or(ParseError(self.i))?;
                        out.push(match c {
                            b'n' => b'\n',
                            b't' => b'\t',
                            other => other,
                        });
                        self.i += 2;
                    }
                    Some(&c) => {
                        out.push(c);
                        self.i += 1;
                    }
                }
            }
        } else {
            let start = self.i;
            while self.i < self.s.len()
                && !self.s[self.i].is_ascii_whitespace()
                && !b"{}\"".contains(&self.s[self.i])
            {
                self.i += 1;
            }
            if self.i == start {
                return Err(ParseError(start));
            }
            out.extend_from_slice(&self.s[start..self.i]);
        }
        String::from_utf8(out).map_err(|_| ParseError(self.i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"252490"
					{
						"LastPlayed"		"1766300000"
						"LaunchOptions"		"-high \"quoted\""
					}
				}
			}
		}
	}
}
"#;

    const PATH: &[&str] = &[
        "UserLocalConfigStore",
        "Software",
        "Valve",
        "Steam",
        "apps",
        "252490",
        "LaunchOptions",
    ];

    #[test]
    fn reads_nested_values_with_escapes() {
        let v = parse(SAMPLE).unwrap();
        assert_eq!(v.get_str(PATH), Some("-high \"quoted\""));
        assert_eq!(
            v.get_str(&[
                "userlocalconfigstore",
                "software",
                "valve",
                "steam",
                "apps",
                "252490",
                "lastplayed"
            ]),
            Some("1766300000")
        );
    }

    #[test]
    fn round_trips_exactly_in_steam_formatting() {
        let v = parse(SAMPLE).unwrap();
        assert_eq!(to_string(&v), SAMPLE);
    }

    #[test]
    fn set_creates_and_removes() {
        let mut v = parse(r#""UserLocalConfigStore" { "Software" { } }"#).unwrap();
        v.set_str(PATH, Some("-gc.buffer 4096"));
        assert_eq!(v.get_str(PATH), Some("-gc.buffer 4096"));
        v.set_str(PATH, None);
        assert_eq!(v.get_str(PATH), None);
    }

    #[test]
    fn rejects_truncated_input() {
        assert!(parse(r#""a" { "b" "c""#).is_err());
    }
}
