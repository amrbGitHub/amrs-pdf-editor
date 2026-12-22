//! "Find private info": suggests what to redact.
//!
//! Rules only, all on this computer. Numbers with check digits (cards, SINs,
//! IBANs) are verified. Names are found next to labels such as "Surname:",
//! and then everywhere else in the document. The result is a list to review:
//! no detector finds everything.

use crate::geometry::ViewRect;
use crate::layout::{ocr_lines, text_lines, Line};
use crate::ocr::Ocr;
use crate::redact::Redaction;
use crate::render::Renderer;
use crate::Result;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Name,
    BirthDate,
    Id,
    PassportCode,
    GovernmentNumber,
    Card,
    BankAccount,
    Email,
    Phone,
    Address,
    Date,
}

impl Kind {
    pub const ALL: [Kind; 11] = [
        Kind::Name,
        Kind::BirthDate,
        Kind::Id,
        Kind::PassportCode,
        Kind::GovernmentNumber,
        Kind::Card,
        Kind::BankAccount,
        Kind::Email,
        Kind::Phone,
        Kind::Address,
        Kind::Date,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Name => "Names",
            Kind::BirthDate => "Birth dates",
            Kind::Id => "Document and ID numbers",
            Kind::PassportCode => "Passport code lines",
            Kind::GovernmentNumber => "Social insurance / security numbers",
            Kind::Card => "Card numbers",
            Kind::BankAccount => "Bank accounts",
            Kind::Email => "Email addresses",
            Kind::Phone => "Phone numbers",
            Kind::Address => "Addresses",
            Kind::Date => "Other dates",
        }
    }

    /// Short name used on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Name => "names",
            Kind::BirthDate => "birth-dates",
            Kind::Id => "ids",
            Kind::PassportCode => "passport-codes",
            Kind::GovernmentNumber => "government",
            Kind::Card => "cards",
            Kind::BankAccount => "bank",
            Kind::Email => "emails",
            Kind::Phone => "phones",
            Kind::Address => "addresses",
            Kind::Date => "dates",
        }
    }

    /// Ordinary dates are usually harmless, so they start unticked.
    pub fn on_by_default(self) -> bool {
        self != Kind::Date
    }
}

/// Something that looks private.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub page: usize,
    pub kind: Kind,
    pub text: String,
    pub rect: ViewRect,
}

impl Finding {
    /// The area to black out, with a small margin.
    pub fn redaction(&self) -> Redaction {
        let r = self.rect;
        Redaction { page: self.page, rect: ViewRect::new(r.x - 1.5, r.y - 1.0, r.w + 3.0, r.h + 2.0) }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// Pages holding pictures or unreadable text that OCR could not check.
    pub unchecked: Vec<usize>,
}

/// Search the whole document. Pages with pictures are also read with `ocr`.
/// `progress` is called with the number of pages done.
pub fn find(bytes: &[u8], ocr: Option<&Ocr>, progress: &dyn Fn(usize)) -> Result<Report> {
    let renderer = Renderer::new(bytes.to_vec())?;
    let mut report = Report::default();
    let mut lines: Vec<(usize, Vec<Line>)> = Vec::new();
    for page in 0..renderer.page_count() {
        let (text, needs_ocr) = text_lines(&renderer, page)?;
        lines.push((page, text));
        if needs_ocr {
            match ocr.map(|o| ocr_lines(&renderer, page, o)) {
                Some(Ok(l)) => lines.push((page, l)),
                _ => report.unchecked.push(page),
            }
        }
        progress(page + 1);
    }
    report.findings = find_in(&lines);
    Ok(report)
}

macro_rules! re {
    ($s:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new($s).expect("valid pattern"))
    }};
}

const MONTH: &str = r"(?:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";

fn date_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(&format!(
            r"(?i)\b(?:(?:19|20)\d\d[-/. ](?:0?[1-9]|1[0-2])[-/. ](?:0?[1-9]|[12]\d|3[01])|(?:0?[1-9]|[12]\d|3[01])[-/.](?:0?[1-9]|[12]\d|3[01])[-/.](?:(?:19|20)\d\d|\d\d)|(?:0?[1-9]|[12]\d|3[01])(?:st|nd|rd|th)?[-/. ]{{1,2}}{MONTH}\.?,?[-/. ]{{1,2}}(?:(?:19|20)\d\d|\d\d)|{MONTH}\.? (?:0?[1-9]|[12]\d|3[01])(?:st|nd|rd|th)?,? (?:19|20)\d\d)\b"
        ))
        .expect("valid pattern")
    })
}

