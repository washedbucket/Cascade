//! Instant answers: bangs, a calculator and unit conversion.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Answer {
    pub kind: &'static str,
    pub title: String,
    pub body: String,
}

pub const BANGS: &[(&str, &str, &str)] = &[
    ("w", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"),
    ("wtr", "Wikipedia (Türkçe)", "https://tr.wikipedia.org/w/index.php?search=%s"),
    ("wikt", "Wiktionary", "https://en.wiktionary.org/w/index.php?search=%s"),
    ("g", "Google", "https://www.google.com/search?q=%s"),
    ("b", "Bing", "https://www.bing.com/search?q=%s"),
    ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s"),
    ("sp", "Startpage", "https://www.startpage.com/do/search?q=%s"),
    ("yt", "YouTube", "https://www.youtube.com/results?search_query=%s"),
    ("gh", "GitHub", "https://github.com/search?q=%s"),
    ("so", "Stack Overflow", "https://stackoverflow.com/search?q=%s"),
    ("mdn", "MDN", "https://developer.mozilla.org/search?q=%s"),
    ("rs", "Rust docs", "https://doc.rust-lang.org/std/?search=%s"),
    ("crates", "crates.io", "https://crates.io/search?q=%s"),
    ("npm", "npm", "https://www.npmjs.com/search?q=%s"),
    ("pypi", "PyPI", "https://pypi.org/search/?q=%s"),
    ("hf", "Hugging Face", "https://huggingface.co/search/full-text?q=%s"),
    ("arxiv", "arXiv", "https://arxiv.org/a/search?query=%s"),
    ("scholar", "Google Scholar", "https://scholar.google.com/scholar?q=%s"),
    ("osm", "OpenStreetMap", "https://www.openstreetmap.org/search?query=%s"),
    ("maps", "Google Maps", "https://www.google.com/maps/search/%s"),
    ("r", "Reddit", "https://www.reddit.com/search/?q=%s"),
    ("hn", "Hacker News", "https://hn.algolia.com/?q=%s"),
    ("imdb", "IMDb", "https://www.imdb.com/find/?q=%s"),
    ("a", "Amazon", "https://www.amazon.com/s?k=%s"),
    ("ebay", "eBay", "https://www.ebay.com/sch/i.html?_nkw=%s"),
    ("tr", "Translate", "https://translate.google.com/?sl=auto&tl=en&text=%s"),
    ("deepl", "DeepL", "https://www.deepl.com/translator#auto/en/%s"),
    ("tdk", "TDK Sözlük", "https://sozluk.gov.tr/?kelime=%s"),
    ("eksi", "Ekşi Sözlük", "https://eksisozluk.com/?q=%s"),
    ("archive", "Wayback Machine", "https://web.archive.org/web/*/%s"),
    ("wa", "Wolfram|Alpha", "https://www.wolframalpha.com/input?i=%s"),
    ("mojeek", "Mojeek", "https://www.mojeek.com/search?q=%s"),
];

fn encode(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

pub fn bang(text: &str, extra: &[(String, String, String)]) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (at, key) = words
        .iter()
        .enumerate()
        .find_map(|(i, w)| w.strip_prefix('!').filter(|k| !k.is_empty()).map(|k| (i, k.to_ascii_lowercase())))?;
    let rest: Vec<&str> = words.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, w)| *w).collect();
    let query = rest.join(" ");
    let target = extra
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, _, t)| t.as_str())
        .or_else(|| BANGS.iter().find(|(k, _, _)| *k == key).map(|(_, _, t)| *t))?;
    let url = target.replace("%s", &encode(&query));
    url.starts_with("https://").then_some(url)
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    depth: usize,
    _text: &'a str,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn skip(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.skip();
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        let mut value = self.term()?;
        loop {
            if self.eat('+') {
                value += self.term()?;
            } else if self.eat('-') {
                value -= self.term()?;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Some(value)
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.eat('*') || self.eat('×') {
                value *= self.power()?;
            } else if self.eat('/') || self.eat('÷') {
                value /= self.power()?;
            } else if self.eat('%') {
                value %= self.power()?;
            } else {
                break;
            }
        }
        Some(value)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.eat('^') {
            return Some(base.powf(self.power()?));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        if self.eat('-') {
            return Some(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        let value = self.atom()?;
        if self.eat('!') {
            if value < 0.0 || value > 170.0 || value.fract() != 0.0 {
                return None;
            }
            return Some((1..=value as u64).map(|n| n as f64).product());
        }
        Some(value)
    }

    fn atom(&mut self) -> Option<f64> {
        self.skip();
        if self.eat('(') {
            let value = self.expr()?;
            return self.eat(')').then_some(value);
        }
        let start = self.at;
        if self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
            while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.' || c == '_') {
                self.at += 1;
            }
            if self.peek().is_some_and(|c| c == 'e' || c == 'E')
                && self.chars.get(self.at + 1).is_some_and(|c| c.is_ascii_digit() || *c == '-' || *c == '+')
            {
                self.at += 2;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    self.at += 1;
                }
            }
            return self.chars[start..self.at].iter().filter(|c| **c != '_').collect::<String>().parse().ok();
        }
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at].iter().collect::<String>().to_ascii_lowercase();
        match name.as_str() {
            "pi" => Some(std::f64::consts::PI),
            "e" => Some(std::f64::consts::E),
            "tau" => Some(std::f64::consts::TAU),
            "" => None,
            f => {
                if !self.eat('(') {
                    return None;
                }
                let x = self.expr()?;
                if !self.eat(')') {
                    return None;
                }
                Some(match f {
                    "sqrt" => x.sqrt(),
                    "cbrt" => x.cbrt(),
                    "abs" => x.abs(),
                    "sin" => x.sin(),
                    "cos" => x.cos(),
                    "tan" => x.tan(),
                    "asin" => x.asin(),
                    "acos" => x.acos(),
                    "atan" => x.atan(),
                    "ln" => x.ln(),
                    "log" | "log10" => x.log10(),
                    "log2" => x.log2(),
                    "exp" => x.exp(),
                    "round" => x.round(),
                    "floor" => x.floor(),
                    "ceil" => x.ceil(),
                    _ => return None,
                })
            }
        }
    }
}

