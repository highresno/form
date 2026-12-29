//! EVERY word he sees. Code names on the left, English on the right; a name in the code never changes when a word
//! here does. What is not in the list is shown as it is: names from files are his own.

const LIST: &str = include_str!("labels.txt");

/// The words for a code name, such as `mask.edge_wear`.
pub fn label(code: &str) -> &str {
    find(code).unwrap_or(code)
}

pub fn find(code: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        LIST.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(a, b)| (a.trim(), b.trim()))
            .collect()
    });
    table.get(code).copied()
}

/// With what it is about first: `of("mask", "dust")`. A name that is not there is shown as it is.
pub fn of(family: &str, name: &str) -> String {
    find(&format!("{family}.{name}")).unwrap_or(name).to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_word_is_there_once_and_english() {
        let mut seen = std::collections::HashSet::new();
        for line in super::LIST.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((code, words)) = line.split_once('=') else { unreachable!("{line}") };
            assert!(seen.insert(code.trim()), "{code} is there twice");
            assert!(!words.trim().is_empty(), "{code} is empty");
            assert!(words.is_ascii() || words.chars().all(|c| !"æøåÆØÅ".contains(c)), "{words}");
        }
    }
}
