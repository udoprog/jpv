/// Break up glossary into terms we want to have searchable.
///
/// Such as `to read, to write (something)` => `["to", "to read", "to", "to
/// write", "something", "to write (something)"]`.
pub(super) fn analyze(input: &str) -> AnalyzeGlossary<'_> {
    AnalyzeGlossary {
        input: input.trim(),
        base: 0,
        parens: vec![],
        o: 0,
    }
}

pub(super) struct AnalyzeGlossary<'a> {
    input: &'a str,
    base: usize,
    parens: Vec<usize>,
    o: usize,
}

impl AnalyzeGlossary<'_> {
    fn c(&self) -> Option<char> {
        self.input.get(self.o..)?.chars().next()
    }

    fn step(&mut self) {
        if let Some(c) = self.c() {
            self.o = self.o.saturating_add(c.len_utf8());
        }
    }

    fn space(&mut self) {
        while matches!(self.c(), Some(' ')) {
            self.step();
        }
    }

    fn until_term(&mut self) {
        while !matches!(self.c(), None | Some(' ' | ')' | ',')) {
            self.step();
        }
    }
}

impl<'a> Iterator for AnalyzeGlossary<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.space();

            match self.c()? {
                ',' => {
                    self.step();

                    if self.parens.is_empty() {
                        self.space();
                        self.base = self.o;
                    }
                }
                '(' => {
                    self.step();
                    self.parens.push(self.o);
                }
                ')' => {
                    self.step();
                    self.parens.pop();
                    let start = self.parens.last().copied().unwrap_or(self.base);
                    return self.input.get(start..self.o);
                }
                _ => {
                    self.until_term();
                    let start = self.parens.last().copied().unwrap_or(self.base);
                    return self.input.get(start..self.o);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic() {
        assert_eq!(
            analyze("to read, to look (something (very) cool) sometimes").collect::<Vec<_>>(),
            vec![
                "to",
                "to read",
                "to",
                "to look",
                "something",
                "very",
                "something (very)",
                "something (very) cool",
                "to look (something (very) cool)",
                "to look (something (very) cool) sometimes"
            ]
        );
    }

    #[test]
    fn test_nul() {
        // Bounded, so that an iterator which never ends fails the test.
        let terms = |input| analyze(input).take(8).collect::<Vec<_>>();

        assert_eq!(terms("\0"), ["\0"]);
        assert_eq!(terms("a\0b"), ["a\0b"]);
        assert_eq!(terms("to read\0"), ["to", "to read\0"]);
    }
}
