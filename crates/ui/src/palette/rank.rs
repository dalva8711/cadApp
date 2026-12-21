//! Ranking for the command palette (design-system.md section 10.11; task 2.30). Pure: no GPUI.
//!
//! A query is matched against a title and its keywords, case-insensitively, in five ways, best
//! first: the whole text, a prefix, the start of a later word, a substring, and (titles only) a
//! subsequence ("zfit" finds "Zoom to fit"). Each way has a base score for titles and a lower one
//! for keywords: title whole, prefix, word start and substring score 1000, 900, 800 and 700;
//! keyword whole or prefix, word start and substring score 600, 550 and 500; a title subsequence
//! scores 400. So a title match beats any keyword match of the same kind, and every title match
//! beats every keyword match except a title that matches only as a scattered subsequence, which
//! a keyword match beats because a loose subsequence is the weakest evidence there is. Within one
//! kind, shorter text wins (a closer match, worth less than one step between kinds), and equal
//! scores keep the registry order, so the list never reshuffles between keystrokes of equal
//! quality.

/// One searchable entry: the title and the extra search terms.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    /// The text shown.
    pub title: &'a str,
    /// Extra terms that also find it, counting less than the title.
    pub keywords: &'a [&'a str],
}

/// How a query matched a piece of text, best first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    /// A scattered subsequence (titles only).
    Subsequence,
    /// Contained somewhere in the text.
    Substring,
    /// Starts a later word.
    WordStart,
    /// Starts the text.
    Prefix,
    /// Is the whole text.
    Whole,
}

/// The smallest gap between two base scores; the closeness penalty stays below this so it can
/// never lift a match over a better kind.
const TIER: u32 = 50;
/// The most the closeness penalty can take off a score.
const MAX_PENALTY: u32 = TIER - 1;