fn number(value: f64) -> String {
    if value.is_nan() || value.is_infinite() {
        return value.to_string();
    }
    if value != 0.0 && (value.abs() >= 1e15 || value.abs() < 1e-6) {
        return format!("{value:e}");
    }
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    let (whole, frac) =
        text.split_once('.').map(|(w, f)| (w.to_string(), Some(f.to_string()))).unwrap_or((text.clone(), None));
    let negative = whole.starts_with('-');
    let digits: Vec<char> = whole.trim_start_matches('-').chars().collect();
    let mut grouped = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(*c);
    }
    format!("{}{grouped}{}", if negative { "-" } else { "" }, frac.map(|f| format!(".{f}")).unwrap_or_default())
}

pub fn calculate(text: &str) -> Option<f64> {
    let trimmed = text.trim().trim_end_matches('=').trim();
    if trimmed.len() > 200 || !trimmed.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if !trimmed.chars().any(|c| "+-*/^%()!×÷".contains(c) || c.is_ascii_alphabetic()) {
        return None;
    }
    let mut parser = Parser { chars: trimmed.chars().collect(), at: 0, depth: 0, _text: trimmed };
    let value = parser.expr()?;
    parser.skip();
    (parser.at == parser.chars.len() && value.is_finite()).then_some(value)
}

const UNITS: &[(&str, &str, f64)] = &[
    ("mm", "length", 0.001),
    ("millimeter", "length", 0.001),
    ("cm", "length", 0.01),
    ("centimeter", "length", 0.01),
    ("m", "length", 1.0),
    ("meter", "length", 1.0),
    ("metre", "length", 1.0),
    ("km", "length", 1000.0),
    ("kilometer", "length", 1000.0),
    ("in", "length", 0.0254),
    ("inch", "length", 0.0254),
    ("inches", "length", 0.0254),
    ("ft", "length", 0.3048),
    ("foot", "length", 0.3048),
    ("feet", "length", 0.3048),
    ("yd", "length", 0.9144),
    ("yard", "length", 0.9144),
    ("mi", "length", 1609.344),
    ("mile", "length", 1609.344),
    ("miles", "length", 1609.344),
    ("nmi", "length", 1852.0),
    ("mg", "mass", 0.000001),
    ("g", "mass", 0.001),
    ("gram", "mass", 0.001),
    ("kg", "mass", 1.0),
    ("kilogram", "mass", 1.0),
    ("t", "mass", 1000.0),
    ("ton", "mass", 1000.0),
    ("oz", "mass", 0.028349523125),
    ("ounce", "mass", 0.028349523125),
    ("lb", "mass", 0.45359237),
    ("lbs", "mass", 0.45359237),
    ("pound", "mass", 0.45359237),
    ("st", "mass", 6.35029318),
    ("ml", "volume", 0.001),
    ("l", "volume", 1.0),
    ("liter", "volume", 1.0),
    ("litre", "volume", 1.0),
    ("cup", "volume", 0.2365882365),
    ("floz", "volume", 0.0295735295625),
    ("gal", "volume", 3.785411784),
    ("gallon", "volume", 3.785411784),
    ("pt", "volume", 0.473176473),
    ("qt", "volume", 0.946352946),
    ("m3", "volume", 1000.0),
    ("kmh", "speed", 1.0 / 3.6),
    ("km/h", "speed", 1.0 / 3.6),
    ("mph", "speed", 0.44704),
    ("m/s", "speed", 1.0),
    ("knot", "speed", 0.514444),
    ("knots", "speed", 0.514444),
    ("b", "data", 1.0),
    ("byte", "data", 1.0),
    ("kb", "data", 1000.0),
    ("mb", "data", 1e6),
    ("gb", "data", 1e9),
    ("tb", "data", 1e12),
    ("kib", "data", 1024.0),
    ("mib", "data", 1048576.0),
    ("gib", "data", 1073741824.0),
    ("tib", "data", 1099511627776.0),
    ("s", "time", 1.0),
    ("sec", "time", 1.0),
    ("second", "time", 1.0),
    ("seconds", "time", 1.0),
    ("min", "time", 60.0),
    ("minute", "time", 60.0),
    ("minutes", "time", 60.0),
    ("h", "time", 3600.0),
    ("hr", "time", 3600.0),
    ("hour", "time", 3600.0),
    ("hours", "time", 3600.0),
    ("day", "time", 86400.0),
    ("days", "time", 86400.0),
    ("week", "time", 604800.0),
    ("weeks", "time", 604800.0),
    ("year", "time", 31557600.0),
    ("years", "time", 31557600.0),
    ("m2", "area", 1.0),
    ("km2", "area", 1e6),
    ("ha", "area", 10000.0),
    ("hectare", "area", 10000.0),
    ("acre", "area", 4046.8564224),
    ("acres", "area", 4046.8564224),
    ("ft2", "area", 0.09290304),
    ("sqft", "area", 0.09290304),
    ("j", "energy", 1.0),
    ("kj", "energy", 1000.0),
    ("cal", "energy", 4.184),
    ("kcal", "energy", 4184.0),
    ("wh", "energy", 3600.0),
    ("kwh", "energy", 3.6e6),
];