/// Labels whose value sits after them on the line, or right below.
fn labels() -> [(Kind, &'static Regex, &'static Regex); 5] {
    [
        (
            Kind::BirthDate,
            re!(r"(?i)\b(?:date of birth|birth ?date|d\.?o\.?b\b\.?|born(?: on)?|date de naissance)"),
            date_re(),
        ),
        (
            Kind::GovernmentNumber,
            re!(r"(?i)\b(?:social (?:insurance|security)(?: (?:number|no\.?))?|(?:SIN|SSN)\b(?: (?:number|no\.?))?)"),
            re!(r"\d{3}[- ]?\d{2,3}[- ]?\d{3,4}\b"),
        ),
        (
            Kind::Id,
            re!(r"(?i)\b(?:(?:passport|licen[cs]e|permit|document|visa|identity card|id card|health card|national id|client|customer|member|employee|student|patient|policy|application|file|case|account|card|certificate|tax|reference|registration)(?:/travel document)? ?(?:number|num\b|no\b|nr\b|id\b|#)|UCI\b|passport\b|ID ?(?:number|no\b|#))"),
            re!(r"[A-Za-z0-9][A-Za-z0-9-]*(?: [A-Z0-9-]*\d[A-Z0-9-]*)*"),
        ),
        (
            Kind::Address,
            re!(r"(?i)\b(?:(?:home|mailing|residential|street|postal|billing|current|permanent)? ?address(?: line \d)?|adresse)"),
            re!(r"[^\t]*\p{L}[^\t]*"),
        ),
        (
            Kind::Name,
            re!(r"(?i)\b(?:(?:full|first|last|middle|given|family|maiden|legal|preferred|applicant'?s?|client|customer|patient|employee|student|spouse'?s?|mother'?s?|father'?s?|account holder|cardholder)(?: (?:full|first|last|given|family))? names?(?:\(s\))?|surname(?:\(s\))?|nom|prénoms?|name(?:\(s\))?|signed by|prepared for)"),
            re!(r"[\p{L}][\p{L}'’.\-]*(?:,? [\p{L}][\p{L}'’.\-]*){0,5}"),
        ),
    ]
}

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn luhn(s: &str) -> bool {
    let d = digits(s);
    let sum: u32 = d.iter().rev().enumerate().map(|(i, &v)| if i % 2 == 0 { v } else if v > 4 { v * 2 - 9 } else { v * 2 }).sum();
    !d.is_empty() && d.iter().any(|v| *v != 0) && sum % 10 == 0
}

fn iban(s: &str) -> bool {
    let c: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&c.len()) || !c.is_ascii() {
        return false;
    }
    let rem = c[4..].chars().chain(c[..4].chars()).filter_map(|c| c.to_digit(36)).fold(0u32, |r, v| if v > 9 { (r * 100 + v) % 97 } else { (r * 10 + v) % 97 });
    rem == 1
}

/// Passport or ID card code line, e.g. `P<UTOERIKSSON<<ANNA<MARIA<<<<`.
fn is_code_line(s: &str) -> bool {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let fill = t.chars().filter(|c| matches!(c, '<' | '«' | '‹')).count();
    let odd = t.chars().filter(|c| !(c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '<' | '«' | '‹'))).count();
    t.chars().count() >= 24 && fill >= 3 && odd * 10 <= t.chars().count()
}

type Test = fn(&str) -> bool;

