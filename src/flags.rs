//! Command line flags that behave like Go's `flag` package, so the existing
//! `-dir /srv/server -idle 10m` invocations, systemd units and `-h` output keep working.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Duration(Duration),
    Bool(bool),
}

impl Value {
    fn kind(&self) -> &'static str {
        match self {
            Value::Str(_) => "string",
            Value::Int(_) => "int",
            Value::Duration(_) => "duration",
            Value::Bool(_) => "",
        }
    }

    fn set(&mut self, raw: &str) -> Result<(), String> {
        *self = match self {
            Value::Str(_) => Value::Str(raw.to_string()),
            Value::Int(_) => Value::Int(parse_int(raw).ok_or("parse error")?),
            Value::Duration(_) => Value::Duration(parse_duration(raw)?),
            Value::Bool(_) => Value::Bool(parse_bool(raw).ok_or("parse error")?),
        };
        Ok(())
    }

    fn is_zero(&self) -> bool {
        match self {
            Value::Str(s) => s.is_empty(),
            Value::Int(i) => *i == 0,
            Value::Duration(d) => d.is_zero(),
            Value::Bool(b) => !b,
        }
    }

    fn show_default(&self) -> String {
        match self {
            Value::Str(s) => format!("{s:?}"),
            Value::Int(i) => i.to_string(),
            Value::Duration(d) => format_duration(*d),
            Value::Bool(b) => b.to_string(),
        }
    }
}

#[derive(Debug)]
struct Flag {
    usage: String,
    default: Value,
    value: Value,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// `-h` or `-help` was given and not defined.
    Help,
    Invalid(String),
}

/// A set of flags, parsed with Go's rules: `-name value`, `-name=value` or `--name`,
/// boolean flags without a value, parsing stops at the first non-flag or `--`.
#[derive(Debug)]
pub struct FlagSet {
    program: String,
    flags: BTreeMap<String, Flag>,
    args: Vec<String>,
}

impl FlagSet {
    pub fn new(program: impl Into<String>) -> FlagSet {
        FlagSet { program: program.into(), flags: BTreeMap::new(), args: Vec::new() }
    }

    /// A flag set named after `argv[0]`, as Go names `flag.CommandLine`.
    pub fn from_env() -> FlagSet {
        FlagSet::new(std::env::args().next().unwrap_or_default())
    }

    fn define(&mut self, name: &str, default: Value, usage: &str) -> &mut Self {
        let flag = Flag { usage: usage.to_string(), value: default.clone(), default };
        assert!(self.flags.insert(name.to_string(), flag).is_none(), "flag redefined: {name}");
        self
    }

    pub fn string(&mut self, name: &str, default: &str, usage: &str) -> &mut Self {
        self.define(name, Value::Str(default.to_string()), usage)
    }

    pub fn int(&mut self, name: &str, default: i64, usage: &str) -> &mut Self {
        self.define(name, Value::Int(default), usage)
    }

    pub fn duration(&mut self, name: &str, default: Duration, usage: &str) -> &mut Self {
        self.define(name, Value::Duration(default), usage)
    }

    pub fn bool(&mut self, name: &str, default: bool, usage: &str) -> &mut Self {
        self.define(name, Value::Bool(default), usage)
    }

    fn value(&self, name: &str) -> &Value {
        &self.flags.get(name).unwrap_or_else(|| panic!("flag not defined: {name}")).value
    }

    pub fn get_string(&self, name: &str) -> String {
        match self.value(name) {
            Value::Str(s) => s.clone(),
            other => panic!("flag {name} is {other:?}, not a string"),
        }
    }

    pub fn get_int(&self, name: &str) -> i64 {
        match self.value(name) {
            Value::Int(i) => *i,
            other => panic!("flag {name} is {other:?}, not an int"),
        }
    }

    pub fn get_duration(&self, name: &str) -> Duration {
        match self.value(name) {
            Value::Duration(d) => *d,
            other => panic!("flag {name} is {other:?}, not a duration"),
        }
    }

    pub fn get_bool(&self, name: &str) -> bool {
        match self.value(name) {
            Value::Bool(b) => *b,
            other => panic!("flag {name} is {other:?}, not a bool"),
        }
    }