/// Lower-cases, turns the ellipsis of "Settings…" into a space and collapses runs of whitespace
/// (so "Settings…" folds to "settings").
#[must_use]
pub fn fold(text: &str) -> String {
    text.to_lowercase()
        .replace('…', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// How `query` matches `text`, and how many characters of slack the match has (0 is the
/// tightest). Both are expected to be folded. An empty query matches nothing here.
fn match_kind(query: &str, text: &str, allow_subsequence: bool) -> Option<(Kind, usize)> {
    if query.is_empty() {
        return None;
    }
    let qlen = query.chars().count();
    let tlen = text.chars().count();
    if text == query {
        return Some((Kind::Whole, 0));
    }
    if text.starts_with(query) {
        return Some((Kind::Prefix, tlen.saturating_sub(qlen)));
    }
    let mut prev_alnum = false;
    for (i, c) in text.char_indices() {
        if !prev_alnum && i > 0 && text[i..].starts_with(query) {
            return Some((Kind::WordStart, tlen.saturating_sub(qlen)));
        }
        prev_alnum = c.is_alphanumeric();
    }
    if text.contains(query) {
        return Some((Kind::Substring, tlen.saturating_sub(qlen)));
    }
    if allow_subsequence {
        let mut wanted = query.chars().peekable();
        let (mut first, mut last) = (None, 0);
        for (n, c) in text.chars().enumerate() {
            if wanted.peek() == Some(&c) {
                first.get_or_insert(n);
                last = n;
                wanted.next();
            }
        }
        if wanted.peek().is_none() {
            let span = last + 1 - first.unwrap_or(0);
            return Some((Kind::Subsequence, span.saturating_sub(qlen)));
        }
    }
    None
}

/// The base score of a kind in a title or in a keyword.
const fn base(kind: Kind, in_title: bool) -> u32 {
    match (kind, in_title) {
        (Kind::Whole, true) => 1000,
        (Kind::Prefix, true) => 900,
        (Kind::WordStart, true) => 800,
        (Kind::Substring, true) => 700,
        (Kind::Whole | Kind::Prefix, false) => 600,
        (Kind::WordStart, false) => 550,
        (Kind::Substring, false) => 500,
        (Kind::Subsequence, _) => 400,
    }
}

fn penalty(slack: usize) -> u32 {
    u32::try_from(slack).map_or(MAX_PENALTY, |s| s.min(MAX_PENALTY))
}

/// The score of an entry for a query (higher is better), or `None` if it doesn't match. An empty
/// query (after folding) matches everything with score 0.
#[must_use]
pub fn score(query: &str, entry: &Entry<'_>) -> Option<u32> {
    score_folded(&fold(query), entry)
}

/// [`score`] for a query that is already [`fold`]ed.
fn score_folded(query: &str, entry: &Entry<'_>) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let title = fold(entry.title);
    let mut best = match_kind(query, &title, true).map(|(k, s)| base(k, true) - penalty(s));
    for keyword in entry.keywords {
        let keyword = fold(keyword);
        if let Some((k, s)) = match_kind(query, &keyword, false) {
            let candidate = base(k, false) - penalty(s);
            best = Some(best.map_or(candidate, |b| b.max(candidate)));
        }
    }
    best
}

/// The indices of the entries that match `query`, best first; equal scores keep their order in
/// `entries`. An empty query returns every index in order.
#[must_use]
pub fn rank(query: &str, entries: &[Entry<'_>]) -> Vec<usize> {
    let query = fold(query);
    let mut scored: Vec<(usize, u32)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score_folded(&query, e).map(|s| (i, s)))
        .collect();
    // Stable: equal scores stay in registry order.
    scored.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
    scored.into_iter().map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn e<'a>(title: &'a str, keywords: &'a [&'a str]) -> Entry<'a> {
        Entry { title, keywords }
    }

    fn titles<'a>(query: &str, entries: &[Entry<'a>]) -> Vec<&'a str> {
        rank(query, entries)
            .into_iter()
            .map(|i| entries[i].title)
            .collect()
    }

    #[test]
    fn empty_query_keeps_registry_order() {
        let entries = [e("Zoom to fit", &[]), e("Dark", &[]), e("Light", &[])];
        assert_eq!(rank("", &entries), [0, 1, 2]);
        assert_eq!(rank("   ", &entries), [0, 1, 2]);
    }

    #[test]
    fn kinds_rank_whole_prefix_word_substring_subsequence() {
        let entries = [
            e("Zoom to fit", &[]),
            e("Refit", &[]),
            e("Zoom to fit now", &[]),
            e("Fit", &[]),
            e("Fitting", &[]),
            e("Find it", &[]),
        ];
        assert_eq!(
            titles("fit", &entries),
            [
                "Fit",
                "Fitting",
                "Zoom to fit",
                "Zoom to fit now",
                "Refit",
                "Find it"
            ]
        );
    }

    #[test]
    fn prefix_and_word_start_beat_subsequence() {
        // "fn" is a subsequence of "Focus next region" only; "ne" starts a word in one title and
        // is a loose subsequence of the other.
        let entries = [e("Open several", &[]), e("Zoom to new view", &[])];
        assert_eq!(titles("ne", &entries), ["Zoom to new view", "Open several"]);
        let entries = [e("Toggle sidebar", &[]), e("Focus next region", &[])];
        assert_eq!(titles("fn", &entries), ["Focus next region"]);
    }

    #[test]
    fn subsequence_finds_initials_and_skips() {
        let entries = [e("Zoom to fit", &[]), e("Dark", &[])];
        assert_eq!(titles("zfit", &entries), ["Zoom to fit"]);
        assert_eq!(titles("ztf", &entries), ["Zoom to fit"]);
        assert_eq!(titles("xyz", &entries), Vec::<&str>::new());
    }

    #[test]
    fn keywords_count_less_than_titles_of_the_same_kind() {
        let entries = [
            e("Appearance", &["theme"]),
            e("Dark", &["theme", "dark mode"]),
            e("Theme settings", &[]),
        ];
        // Title prefix beats keyword whole match, whatever the registry order.
        assert_eq!(
            titles("theme", &entries),
            ["Theme settings", "Appearance", "Dark"]
        );
    }

    #[test]
    fn a_keyword_beats_a_loose_subsequence_of_a_title() {
        let entries = [e("Move to one dark entry", &[]), e("Dark", &["dk"])];
        assert_eq!(titles("dk", &entries), ["Dark", "Move to one dark entry"]);
    }

    #[test]
    fn closer_matches_win_inside_a_kind_and_ties_keep_order() {
        let entries = [e("Light mode", &[]), e("Light", &[]), e("Lightning", &[])];
        assert_eq!(titles("li", &entries), ["Light", "Lightning", "Light mode"]);
        let entries = [e("Alpha", &[]), e("Alpbe", &[])];
        assert_eq!(titles("al", &entries), ["Alpha", "Alpbe"]);
        let entries = [e("Alpbe", &[]), e("Alpha", &[])];
        assert_eq!(titles("al", &entries), ["Alpbe", "Alpha"]);
    }

    #[test]
    fn case_whitespace_and_ellipsis_are_ignored() {
        let entries = [e("Settings…", &[]), e("Export as STL…", &[])];
        assert_eq!(titles("  SETTINGS ", &entries), ["Settings…"]);
        assert_eq!(titles("settings", &entries), ["Settings…"]);
        assert_eq!(titles("as   stl", &entries), ["Export as STL…"]);
        assert_eq!(fold("Export as STL…"), "export as stl");
    }

    #[test]
    fn dark_finds_the_dark_theme_first_in_the_real_names() {
        let entries = [
            e(
                "Match system",
                &["theme", "appearance", "automatic", "system"],
            ),
            e("Light", &["theme", "appearance", "light mode"]),
            e("Dark", &["theme", "appearance", "dark mode"]),
            e(
                "Toggle sidebar",
                &["panel", "history", "bodies", "show", "hide"],
            ),
        ];
        assert_eq!(titles("dark", &entries).first(), Some(&"Dark"));
    }

    #[test]
    fn non_ascii_and_odd_input_do_not_panic() {
        let entries = [e("Café ☕", &["ß", "İ"]), e("", &[""])];
        for q in ["é", "ß", "İ", "☕", "ǅ", "\u{0}", "a\u{301}", "…", "  "] {
            let _ = rank(q, &entries);
        }
    }

    proptest! {
        #[test]
        fn rank_returns_unique_valid_indices(
            query in ".{0,8}",
            titles in proptest::collection::vec(".{0,12}", 0..8),
        ) {
            let entries: Vec<Entry<'_>> =
                titles.iter().map(|t| Entry { title: t, keywords: &[] }).collect();
            let r = rank(&query, &entries);
            let mut seen = std::collections::HashSet::new();
            for i in &r {
                prop_assert!(*i < entries.len());
                prop_assert!(seen.insert(*i));
            }
            if fold(&query).is_empty() {
                prop_assert_eq!(r, (0..entries.len()).collect::<Vec<_>>());
            }
        }

        #[test]
        fn a_title_always_matches_itself_best(
            title in "[a-z]{1,6}( [a-z]{1,6}){0,2}",
            others in proptest::collection::vec("[a-z]{1,8}", 0..6),
        ) {
            let mut all: Vec<String> = others;
            all.push(title.clone());
            let entries: Vec<Entry<'_>> =
                all.iter().map(|t| Entry { title: t, keywords: &[] }).collect();
            let r = rank(&title, &entries);
            let best = r.first().copied().expect("the title matches itself");
            // Something that is the same text wins (the first of equals, by order).
            prop_assert_eq!(&all[best], &title);
        }

        #[test]
        fn prefixes_outrank_subsequence_only_matches(q in "[a-z]{2,4}") {
            let prefix_title = format!("{q}x");
            // Same letters spread out with a separator no query contains: a subsequence, and
            // not a substring.
            let spread = q.chars().map(String::from).collect::<Vec<_>>().join("_");
            let entries = [
                Entry { title: &spread, keywords: &[] },
                Entry { title: &prefix_title, keywords: &[] },
            ];
            prop_assert_eq!(rank(&q, &entries), vec![1, 0]);
        }

        #[test]
        fn word_starts_outrank_subsequence_only_matches(q in "[a-z]{2,4}") {
            let word_title = format!("zz {q}");
            let spread = q.chars().map(String::from).collect::<Vec<_>>().join("_");
            let entries = [
                Entry { title: &spread, keywords: &[] },
                Entry { title: &word_title, keywords: &[] },
            ];
            prop_assert_eq!(rank(&q, &entries), vec![1, 0]);
        }

        #[test]
        fn title_prefix_outranks_the_same_keyword(q in "[a-z]{2,5}") {
            let title = format!("{q}ing");
            let kw = [q.as_str()];
            let entries = [
                Entry { title: "#", keywords: &kw },
                Entry { title: &title, keywords: &[] },
            ];
            prop_assert_eq!(rank(&q, &entries), vec![1, 0]);
        }
    }
}
