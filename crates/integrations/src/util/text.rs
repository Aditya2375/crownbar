use std::borrow::Cow;

/// `text` cut to at most `max` characters, the last of them an ellipsis.
pub fn ellipsize(text: &str, max: usize) -> Cow<'_, str> {
    match text.char_indices().nth(max.saturating_sub(1)) {
        Some((end, _)) if text[end..].chars().nth(1).is_some() => {
            Cow::Owned(format!("{}…", text[..end].trim_end()))
        }
        _ => Cow::Borrowed(text),
    }
}

/// Words a gist leaves out.
const ARTICLES: [&str; 3] = ["a", "an", "the"];
/// Words that start a new part of a sentence, where a gist may stop.
const JOINERS: [&str; 14] = [
    "and", "or", "to", "in", "of", "for", "with", "from", "on", "at", "by", "into", "then", "so",
];
/// A gist stops at a joiner only after this many words.
const GIST_MIN_WORDS: usize = 2;

/// The first `count` words of `text` that tell what it is about: without
/// articles, stopped at a joining word once there are enough words, and
/// without the punctuation the cut leaves at the end.
pub fn gist(text: &str, count: usize) -> String {
    let mut words: Vec<&str> = Vec::with_capacity(count);
    for word in text.split_whitespace() {
        let lower = word.to_ascii_lowercase();
        if words.len() >= GIST_MIN_WORDS && JOINERS.contains(&lower.as_str()) {
            break;
        }
        if !ARTICLES.contains(&lower.as_str()) {
            words.push(word);
        }
        if words.len() == count {
            break;
        }
    }
    words
        .join(" ")
        .trim_end_matches([',', ';', ':', '.', '-'])
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_long_text_is_cut() {
        assert_eq!(ellipsize("bar.rs", 8), "bar.rs");
        assert_eq!(ellipsize("12345678", 8), "12345678");
        assert_eq!(ellipsize("123456789", 8), "1234567…");
        assert_eq!(ellipsize("ab  cdefghij", 5), "ab…");
    }

    #[test]
    fn a_gist_keeps_the_words_that_tell_what_it_is_about() {
        assert_eq!(
            gist("Read  island model and UI code", 3),
            "Read island model"
        );
        assert_eq!(gist("Add summary to agent tool events", 3), "Add summary");
        assert_eq!(gist("Run the bar's unit tests", 3), "Run bar's unit");
        assert_eq!(gist("List files in current directory", 3), "List files");
        assert_eq!(gist("Fix lints, then build", 3), "Fix lints");
        assert_eq!(gist("Go to sleep", 3), "Go to sleep");
        assert_eq!(gist("Build", 3), "Build");
    }
}