/// Things recognisable without a label, most specific first.
fn patterns() -> [(Kind, &'static Regex, Test); 9] {
    [
        (Kind::Email, re!(r"(?i)\b[a-z0-9._%+\-]+ ?@ ?[a-z0-9\-]+(?:\.[a-z0-9\-]+)*\.[a-z]{2,}\b"), |_| true),
        (Kind::BankAccount, re!(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b"), iban),
        (Kind::Card, re!(r"\b[2-6]\d{3}[ -]?\d{4}[ -]?\d{4}[ -]?\d{1,4}(?:[ -]?\d{3})?\b|\b3[47]\d{2}[ -]?\d{6}[ -]?\d{5}\b"), |s| {
            (13..=19).contains(&digits(s).len()) && luhn(s)
        }),
        (Kind::GovernmentNumber, re!(r"\b\d{3}([- ])\d{3}[- ]\d{3}\b"), luhn),
        (Kind::GovernmentNumber, re!(r"\b\d{3}-\d{2}-\d{4}\b"), |s| {
            !(s.starts_with("000") || s.starts_with("666") || s.starts_with('9') || &s[4..6] == "00" || s.ends_with("0000"))
        }),
        (Kind::Phone, re!(r"(?:\+?\b1[ .-]?)?(?:\([2-9]\d{2}\) ?|\b[2-9]\d{2}[ .-])[2-9]\d{2}[ .-]\d{4}\b(?: ?(?:x|ext\.?) ?\d{1,5}\b)?"), |_| true),
        (Kind::Phone, re!(r"\+\d{1,3}(?:[ .-]?\(?\d{1,4}\)?){2,6}\b"), |s| (8..=15).contains(&digits(s).len())),
        (
            Kind::Address,
            re!(r"(?i)\b\d{1,6}[a-z]?(?:-\d{1,6})? (?:[\p{L}0-9.'’\-]+ ){1,4}(?:street|st|avenue|ave|road|rd|boulevard|blvd|drive|dr|lane|ln|court|crt|ct|crescent|cres|way|place|pl|terrace|circle|cir|parkway|pkwy|highway|hwy|trail)\b\.?(?: (?:north|south|east|west|[nsew]{1,2})\b\.?)?(?:,? (?:apt|apartment|unit|suite|ste|#)\.? ?[a-z0-9\-]+)?"),
            |_| true,
        ),
        (
            Kind::Address,
            re!(r"\b[ABCEGHJ-NPRSTVXY]\d[ABCEGHJ-NPRSTV-Z][ -]?\d[ABCEGHJ-NPRSTV-Z]\d\b|\b(?:A[KLRZ]|C[AOT]|D[CE]|FL|GA|HI|I[ADLN]|K[SY]|LA|M[ADEINOST]|N[CDEHJMVY]|O[HKR]|PA|RI|S[CD]|T[NX]|UT|V[AT]|W[AIVY]) \d{5}(?:-\d{4})?\b"),
            |_| true,
        ),
    ]
}

/// Byte ranges already claimed on each line of a page.
struct Claims(Vec<Vec<std::ops::Range<usize>>>);

impl Claims {
    fn take(&mut self, line: usize, r: std::ops::Range<usize>) -> bool {
        if r.is_empty() || self.0[line].iter().any(|o| o.start < r.end && r.start < o.end) {
            return false;
        }
        self.0[line].push(r);
        true
    }
}

fn find_in(pages: &[(usize, Vec<Line>)]) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let mut claims: Vec<Claims> = pages.iter().map(|(_, l)| Claims(vec![Vec::new(); l.len()])).collect();
    let mut known: Vec<(Kind, String)> = Vec::new();

    for ((page, lines), claims) in pages.iter().zip(&mut claims) {
        let mut add = |i: usize, r: std::ops::Range<usize>, kind: Kind| -> Option<String> {
            let line = &lines[i];
            let text = line.text[r.clone()].trim().to_string();
            let rect = line.area(r.clone())?;
            claims.take(i, r).then(|| {
                out.push(Finding { page: *page, kind, text: text.clone(), rect });
                text
            })
        };
        for (i, l) in lines.iter().enumerate() {
            if is_code_line(&l.text) {
                add(i, 0..l.text.len(), Kind::PassportCode);
            }
        }
        for (kind, label, value) in labels() {
            for i in 0..lines.len() {
                for m in label.find_iter(&lines[i].text) {
                    let Some((j, r)) = labelled_value(lines, i, m.range(), kind, value) else { continue };
                    if let Some(t) = add(j, r, kind) {
                        if matches!(kind, Kind::Name | Kind::Id) {
                            known.push((kind, t));
                        }
                    }
                }
            }
        }
        for (kind, re, ok) in patterns() {
            for (i, l) in lines.iter().enumerate() {
                for m in re.find_iter(&l.text).filter(|m| ok(m.as_str())) {
                    add(i, m.range(), kind);
                }
            }
        }
    }

    // The same names and numbers wherever else they appear.
    known.extend(known.clone().into_iter().filter(|(k, t)| *k == Kind::Name && t.contains(' ')).flat_map(|(k, t)| {
        t.split([' ', ',']).filter(|w| w.chars().count() >= 4).map(|w| (k, w.to_string())).collect::<Vec<_>>()
    }));
    known.retain(|(_, t)| t.chars().count() >= 3);
    known.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.1.cmp(&b.1)));
    known.dedup();
    for (kind, t) in &known {
        // "will" is not "Will". (Scripts without capitals are fine.)
        let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(t))) else { continue };
        for ((page, lines), claims) in pages.iter().zip(&mut claims) {
            for (i, l) in lines.iter().enumerate() {
                for m in re.find_iter(&l.text).filter(|m| *kind != Kind::Name || !m.as_str().starts_with(char::is_lowercase)) {
                    if let Some(rect) = l.area(m.range()) {
                        if claims.take(i, m.range()) {
                            out.push(Finding { page: *page, kind: *kind, text: m.as_str().to_string(), rect });
                        }
                    }
                }
            }
        }
    }

    for ((page, lines), claims) in pages.iter().zip(&mut claims) {
        for (i, l) in lines.iter().enumerate() {
            for m in date_re().find_iter(&l.text) {
                if let Some(rect) = l.area(m.range()) {
                    if claims.take(i, m.range()) {
                        out.push(Finding { page: *page, kind: Kind::Date, text: m.as_str().to_string(), rect });
                    }
                }
            }
        }
    }

    // A page read both ways (text and OCR) reports most things twice.
    let mut unique: Vec<Finding> = Vec::new();
    for f in out {
        let twin = unique.iter().any(|u| u.page == f.page && covered(f.rect, u.rect) > 0.8);
        if !twin {
            unique.push(f);
        }
    }
    unique.sort_by(|a, b| (a.kind, a.page).cmp(&(b.kind, b.page)).then(a.rect.y.total_cmp(&b.rect.y)).then(a.rect.x.total_cmp(&b.rect.x)));
    unique
}

