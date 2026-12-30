use crate::workspace::Workspace;
use anyhow::{Result, ensure};
use regex::Regex;
use rust_stemmers::{Algorithm, Stemmer};
use std::{cmp::Reverse, ops::Range, sync::LazyLock};
use unicode_segmentation::UnicodeSegmentation;

const MAX_CLAIMS: usize = 300;
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:[$€£]\s*[-+−]?|[-+−][$€£]?)?(?:(?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.[0-9]+)?|\.[0-9]+)(?:\s*%)?|[\p{L}]+(?:['’][\p{L}]+)*").unwrap()
});
static LIST_MARKER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[•*>+#-]+|\d{1,3}[.)])\s+").unwrap());

#[derive(Debug)]
pub struct Claim {
    pub answer: usize,
    pub line: usize,
    pub ordinal: usize,
    span: Range<usize>,
    terms: Vec<String>,
    pub numbers: Vec<String>,
    pub negation: Option<String>,
}

impl Claim {
    pub fn excerpt<'a>(&self, doc: &'a Workspace) -> &'a str {
        &doc.answers[self.answer].text[self.span.clone()]
    }

    pub fn line_parts<'a>(&self, doc: &'a Workspace) -> (&'a str, &'a str, &'a str) {
        let original = &doc.answers[self.answer].text;
        let before = original[..self.span.start]
            .rsplit('\n')
            .next()
            .unwrap_or_default();
        let after = original[self.span.end..]
            .split('\n')
            .next()
            .unwrap_or_default()
            .trim_end_matches('\r');
        (before, self.excerpt(doc), after)
    }

    pub fn cues(&self) -> String {
        let mut text = match &self.negation {
            Some(cue) => format!("Negation: {cue}"),
            None => "No negation cue".into(),
        };
        if !self.numbers.is_empty() {
            text.push_str("  ·  Values: ");
            text.push_str(&self.numbers.join(", "));
        }
        text
    }
}

fn unit(token: &str) -> Option<&str> {
    Some(match token {
        "percent" | "pct" => "%",
        "dollars" | "dollar" | "usd" => "$",
        "euros" | "euro" | "eur" => "€",
        "pounds" | "pound" | "gbp" => "£",
        "hours" | "hour" | "hrs" | "hr" => "h",
        "minutes" | "minute" | "mins" => "min",
        "seconds" | "second" | "secs" | "sec" | "s" => "s",
        "years" => "year",
        "days" => "day",
        "weeks" => "week",
        "months" => "month",
        "kilometers" | "kilometres" => "km",
        "miles" | "mile" => "mi",
        "year" | "day" | "week" | "month" | "h" | "min" | "ms" | "km" | "mi" | "kg" | "lb"
        | "gb" | "tb" | "mb" | "kb" | "million" | "billion" | "thousand" => token,
        _ => return None,
    })
}

fn quantity(token: &str, suffix: Option<&str>) -> String {
    let digits: String = token
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let (integer, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
    let integer = integer.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let mut value = String::new();
    if token.contains(['-', '−']) && (!integer.is_empty() || !fraction.is_empty()) {
        value.push('-');
    }
    for symbol in ["$", "£", "€"] {
        if token.contains(symbol) || suffix == Some(symbol) {
            value.push_str(symbol);
        }
    }
    value.push_str(if integer.is_empty() { "0" } else { integer });
    if !fraction.is_empty() {
        value.push('.');
        value.push_str(fraction);
    }
    if token.contains('%') || suffix == Some("%") {
        value.push('%');
    }
    if let Some(s) = suffix
        && !matches!(s, "$" | "£" | "€" | "%")
    {
        value.push(' ');
        value.push_str(s);
    }
    value
}

fn filler(token: &str) -> bool {
    matches!(
        token,
        "a" | "an"
            | "the"
            | "to"
            | "of"
            | "at"
            | "by"
            | "in"
            | "on"
            | "it"
            | "its"
            | "it's"
            | "are"
            | "was"
            | "were"
            | "is"
            | "be"
            | "being"
            | "been"
            | "has"
            | "have"
            | "had"
            | "does"
            | "did"
            | "do"
            | "will"
            | "would"
            | "can"
            | "could"
            | "with"
            | "for"
            | "and"
            | "or"
            | "that"
            | "this"
            | "there"
            | "these"
            | "from"
            | "you"
            | "as"
            | "now"
    )
}

fn describe(text: &str, claim: &mut Claim, stemmer: &Stemmer) {
    let lower = text.to_lowercase().replace('’', "'");
    let tokens: Vec<_> = TOKENS.find_iter(&lower).map(|m| m.as_str()).collect();
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        let next = tokens.get(i + 1).copied();
        i += 1;
        if token.bytes().any(|b| b.is_ascii_digit()) {
            let suffix = next.and_then(unit);
            claim.numbers.push(quantity(token, suffix));
            i += usize::from(suffix.is_some());
        } else if token == "not" && next == Some("only") {
            i += 1;
        } else if matches!(
            token,
            "not" | "no" | "never" | "none" | "neither" | "nor" | "without" | "cannot"
        ) || token.ends_with("n't")
        {
            claim.negation.get_or_insert_with(|| token.to_owned());
        } else if !filler(token) {
            claim.terms.push(stemmer.stem(token).into_owned());
        }
    }
    if claim.terms.is_empty() && claim.numbers.is_empty() && !tokens.is_empty() {
        claim.terms.push(tokens.join(" "));
    }
    claim.terms.sort_unstable();
    claim.terms.dedup();
}

