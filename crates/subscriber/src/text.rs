// Cuts a text to at most max characters and lends the cut part back, nothing is copied
// The cut always falls between two characters, so a long text with accents or emoji stays valid
pub fn truncate_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A text that fits is lent back whole
    #[test]
    fn short_text_is_unchanged() {
        assert_eq!(truncate_chars("abc", 5), "abc");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("", 3), "");
    }

    // A longer text is cut to the given number of characters
    #[test]
    fn long_text_is_cut() {
        assert_eq!(truncate_chars("abcdef", 3), "abc");
        assert_eq!(truncate_chars("abcdef", 0), "");
    }

    // Characters are counted, not bytes, so a multi byte character is never split
    #[test]
    fn multi_byte_characters_are_not_split() {
        assert_eq!(truncate_chars("éééé", 2), "éé");
        assert_eq!(truncate_chars("a😀b", 2), "a😀");
    }

    // The cut part points into the original text
    #[test]
    fn cut_text_is_borrowed() {
        let text = "hello world";
        let cut = truncate_chars(text, 5);

        assert!(std::ptr::eq(cut.as_ptr(), text.as_ptr()));
    }
}