fn unit(name: &str) -> Option<(&'static str, &'static str, f64)> {
    let name = name.trim().trim_end_matches('.').to_lowercase();
    let singular = name.strip_suffix('s').filter(|s| s.len() > 2).unwrap_or(&name).to_string();
    UNITS.iter().find(|(n, _, _)| *n == name || *n == singular).map(|(n, k, f)| (*n, *k, *f))
}

/// The unit's name as shown after a number: abbreviations stay as they are, whole words take a plural unless the
/// number is one.
fn shown_unit(name: &str, value: f64) -> String {
    if name.len() <= 3 || value == 1.0 {
        return name.to_string();
    }
    match name {
        "foot" => "feet".into(),
        "inch" => "inches".into(),
        _ if name.ends_with('s') || name.ends_with('x') || name.ends_with("ch") || name.ends_with("sh") => {
            format!("{name}es")
        }
        _ => format!("{name}s"),
    }
}

fn temperature(name: &str) -> Option<char> {
    match name.trim().to_lowercase().trim_start_matches('°') {
        "c" | "celsius" => Some('C'),
        "f" | "fahrenheit" => Some('F'),
        "k" | "kelvin" => Some('K'),
        _ => None,
    }
}

pub fn convert(text: &str) -> Option<Answer> {
    let lower = text.trim().to_lowercase();
    let (left, right) =
        [" to ", " in ", " into ", " = ", " kaç ", " -> "].iter().find_map(|sep| lower.split_once(sep))?;
    let left = left.trim();
    let split = left.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',' || c == '-' || c == ' '))?;
    let amount: f64 = left[..split].trim().replace(',', ".").parse().ok()?;
    let from = left[split..].trim();
    let to = right.trim();
    if let (Some(a), Some(b)) = (temperature(from), temperature(to)) {
        let kelvin = match a {
            'C' => amount + 273.15,
            'F' => (amount - 32.0) * 5.0 / 9.0 + 273.15,
            _ => amount,
        };
        let value = match b {
            'C' => kelvin - 273.15,
            'F' => (kelvin - 273.15) * 9.0 / 5.0 + 32.0,
            _ => kelvin,
        };
        return Some(Answer {
            kind: "convert",
            title: format!("{} °{a} =", number(amount)),
            body: format!(
                "{} {}",
                number((value * 100.0).round() / 100.0),
                if b == 'K' { "K".to_string() } else { format!("°{b}") }
            ),
        });
    }
    let (fname, fkind, ffactor) = unit(from)?;
    let (tname, tkind, tfactor) = unit(to)?;
    if fkind != tkind {
        return None;
    }
    let value = amount * ffactor / tfactor;
    let shown = if value.abs() >= 1.0 { (value * 10000.0).round() / 10000.0 } else { value };
    Some(Answer {
        kind: "convert",
        title: format!("{} {} =", number(amount), shown_unit(fname, amount)),
        body: format!("{} {}", number(shown), shown_unit(tname, shown)),
    })
}