    /// The arguments left after the flags.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    pub fn parse<I: IntoIterator<Item = S>, S: Into<String>>(&mut self, args: I) -> Result<(), Error> {
        let mut rest = args.into_iter().map(Into::into).collect::<Vec<String>>().into_iter();
        while let Some(arg) = rest.next() {
            let Some(stripped) = arg.strip_prefix('-').filter(|s| !s.is_empty()) else {
                self.args = std::iter::once(arg).chain(rest).collect();
                return Ok(());
            };
            let stripped = match stripped.strip_prefix('-') {
                Some("") => {
                    self.args = rest.collect();
                    return Ok(());
                }
                Some(s) => s,
                None => stripped,
            };
            if stripped.starts_with('-') || stripped.starts_with('=') {
                return Err(Error::Invalid(format!("bad flag syntax: {arg}")));
            }
            let (name, inline) = match stripped.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (stripped, None),
            };
            let Some(flag) = self.flags.get_mut(name) else {
                if name == "h" || name == "help" {
                    return Err(Error::Help);
                }
                return Err(Error::Invalid(format!("flag provided but not defined: -{name}")));
            };
            let raw = match (inline, &flag.value) {
                (Some(raw), _) => raw,
                (None, Value::Bool(_)) => "true".to_string(),
                (None, _) => rest.next().ok_or_else(|| Error::Invalid(format!("flag needs an argument: -{name}")))?,
            };
            if let Err(why) = flag.value.set(&raw) {
                return Err(Error::Invalid(format!("invalid value {raw:?} for flag -{name}: {why}")));
            }
        }
        self.args.clear();
        Ok(())
    }

    /// Parses the process arguments, printing usage and exiting like Go on `-h` (0) or errors (2).
    pub fn parse_env(&mut self) {
        match self.parse(std::env::args().skip(1)) {
            Ok(()) => {}
            Err(Error::Help) => {
                eprint!("{}", self.usage());
                std::process::exit(0);
            }
            Err(Error::Invalid(why)) => {
                eprintln!("{why}");
                eprint!("{}", self.usage());
                std::process::exit(2);
            }
        }
    }

    /// The help text, formatted like Go's `flag.PrintDefaults`.
    pub fn usage(&self) -> String {
        let mut out = format!("Usage of {}:\n", self.program);
        for (name, flag) in &self.flags {
            let mut line = format!("  -{name}");
            let kind = flag.default.kind();
            if !kind.is_empty() {
                let _ = write!(line, " {kind}");
            }
            line.push_str(if line.len() <= 4 { "\t" } else { "\n    \t" });
            line.push_str(&flag.usage.replace('\n', "\n    \t"));
            if !flag.default.is_zero() {
                let _ = write!(line, " (default {})", flag.default.show_default());
            }
            out.push_str(&line);
            out.push('\n');
        }
        out
    }
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Some(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Some(false),
        _ => None,
    }
}

/// Parses an integer the way Go's `strconv.ParseInt(s, 0, 64)` does.
fn parse_int(raw: &str) -> Option<i64> {
    let (negative, digits) = match raw.as_bytes().first()? {
        b'-' => (true, &raw[1..]),
        b'+' => (false, &raw[1..]),
        _ => (false, raw),
    };
    let lower = digits.to_ascii_lowercase();
    let (radix, digits) = match lower.as_bytes() {
        [b'0', b'x', ..] => (16, &digits[2..]),
        [b'0', b'b', ..] => (2, &digits[2..]),
        [b'0', b'o', ..] => (8, &digits[2..]),
        [b'0', _, ..] => (8, &digits[1..]),
        _ => (10, digits),
    };
    if digits.is_empty() || digits.starts_with(['+', '-']) || digits.starts_with('_') || digits.ends_with('_') {
        return None;
    }
    let value = i128::from_str_radix(&digits.replace('_', ""), radix).ok()?;
    i64::try_from(if negative { -value } else { value }).ok()
}

/// Parses a duration such as `10m`, `1h30m` or `250ms`, like Go's `time.ParseDuration`.
/// Negative durations are rejected because none of waity's flags can use them.
pub fn parse_duration(raw: &str) -> Result<Duration, String> {
    let bad = || format!("time: invalid duration {raw:?}");
    let mut s = raw.strip_prefix('+').unwrap_or(raw);
    if let Some(digits) = s.strip_prefix('-') {
        return if !digits.is_empty() && digits.bytes().all(|c| c == b'0') { Ok(Duration::ZERO) } else { Err(bad()) };
    }
    if s == "0" {
        return Ok(Duration::ZERO);
    }
    if s.is_empty() {
        return Err(bad());
    }
    let mut total = 0f64;
    while !s.is_empty() {
        let number_end = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
        let number = &s[..number_end];
        if number.is_empty() || number == "." || number.matches('.').count() > 1 {
            return Err(bad());
        }
        s = &s[number_end..];
        let unit_end = s.find(|c: char| c.is_ascii_digit() || c == '.').unwrap_or(s.len());
        let nanos = match &s[..unit_end] {
            "ns" => 1.0,
            "us" | "µs" | "μs" => 1e3,
            "ms" => 1e6,
            "s" => 1e9,
            "m" => 60e9,
            "h" => 3600e9,
            "" => return Err(format!("time: missing unit in duration {raw:?}")),
            unit => return Err(format!("time: unknown unit {unit:?} in duration {raw:?}")),
        };
        s = &s[unit_end..];
        total += number.parse::<f64>().map_err(|_| bad())? * nanos;
    }
    if total >= u64::MAX as f64 {
        return Err(bad());
    }
    Ok(Duration::from_nanos(total.round() as u64))
}

