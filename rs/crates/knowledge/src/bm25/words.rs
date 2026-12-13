//! The query and every passage must use identical case folding and word boundaries.
/// Lower-cased words of letters and digits.
#[must_use]
pub fn tokens(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for_each_word(text, |word| words.push(word.to_owned()));
    words
}

/// Gives each word of a text, in lower case, to `take`. A search reads millions of words, so the memory of one is used for the next.
pub(super) fn for_each_word(text: &str, mut take: impl FnMut(&str)) {
    let mut lower = String::new();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        if word.is_ascii() {
            lower.clear();
            lower.push_str(word);
            lower.make_ascii_lowercase();
            take(&lower);
        } else {
            take(&word.to_lowercase());
        }
    }
}

/// The words of a text, each once and in order.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let mut words = tokens(text);
    words.sort_unstable();
    words.dedup();
    words
}
