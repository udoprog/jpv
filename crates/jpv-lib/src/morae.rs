use crate::kana;

/// Construct an iterator over morae in the given input.
pub fn iter(input: &str) -> Morae<'_> {
    Morae { input }
}

/// Iterate over morae.
pub struct Morae<'a> {
    input: &'a str,
}

impl<'a> Iterator for Morae<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        let mut it = self.input.char_indices();

        let (_, a) = it.next()?;
        let mut end = it.offset();

        if (kana::is_hiragana_upper(a) || kana::is_katakana_upper(a))
            && it
                .next()
                .is_some_and(|(_, b)| kana::is_hiragana_lower(b) || kana::is_katakana_lower(b))
        {
            end = it.offset();
        }

        let (head, tail) = self.input.split_at_checked(end)?;
        self.input = tail;
        Some(head)
    }
}

#[test]
fn count_morae() {
    let input = "ひらがな";
    let morae: Vec<_> = iter(input).collect();
    assert_eq!(morae, vec!["ひ", "ら", "が", "な"]);

    let input = "とうきょう";
    let morae: Vec<_> = iter(input).collect();
    assert_eq!(morae, vec!["と", "う", "きょ", "う"]);

    let input = "モーラ";
    let morae: Vec<_> = iter(input).collect();
    assert_eq!(morae, vec!["モ", "ー", "ラ"]);

    for input in ["ふぁ", "ファ", "くゎ", "クヮ"] {
        assert_eq!(iter(input).collect::<Vec<_>>(), [input]);
    }
}