/// Formats a duration like Go's `time.Duration.String`, for example `5m0s` or `1.5s`.
pub fn format_duration(d: Duration) -> String {
    let nanos = d.as_nanos();
    if nanos == 0 {
        return "0s".to_string();
    }
    let fraction = |whole: u128, unit: u128| {
        let frac = format!("{:0width$}", whole % unit, width = unit.ilog10() as usize);
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() { (whole / unit).to_string() } else { format!("{}.{frac}", whole / unit) }
    };
    if nanos < 1_000 {
        return format!("{nanos}ns");
    }
    if nanos < 1_000_000 {
        return format!("{}µs", fraction(nanos, 1_000));
    }
    if nanos < 1_000_000_000 {
        return format!("{}ms", fraction(nanos, 1_000_000));
    }
    let seconds = fraction(nanos % 60_000_000_000, 1_000_000_000);
    let minutes = nanos / 60_000_000_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => format!("{seconds}s"),
        (0, m) => format!("{m}m{seconds}s"),
        (h, m) => format!("{h}h{m}m{seconds}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> FlagSet {
        let mut flags = FlagSet::new("waity");
        flags
            .string("dir", ".", "server directory")
            .duration("idle", Duration::from_secs(600), "idle time")
            .int("max-players", 20, "slots")
            .int("lobby-ping", 0, "ping")
            .string("public", "", "hostname")
            .bool("v", false, "verbose");
        flags
    }

    #[test]
    fn parses_like_go() {
        let mut flags = set();
        flags.parse(["-dir", "/srv", "--idle=90s", "-max-players", "0x10", "-v", "say", "-hi"]).unwrap();
        assert_eq!(flags.get_string("dir"), "/srv");
        assert_eq!(flags.get_duration("idle"), Duration::from_secs(90));
        assert_eq!(flags.get_int("max-players"), 16);
        assert!(flags.get_bool("v"));
        assert_eq!(flags.args(), ["say", "-hi"]);

        let mut flags = set();
        flags.parse(["-v=false", "--", "-dir"]).unwrap();
        assert!(!flags.get_bool("v"));
        assert_eq!(flags.args(), ["-dir"]);
        assert_eq!(flags.get_string("dir"), ".");
    }

    #[test]
    fn rejects_like_go() {
        assert_eq!(set().parse(["-h"]), Err(Error::Help));
        assert_eq!(set().parse(["-help"]), Err(Error::Help));
        assert_eq!(set().parse(["-nope"]), Err(Error::Invalid("flag provided but not defined: -nope".into())));
        assert_eq!(set().parse(["-dir"]), Err(Error::Invalid("flag needs an argument: -dir".into())));
        assert_eq!(
            set().parse(["-idle", "soon"]),
            Err(Error::Invalid("invalid value \"soon\" for flag -idle: time: invalid duration \"soon\"".into()))
        );
        assert_eq!(set().parse(["---dir", "x"]), Err(Error::Invalid("bad flag syntax: ---dir".into())));
    }

    #[test]
    fn usage_matches_go() {
        assert_eq!(
            set().usage(),
            "Usage of waity:\n  -dir string\n    \tserver directory (default \".\")\n  -idle duration\n    \tidle time (default 10m0s)\n  \
             -lobby-ping int\n    \tping\n  -max-players int\n    \tslots (default 20)\n  -public string\n    \thostname\n  -v\tverbose\n"
        );
    }

    #[test]
    fn durations_match_go() {
        for (raw, text) in [
            ("5m", "5m0s"),
            ("10m", "10m0s"),
            ("1h30m", "1h30m0s"),
            ("1.5s", "1.5s"),
            ("250ms", "250ms"),
            ("2h", "2h0m0s"),
            ("1m0.5s", "1m0.5s"),
            ("1500us", "1.5ms"),
            ("0", "0s"),
            ("12ns", "12ns"),
        ] {
            assert_eq!(format_duration(parse_duration(raw).unwrap()), text, "{raw}");
        }
        for bad in ["", "5", "m", "1x", "-5m", "1..2s"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
    }
}