/// How much of `a` lies inside `b` (0 to 1).
fn covered(a: ViewRect, b: ViewRect) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (a.w * a.h).max(0.01) }
}

/// The value belonging to a label: later on the same line, or below it.
fn labelled_value(lines: &[Line], i: usize, label: std::ops::Range<usize>, kind: Kind, value: &Regex) -> Option<(usize, std::ops::Range<usize>)> {
    let text = &lines[i].text;
    if kind == Kind::Address && re!(r"(?i)\b(?:e-?mail|web|ip|internet|url) ?$").is_match(&text[..label.start]) {
        return None;
    }
    // "/ Nom" (second language) and "(as in passport)" may follow the label.
    let tail = re!(r"^(?: ?/ ?[\p{L}' ]{2,30}| ?\([^)]{1,40}\)|(?i: is))?[ ]?(?P<sep>[:#.]*)(?P<gap>\s*)").captures(&text[label.end..])?;
    let start = label.end + tail.get(0)?.end();
    let marked = !tail["sep"].is_empty() || tail["gap"].contains('\t');
    let rest = &text[start..];
    if !rest.trim().is_empty() {
        // "name" and "address" are everyday words, so want a colon or a gap.
        if !marked && matches!(kind, Kind::Name | Kind::Address) {
            return None;
        }
        // In "Surname [gap] Given name" the next piece is another label.
        let header = tail["gap"].contains('\t') && looks_like_label(rest.split('\t').next().unwrap_or(rest));
        if !header {
            let m = value.find(rest).filter(|m| rest[..m.start()].trim_matches([' ', '\t', ':', '-', '.', '#']).is_empty());
            if let Some(r) = m.and_then(|m| tidy(kind, rest, m.range())) {
                return Some((i, start + r.start..start + r.end));
            }
        }
        // Another label follows: this is a header row with values below it.
        if !tail["gap"].contains('\t') {
            return None;
        }
    } else if !marked && matches!(kind, Kind::Name | Kind::Address) && text[..label.start].trim_end().ends_with(|c: char| c.is_alphanumeric() || c == ',') && !text[..label.start].ends_with('\t') {
        return None; // the end of an ordinary sentence
    }
    // Below: the nearest line that starts under the label.
    let a = lines[i].area(label.clone())?;
    let mut best: Option<(f32, usize, std::ops::Range<usize>)> = None;
    for (j, l) in lines.iter().enumerate().filter(|(j, _)| *j != i) {
        let mut at = 0;
        for part in l.text.split('\t') {
            let range = at..at + part.len();
            at += part.len() + 1;
            let Some(b) = l.area(range.clone()) else { continue };
            let dy = b.y - a.y;
            if dy > a.h * 0.5 && dy < a.h * 2.8 && b.x < a.x + a.w && b.x > a.x - a.h && best.as_ref().is_none_or(|(d, ..)| dy < *d) {
                best = Some((dy, j, range));
            }
        }
    }
    let (_, j, range) = best?;
    let part = &lines[j].text[range.clone()];
    if part.contains(':') || (kind == Kind::Name && looks_like_label(part)) {
        return None;
    }
    let m = value.find(part).filter(|m| m.start() == 0)?;
    let r = tidy(kind, part, m.range())?;
    Some((j, range.start + r.start..range.start + r.end))
}

