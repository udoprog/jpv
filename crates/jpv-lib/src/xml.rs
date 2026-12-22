//! Decoding of XML text, which `xmlparser` leaves as it is written.

use bumpalo::Bump;

/// Decode character references and the entities predefined by XML in `text`,
/// storing the result in `arena` if it differs.
///
/// Other entities, such as `&n;` in JMdict, are left as they are.
pub(crate) fn decode<'a>(arena: &'a Bump, text: &'a str) -> &'a str {
    let mut output = String::new();
    let mut rest = text;

    while let Some((head, tail)) = rest.split_once('&') {
        output.push_str(head);

        if let Some((c, tail)) = reference(tail) {
            output.push(c);
            rest = tail;
        } else {
            output.push('&');
            rest = tail;
        }
    }

    if rest.len() == text.len() {
        return text;
    }

    output.push_str(rest);

    if output == text {
        return text;
    }

    arena.alloc_str(&output)
}

/// Decode the reference at the start of `text`, following its `&`.
fn reference(text: &str) -> Option<(char, &str)> {
    let (name, tail) = text.split_once(';')?;

    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        name => {
            let number = name.strip_prefix('#')?;

            let number = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };

            char::from_u32(number.ok()?)?
        }
    };

    Some((c, tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_references() {
        let arena = Bump::new();

        for (text, expected) in [
            ("R&amp;D", "R&D"),
            ("&lt;a&gt; &quot;b&quot; &apos;c&apos;", "<a> \"b\" 'c'"),
            ("&#38;&#x26;&#x732B;", "&&猫"),
            // Decoded only once.
            ("&amp;lt;", "&lt;"),
        ] {
            assert_eq!(decode(&arena, text), expected);
        }
    }

    #[test]
    fn keeps_other_text() {
        let arena = Bump::new();

        for text in [
            "",
            "猫",
            "&n;",
            "&adj-i;",
            "&",
            "a & b; c",
            "&amp",
            "&#;",
            "&#x;",
            "&#xD800;",
            "&#99999999999;",
        ] {
            assert_eq!(decode(&arena, text), text);
        }

        assert_eq!(arena.allocated_bytes(), 0);
    }
}
