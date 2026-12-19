//! What the search box takes: words of a name, and filters (`type:drawable size:>1mb in:levels offset:0x1f0000`,
//! `/pattern/`).

/// A search, taken apart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// What names must contain.
    pub text: String,
    /// What names must match, as typed between slashes.
    pub pattern: Option<String>,
    /// What the type must contain.
    pub type_name: Option<String>,
    /// What the archive's path must contain.
    pub archive: Option<String>,
    /// Bytes once inflated, at least and at most.
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Offsets in the archive, from and to.
    pub min_offset: Option<u64>,
    pub max_offset: Option<u64>,
    /// Only resources without a name.
    pub unnamed: bool,
}

/// `4096`, `0x1000`, `1.5mb`.
fn number(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase();
    if let Some(hex) = text.strip_prefix("0x") {
        return u64::from_str_radix(hex, 16).ok();
    }
    let (digits, unit) = match text.find(|c: char| c.is_ascii_alphabetic()) {
        Some(at) => text.split_at(at),
        None => (text.as_str(), ""),
    };
    let scale = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let value: f64 = digits.parse().ok()?;
    (value >= 0.0).then_some((value * scale) as u64)
}

/// `>x`, `<x`, `a..b`, or `x` alone (exactly).
fn range(text: &str) -> Option<(Option<u64>, Option<u64>)> {
    if let Some(min) = text.strip_prefix('>') {
        return Some((Some(number(min)?), None));
    }
    if let Some(max) = text.strip_prefix('<') {
        return Some((None, Some(number(max)?)));
    }
    if let Some((min, max)) = text.split_once("..") {
        return Some((Some(number(min)?), Some(number(max)?)));
    }
    let exact = number(text)?;
    Some((Some(exact), Some(exact)))
}

impl Query {
    /// Takes `text` apart; what is not a filter is part of the name.
    pub fn parse(text: &str) -> Self {
        let mut query = Self::default();
        let text = text.trim();
        if let Some(pattern) = text.strip_prefix('/').and_then(|rest| rest.strip_suffix('/'))
            && !pattern.is_empty()
        {
            query.pattern = Some(pattern.to_owned());
            return query;
        }
        let mut words = Vec::new();
        for word in text.split_whitespace() {
            let Some((key, value)) = word.split_once(':').filter(|(_, value)| !value.is_empty()) else {
                words.push(word);
                continue;
            };
            match key.to_lowercase().as_str() {
                // `type:texture_dictionary`: a type's words, joined.
                "type" => query.type_name = Some(value.replace(['_', '-'], " ")),
                "in" | "archive" => query.archive = Some(value.to_owned()),
                "is" if value.eq_ignore_ascii_case("unnamed") => query.unnamed = true,
                "size" if range(value).is_some() => (query.min_size, query.max_size) = range(value).unwrap_or_default(),
                "offset" if range(value).is_some() => {
                    (query.min_offset, query.max_offset) = range(value).unwrap_or_default();
                }
                _ => words.push(word),
            }
        }
        query.text = words.join(" ");
        query
    }

    /// Nothing to look for.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_are_the_name() {
        let query = Query::parse("  park bench ");
        assert_eq!(query.text, "park bench");
        assert!(Query::parse(" ").is_empty());
    }

    #[test]
    fn filters_are_taken_out_of_the_name() {
        let query = Query::parse("car type:texture_dictionary size:>1.5mb in:levels offset:0x10..0x20");
        assert_eq!(query.text, "car");
        assert_eq!(query.type_name.as_deref(), Some("texture dictionary"));
        assert_eq!((query.min_size, query.max_size), (Some(1_572_864), None));
        assert_eq!(query.archive.as_deref(), Some("levels"));
        assert_eq!((query.min_offset, query.max_offset), (Some(16), Some(32)));
        assert!(Query::parse("is:unnamed").unnamed);
    }

    #[test]
    fn what_is_not_a_filter_stays_text() {
        assert_eq!(Query::parse("size:big foo:bar").text, "size:big foo:bar");
        assert_eq!(Query::parse("/^prop_.*_01$/").pattern.as_deref(), Some("^prop_.*_01$"));
        assert_eq!(Query::parse("//").text, "//");
    }
}