/// Form wording such as "Postal code" or "Country of residence".
fn looks_like_label(s: &str) -> bool {
    !s.chars().any(|c| c.is_ascii_digit())
        && re!(r"(?i)\b(?:names?|surname|number|code|country|date|address|city|town|province|state|telephone|phone|mobile|fax|e-?mail|sex|gender|nationality|citizenship|title|role|relationship|signature|occupation|status|type|language|passport|UCI|SIN|SSN)\b").is_match(s)
}

/// Trim a value and reject ones that can't be right.
fn tidy(kind: Kind, s: &str, r: std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
    let mut v = &s[r.clone()];
    if matches!(kind, Kind::Name | Kind::Address) {
        // Stop where the next label begins: "Name: Ana Diaz Date of birth: …".
        let next = labels().iter().filter_map(|(_, l, _)| l.find(v)).map(|m| m.start()).chain(re!(r"(?i)\b(?:date|nationality|sex|gender|phone|tel|telephone|e-?mail|passport|signature|title|age)\b").find(v).map(|m| m.start())).min();
        if let Some(n) = next {
            v = &v[..n];
        }
    }
    let v = v.trim_end_matches([' ', ',', '-', '.', '/']);
    let ok = match kind {
        Kind::Name => v.chars().filter(|c| c.is_alphabetic()).count() >= 2 && !v.starts_with(char::is_lowercase),
        Kind::Id => v.chars().filter(char::is_ascii_digit).count() >= 3 && v.len() >= 5 && !date_re().is_match(v),
        Kind::Address => v.chars().count() >= 4,
        Kind::GovernmentNumber => digits(v).len() == 9,
        _ => true,
    };
    ok.then(|| r.start..r.start + v.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Line> {
        text.lines()
            .enumerate()
            .map(|(n, t)| Line { text: t.into(), boxes: (0..t.chars().count()).map(|i| ViewRect::new(i as f32 * 6.0, n as f32 * 14.0, 6.0, 12.0)).collect() })
            .collect()
    }

    fn found(text: &str) -> Vec<(Kind, String)> {
        find_in(&[(0, lines(text))]).into_iter().map(|f| (f.kind, f.text)).collect()
    }

    fn one(text: &str) -> (Kind, String) {
        let f = found(text);
        assert_eq!(f.len(), 1, "{text:?} gave {f:?}");
        f[0].clone()
    }

    #[test]
    fn numbers_with_check_digits() {
        assert_eq!(one("Paid with 4111 1111 1111 1111 today"), (Kind::Card, "4111 1111 1111 1111".into()));
        assert_eq!(one("amex 378282246310005"), (Kind::Card, "378282246310005".into()));
        assert!(found("Tracking 4111 1111 1111 1112").is_empty());
        assert_eq!(one("046 454 286"), (Kind::GovernmentNumber, "046 454 286".into()));
        assert!(found("Part 046 454 287").is_empty());
        assert_eq!(one("SIN: 046454286"), (Kind::GovernmentNumber, "046454286".into()));
        assert_eq!(one("078-05-1120"), (Kind::GovernmentNumber, "078-05-1120".into()));
        assert_eq!(one("GB82 WEST 1234 5698 7654 32"), (Kind::BankAccount, "GB82 WEST 1234 5698 7654 32".into()));
        assert!(found("GB83 WEST 1234 5698 7654 32").is_empty());
    }

    #[test]
    fn contact_details() {
        assert_eq!(one("write to jane.doe+x@example.co.uk."), (Kind::Email, "jane.doe+x@example.co.uk".into()));
        assert_eq!(one("call (416) 555-0123 now"), (Kind::Phone, "(416) 555-0123".into()));
        assert_eq!(one("call +1 416-555-0123"), (Kind::Phone, "+1 416-555-0123".into()));
        assert_eq!(one("call +44 20 7946 0958"), (Kind::Phone, "+44 20 7946 0958".into()));
        assert_eq!(one("lives at 12 Maple Leaf Street, Unit 4"), (Kind::Address, "12 Maple Leaf Street, Unit 4".into()));
        assert_eq!(one("K1A 0B1"), (Kind::Address, "K1A 0B1".into()));
    }

    #[test]
    fn labels_beside_and_above() {
        assert_eq!(found("Surname: DOE\nGiven names: JANE MARIE"), [(Kind::Name, "DOE".into()), (Kind::Name, "JANE MARIE".into())]);
        assert_eq!(one("Date of birth: 14 MAR 1990"), (Kind::BirthDate, "14 MAR 1990".into()));
        assert_eq!(one("Passport number: NX4829173"), (Kind::Id, "NX4829173".into()));
        assert_eq!(one("Passport number\nNX4829173"), (Kind::Id, "NX4829173".into()));
        assert_eq!(one("Surname / Nom\nERIKSSON"), (Kind::Name, "ERIKSSON".into()));
        assert_eq!(one("Full name: Ana Diaz Nationality: Dutch"), (Kind::Name, "Ana Diaz".into()));
        assert_eq!(one("Expires 02 JUN 2034"), (Kind::Date, "02 JUN 2034".into()));
    }

    #[test]
    fn labels_side_by_side() {
        let f = found("Mailing address\tPostal code\n48 Hill Road\tB3H 4R2\n\n\nDate of birth (YYYY-MM-DD)\tPassport number\n1991-04-23                \tKX5520917\n\n\nEmail address\tCountry of residence\na@example.com\tCanada");
        let want = [(Kind::BirthDate, "1991-04-23"), (Kind::Id, "KX5520917"), (Kind::Email, "a@example.com"), (Kind::Address, "48 Hill Road"), (Kind::Address, "B3H 4R2")];
        assert_eq!(f, want.map(|(k, t)| (k, t.to_string())));
        assert_eq!(found("Name\tAna Diaz\nRole\tManager"), [(Kind::Name, "Ana Diaz".into())]);
    }

    #[test]
    fn known_names_are_found_again() {
        let f = found("Name: Omar Haddad\nThis letter confirms that Mr. Haddad and OMAR HADDAD are the same.");
        assert_eq!(f.iter().filter(|(k, _)| *k == Kind::Name).count(), 3, "{f:?}");
    }

    #[test]
    fn passport_code_lines() {
        let f = found("P<UTOERIKSSON<<ANNA<MARIA<<<<<<<<<<<<<<<<<<<\nL898902C36UTO7408122F1204159ZE184226B<<<<<10");
        assert_eq!(f.len(), 2);
        assert!(f.iter().all(|(k, _)| *k == Kind::PassportCode));
    }

    #[test]
    fn ordinary_text_is_left_alone() {
        for t in [
            "The file name must not contain spaces.",
            "Please enter your name and address.",
            "Section 4.2 covers 1500 units at 12.50 each.",
            "In case of doubt, see page 12 of the application.",
            "Order 100-200-3000 items",
            "Your passport must be valid for 6 months.",
        ] {
            let f = found(t);
            assert!(f.is_empty(), "{t:?} gave {f:?}");
        }
    }
}