fn random_u64() -> u64 {
    extras::vault::random_bytes::<8>().map(u64::from_le_bytes).unwrap_or(4)
}

fn date(text: &str) -> Option<chrono::NaiveDate> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("today") || t == "bugün" {
        return Some(chrono::Local::now().date_naive());
    }
    ["%Y-%m-%d", "%d.%m.%Y", "%d/%m/%Y", "%m/%d/%Y"].iter().find_map(|f| chrono::NaiveDate::parse_from_str(t, f).ok())
}

pub fn instant(text: &str) -> Option<Answer> {
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    if let Some(value) = calculate(trimmed) {
        return Some(Answer { kind: "calculator", title: format!("{trimmed} ="), body: number(value) });
    }
    if let Some(answer) = convert(trimmed) {
        return Some(answer);
    }
    if lower == "uuid" || lower == "guid" {
        let bytes = extras::vault::random_bytes::<16>().ok()?;
        let mut b = bytes;
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
        return Some(Answer {
            kind: "uuid",
            title: "A random UUID".into(),
            body: format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]),
        });
    }
    if lower == "password" || lower.starts_with("password ") || lower == "şifre" {
        let length = lower.split_whitespace().nth(1).and_then(|n| n.parse().ok()).unwrap_or(20);
        let generated = extras::password::generate_password(length, true).ok()?;
        return Some(Answer {
            kind: "password",
            title: "A strong password made on this computer".into(),
            body: generated.to_string(),
        });
    }
    if let Some(rest) = lower.strip_prefix("random").or_else(|| lower.strip_prefix("rastgele")) {
        let nums: Vec<i64> =
            rest.split(|c: char| !c.is_ascii_digit() && c != '-').filter_map(|n| n.parse().ok()).collect();
        let (lo, hi) = match nums.as_slice() {
            [a, b, ..] => ((*a).min(*b), (*a).max(*b)),
            [a] => (1, (*a).max(1)),
            _ => (1, 100),
        };
        let span = (hi - lo + 1) as u64;
        let value = lo + (random_u64() % span.max(1)) as i64;
        return Some(Answer {
            kind: "random",
            title: format!("A random number from {lo} to {hi}"),
            body: value.to_string(),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("base64 ") {
        return Some(Answer {
            kind: "base64",
            title: "Base64".into(),
            body: extras::encoding::base64(rest.as_bytes()),
        });
    }
    if let Some(rest) = trimmed.strip_prefix("unbase64 ").or_else(|| trimmed.strip_prefix("base64decode ")) {
        let bytes = extras::encoding::base64_decode(rest.trim()).ok()?;
        return Some(Answer {
            kind: "base64",
            title: "Decoded Base64".into(),
            body: String::from_utf8_lossy(&bytes).into_owned(),
        });
    }
    if trimmed.len() == 7 && trimmed.starts_with('#') && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        let v = u32::from_str_radix(&trimmed[1..], 16).ok()?;
        let (r, g, b) = ((v >> 16) & 255, (v >> 8) & 255, v & 255);
        return Some(Answer { kind: "color", title: trimmed.to_uppercase(), body: format!("rgb({r}, {g}, {b})") });
    }
    if let Some((a, b)) = lower
        .split_once(" until ")
        .or_else(|| lower.split_once(" between ").and_then(|(_, rest)| rest.split_once(" and ")))
    {
        let (from, to) = (date(if a.starts_with("days") { "today" } else { a })?, date(b)?);
        let days = (to - from).num_days();
        return Some(Answer { kind: "date", title: format!("From {from} to {to}"), body: format!("{days} days") });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_expressions() {
        assert_eq!(calculate("2+3*4"), Some(14.0));
        assert_eq!(calculate("(1+2)^2"), Some(9.0));
        assert_eq!(calculate("sqrt(16) + 5!"), Some(124.0));
        assert!(calculate("hello world").is_none());
        assert!(calculate("2024").is_none());
        assert_eq!(number(1234567.5), "1,234,567.5");
    }

    #[test]
    fn converts_units_and_temperature() {
        assert_eq!(convert("10 km to miles").unwrap().body, "6.2137 miles");
        assert_eq!(convert("100 f to c").unwrap().body, "37.78 °C");
        assert!(convert("10 kg to km").is_none());
    }

    #[test]
    fn finds_bangs_anywhere() {
        assert_eq!(
            bang("!w rust language", &[]).as_deref(),
            Some("https://en.wikipedia.org/w/index.php?search=rust+language")
        );
        assert_eq!(bang("tokio !gh", &[]).as_deref(), Some("https://github.com/search?q=tokio"));
        assert!(bang("no bang here", &[]).is_none());
    }
}