fn extract(doc: &Workspace, answer: usize, stemmer: &Stemmer) -> Result<Vec<Claim>> {
    let input = &doc.answers[answer];
    let mut claims = Vec::new();
    let mut line_start = 0;
    for (index, line) in input.text.split_inclusive('\n').enumerate() {
        let trimmed = line.trim_start();
        let body = &trimmed[LIST_MARKER.find(trimmed).map_or(0, |m| m.end())..];
        let mut offset = line_start + line.len() - body.len();
        for part in body
            .split_sentence_bounds()
            .flat_map(|s| s.split_inclusive(';'))
        {
            let excerpt = part.trim();
            let start = offset + part.len() - part.trim_start().len();
            offset += part.len();
            if !excerpt.contains(char::is_alphanumeric) {
                continue;
            }
            ensure!(
                claims.len() < MAX_CLAIMS,
                "“{}” exceeds {MAX_CLAIMS} claims. Compare a shorter excerpt.",
                input.label
            );
            let mut claim = Claim {
                answer,
                line: index + 1,
                ordinal: claims.len() + 1,
                span: start..start + excerpt.len(),
                terms: Vec::new(),
                numbers: Vec::new(),
                negation: None,
            };
            describe(excerpt, &mut claim, stemmer);
            claims.push(claim);
        }
        line_start += line.len();
    }
    ensure!(
        !claims.is_empty(),
        "“{}” has no readable claims.",
        input.label
    );
    Ok(claims)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Values {
    Same,
    Absent,
    Different,
}

#[derive(Debug)]
pub struct Row {
    pub claims: Vec<Claim>,
    pub values: Values,
    pub polarity: bool,
    pub shared: bool,
    pub anchors: String,
}

impl Row {
    fn finish(claims: Vec<Claim>) -> Self {
        let first = &claims[0];
        let mut values = Values::Same;
        if let Some(example) = claims.iter().find(|c| !c.numbers.is_empty()) {
            if claims
                .iter()
                .any(|c| !c.numbers.is_empty() && c.numbers != example.numbers)
            {
                values = Values::Different;
            } else if claims.iter().any(|c| c.numbers.is_empty()) {
                values = Values::Absent;
            }
        }
        let polarity = claims
            .iter()
            .any(|c| c.negation.is_some() != first.negation.is_some());
        let shared = claims.len() > 1
            && !polarity
            && values == Values::Same
            && claims.iter().all(|c| first.terms == c.terms);
        let anchors = first
            .terms
            .iter()
            .filter(|s| claims.iter().all(|c| c.terms.binary_search(s).is_ok()))
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        Self {
            claims,
            values,
            polarity,
            shared,
            anchors,
        }
    }

    pub fn get(&self, answer: usize) -> Option<&Claim> {
        self.claims.iter().find(|c| c.answer == answer)
    }

    pub fn label(&self) -> &'static str {
        match (self.values, self.polarity) {
            (Values::Different, true) => "Numbers + negation",
            (Values::Absent, true) => "Omission + negation",
            (Values::Different, false) => "Different numbers",
            (Values::Absent, false) => "Number absent",
            (_, true) => "Negation",
            _ if self.claims.len() == 1 => "Unique",
            _ if self.shared => "Shared wording",
            _ => "Related wording",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Numbers,
    Negation,
    Unique,
    Missing,
    Shared,
    Related,
}

impl Filter {
    pub const LIST: [Self; 7] = [
        Self::All,
        Self::Numbers,
        Self::Negation,
        Self::Unique,
        Self::Missing,
        Self::Shared,
        Self::Related,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Numbers => "Numbers",
            Self::Negation => "Negation",
            Self::Unique => "Unique",
            Self::Missing => "Missing",
            Self::Shared => "Shared",
            Self::Related => "Related",
        }
    }

    pub fn includes(self, row: &Row, total: usize) -> bool {
        match self {
            Self::All => true,
            Self::Numbers => row.values != Values::Same,
            Self::Negation => row.polarity,
            Self::Unique => row.claims.len() == 1,
            Self::Missing => row.claims.len() < total,
            Self::Shared => row.shared,
            Self::Related => {
                row.claims.len() > 1 && !row.shared && row.values == Values::Same && !row.polarity
            }
        }
    }
}

fn affinity(a: &Claim, b: &Claim) -> Option<(usize, bool, bool)> {
    let denominator = a.terms.len() + b.terms.len();
    let score = if a.terms == b.terms {
        1000
    } else {
        let common = a
            .terms
            .iter()
            .filter(|s| b.terms.binary_search(s).is_ok())
            .count();
        if common < 2 || common * 2000 < 650 * denominator {
            return None;
        }
        common * 2000 / denominator
    };
    Some((
        score,
        a.numbers == b.numbers,
        a.negation.is_some() == b.negation.is_some(),
    ))
}

pub fn compare(doc: &Workspace) -> Result<Vec<Row>> {
    doc.validate()?;
    let stemmer = Stemmer::create(Algorithm::English);
    let mut groups: Vec<Vec<Claim>> = Vec::new();
    for answer in 0..doc.answers.len() {
        let claims = extract(doc, answer, &stemmer)?;
        let mut candidates = Vec::new();
        // Anchor to the first excerpt, never a chain of increasingly loose paraphrases.
        for (ri, group) in groups.iter().enumerate() {
            for (ci, claim) in claims.iter().enumerate() {
                if let Some(score) = affinity(&group[0], claim) {
                    candidates.push((Reverse(score), ri, ci));
                }
            }
        }
        candidates.sort_unstable();
        let mut slots: Vec<_> = claims.into_iter().map(Some).collect();
        for (_, ri, ci) in candidates {
            if groups[ri].last().unwrap().answer != answer
                && let Some(claim) = slots[ci].take()
            {
                groups[ri].push(claim);
            }
        }
        groups.extend(slots.into_iter().flatten().map(|claim| vec![claim]));
    }
    Ok(groups.into_iter().map(Row::finish).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Answer;

    fn answers(examples: &[&str]) -> Workspace {
        let mut doc = Workspace::default();
        doc.answers = examples
            .iter()
            .enumerate()
            .map(|(i, text)| Answer {
                label: format!("Source {i}"),
                text: text.to_string(),
            })
            .collect();
        doc
    }

    #[test]
    fn reordered_claims_keep_verbatim_line_references_and_multiple_flags() {
        let doc = answers(&[
            "1. The museum opens at 9.\r\n2. Dogs are allowed.\r\n3. Admission costs $15.50.\r\nThe café serves lunch.",
            "Admission costs $12.50. Dogs aren’t allowed.\nThe museum opens at 9.",
            "Dogs are allowed. Admission does not cost $15.50.",
        ]);
        let rows = compare(&doc).unwrap();
        assert_eq!(rows.len(), 4);
        assert!(rows[0].shared && Filter::Missing.includes(&rows[0], 3));
        assert!(rows[0].get(2).is_none());
        assert_eq!(
            rows[1].get(1).unwrap().excerpt(&doc),
            "Dogs aren’t allowed."
        );
        assert_eq!(
            rows[1].get(1).unwrap().line_parts(&doc),
            ("Admission costs $12.50. ", "Dogs aren’t allowed.", "")
        );
        assert_eq!(rows[1].get(0).unwrap().line, 2);
        assert!(rows[1].polarity);
        assert_eq!(rows[2].values, Values::Different);
        assert!(rows[2].polarity);
        assert_eq!(rows[3].claims.len(), 1);
        assert_eq!(rows[3].claims[0].excerpt(&doc), "The café serves lunch.");
    }

    #[test]
    fn formatted_numbers_compare_by_value_without_rounding_or_ignoring_units() {
        let doc = answers(&[
            "Visitor capacity: 1,200.0.\nThe fee rose by 2.50%.\nBattery life: 12 hours.\nThe water level is -0.2.",
            "Visitor capacity: 1200.\nThe fee rose by 2.5 percent.\nBattery life: 12 minutes.\nWater level is 0.2.",
        ]);
        let rows = compare(&doc).unwrap();
        assert_eq!(rows.len(), 4);
        assert!(rows[0].shared && rows[1].shared);
        assert_eq!(rows[2].values, Values::Different);
        assert_eq!(rows[3].values, Values::Different);
    }

    #[test]
    fn one_common_word_is_not_an_alignment_and_omission_is_not_a_contradiction() {
        let doc = answers(&[
            "Dogs are allowed.\nTickets cost $10.\nTour buses operate daily.",
            "Cats are not allowed.\nTickets cost money.\nTour buses operate on weekdays.",
        ]);
        let rows = compare(&doc).unwrap();
        assert_eq!(rows[0].claims.len(), 1);
        assert_eq!(rows[1].values, Values::Absent);
        assert!(Filter::Related.includes(&rows[2], 2));
        assert!(!rows.iter().any(|r| r.polarity));
    }

    #[test]
    fn repetitions_align_one_to_one_preferring_equal_values() {
        let doc = answers(&["Train fare: 10; train fare: 15.", "Train fare: 15."]);
        let rows = compare(&doc).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].claims.len(), 1);
        assert!(rows[1].shared);
    }

    #[test]
    fn explicit_currency_names_and_leading_decimal_points_are_not_conflicts() {
        let doc = answers(&[
            "Bus fare: $ 0.50. Discount: 5 %.",
            "Bus fare: .5 dollars. Discount: 5%.",
        ]);
        let rows = compare(&doc).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.shared));
    }
}
