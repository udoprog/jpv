use std::ops::Range;

/// Helper to analyze a search query.
#[derive(Default)]
pub struct SearchQuery<'a> {
    pub phrases: Vec<&'a str>,
    pub phrase_ranges: Vec<Range<usize>>,
    pub entities: Vec<&'a str>,
}

/// Parse an input.
pub fn parse(input: &str) -> SearchQuery<'_> {
    SearchParser::new(input).parse()
}

struct SearchParser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> SearchParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.input.get(self.pos..)?.chars().next()
    }

    fn step(&mut self) {
        if let Some(c) = self.peek() {
            self.pos = self.pos.saturating_add(c.len_utf8());
        }
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.step();
        }
    }

    fn ident(&mut self) -> &'a str {
        fn is_ident(c: char) -> bool {
            c.is_ascii_alphanumeric() || c == '-'
        }

        let start = self.pos;

        while self.peek().is_some_and(is_ident) {
            self.step();
        }

        self.input.get(start..self.pos).unwrap_or_default()
    }

    fn phrase(&self, query: &mut SearchQuery<'a>, range: Range<usize>) {
        if let Some(phrase) = self.input.get(range.clone()) {
            query.phrase_ranges.push(range);
            query.phrases.push(phrase);
        }
    }

    fn parse(&mut self) -> SearchQuery<'a> {
        let mut query = SearchQuery::default();

        let mut start = None;
        let mut end = self.pos;

        while self.peek().is_some() {
            end = self.pos;

            self.ws();

            let Some(c) = self.peek() else {
                break;
            };

            match c {
                '#' => {
                    if let Some(start) = start.take() {
                        self.phrase(&mut query, start..end);
                    }

                    self.step();

                    // A tag which is still being typed has no name yet.
                    let entity = self.ident();

                    if !entity.is_empty() {
                        query.entities.push(entity);
                    }
                }
                ',' | '、' | '.' | '。' => {
                    if let Some(start) = start.take() {
                        self.phrase(&mut query, start..end);
                    }

                    self.step();
                }
                _ => {
                    if start.is_none() {
                        start = Some(self.pos);
                    }

                    self.step();
                    end = self.pos;
                }
            }
        }

        if let Some(start) = start.take() {
            self.phrase(&mut query, start..end);
        }

        query
    }
}

#[test]
fn test_parse() {
    let mut parser =
        SearchParser::new("\t\thello world #v5s first tail phrase*, , ,,, second tail phrase\n\n");
    let query = parser.parse();

    assert_eq!(query.entities.len(), 1);
    assert_eq!(query.entities[0], "v5s");
    assert_eq!(query.phrases.len(), 3);
    assert_eq!(query.phrases[0], "hello world");
    assert_eq!(query.phrases[1], "first tail phrase*");
    assert_eq!(query.phrases[2], "second tail phrase");
}

#[test]
fn test_parse_nul() {
    let query = parse("\0");
    assert_eq!(query.phrases, ["\0"]);
    assert_eq!(query.phrase_ranges, vec![0..1]);

    let query = parse("a\0b");
    assert_eq!(query.phrases, ["a\0b"]);
    assert_eq!(query.phrase_ranges, vec![0..3]);

    let query = parse("hello world\0");
    assert_eq!(query.phrases, ["hello world\0"]);
    assert_eq!(query.phrase_ranges, vec![0..12]);

    let query = parse("#v5s\0");
    assert_eq!(query.entities, ["v5s"]);
    assert_eq!(query.phrases, ["\0"]);
    assert_eq!(query.phrase_ranges, vec![4..5]);
}

#[test]
fn test_parse_unfinished_entity() {
    let query = parse("たべる #");
    assert_eq!(query.phrases, ["たべる"]);
    assert!(query.entities.is_empty());

    let query = parse("# たべる #v1");
    assert_eq!(query.phrases, ["たべる"]);
    assert_eq!(query.entities, ["v1"]);
}
