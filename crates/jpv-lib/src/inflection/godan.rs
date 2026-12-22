#[derive(Debug, Clone, Copy)]
pub(crate) struct Godan {
    pub(super) a: &'static str,
    pub(super) i: &'static str,
    pub(super) u: &'static str,
    pub(super) e: &'static str,
    pub(super) o: &'static str,
    pub(super) te: &'static str,
    /// The contraction of ては which ～ちゃう attaches to.
    pub(super) chau: &'static str,
    /// The contraction of ておく, without its く.
    pub(super) toku: &'static str,
    pub(super) past: &'static str,
    /// The stem which ます and なさい attach to.
    pub(super) polite: &'static str,
    pub(super) command: &'static str,
    pub(super) kya: Option<&'static str>,
}

/// The U godan table.
pub(super) static U: &Godan = &Godan {
    a: "わ",
    i: "い",
    u: "う",
    e: "え",
    o: "お",
    te: "って",
    chau: "っちゃ",
    toku: "っと",
    past: "った",
    polite: "い",
    command: "え",
    kya: Some("やぁ"),
};

/// The U special godan table.
pub(super) static US: &Godan = &Godan {
    a: "わ",
    i: "い",
    u: "う",
    e: "え",
    o: "お",
    te: "うて",
    chau: "うちゃ",
    toku: "うと",
    past: "うた",
    polite: "い",
    command: "え",
    kya: Some("やぁ"),
};

/// The TSU godan table.
pub(super) static TSU: &Godan = &Godan {
    a: "た",
    i: "ち",
    u: "つ",
    e: "て",
    o: "と",
    te: "って",
    chau: "っちゃ",
    toku: "っと",
    past: "った",
    polite: "ち",
    command: "て",
    kya: None,
};

/// The RU godan table.
pub(super) static RU: &Godan = &Godan {
    a: "ら",
    i: "り",
    u: "る",
    e: "れ",
    o: "ろ",
    te: "って",
    chau: "っちゃ",
    toku: "っと",
    past: "った",
    polite: "り",
    command: "れ",
    kya: Some("りゃ"),
};
/// The RU godan table for honorific verbs like くださる.
pub(super) static ARU: &Godan = &Godan {
    a: "ら",
    i: "り",
    u: "る",
    e: "れ",
    o: "ろ",
    te: "って",
    chau: "っちゃ",
    toku: "っと",
    past: "った",
    polite: "い",
    command: "い",
    kya: Some("りゃ"),
};
/// The KU godan table.
pub(super) static KU: &Godan = &Godan {
    a: "か",
    i: "き",
    u: "く",
    e: "け",
    o: "こ",
    te: "いて",
    chau: "いちゃ",
    toku: "いと",
    past: "いた",
    polite: "き",
    command: "け",
    kya: Some("きゃ"),
};
/// The GU godan table.
pub(super) static GU: &Godan = &Godan {
    a: "が",
    i: "ぎ",
    u: "ぐ",
    e: "げ",
    o: "ご",
    te: "いで",
    chau: "いじゃ",
    toku: "いど",
    past: "いだ",
    polite: "ぎ",
    command: "げ",
    kya: None,
};
/// The MU godan table.
pub(super) static MU: &Godan = &Godan {
    a: "ま",
    i: "み",
    u: "む",
    e: "め",
    o: "も",
    te: "んで",
    chau: "んじゃ",
    toku: "んど",
    past: "んだ",
    polite: "み",
    command: "め",
    kya: None,
};
/// The BU godan table.
pub(super) static BU: &Godan = &Godan {
    a: "ば",
    i: "び",
    u: "ぶ",
    e: "べ",
    o: "ぼ",
    te: "んで",
    chau: "んじゃ",
    toku: "んど",
    past: "んだ",
    polite: "び",
    command: "べ",
    kya: None,
};
/// The NU godan table.
pub(super) static NU: &Godan = &Godan {
    a: "な",
    i: "に",
    u: "ぬ",
    e: "ね",
    o: "の",
    te: "んで",
    chau: "んじゃ",
    toku: "んど",
    past: "んだ",
    polite: "に",
    command: "ね",
    kya: None,
};
/// The SU godan table.
pub(super) static SU: &Godan = &Godan {
    a: "さ",
    i: "し",
    u: "す",
    e: "せ",
    o: "そ",
    te: "して",
    chau: "しちゃ",
    toku: "しと",
    past: "した",
    polite: "し",
    command: "せ",
    kya: None,
};
/// The IKU/YUKU godan table.
pub(super) static IKU: &Godan = &Godan {
    a: "か",
    i: "き",
    u: "く",
    e: "け",
    o: "こ",
    te: "って",
    chau: "っちゃ",
    toku: "っと",
    past: "った",
    polite: "き",
    command: "け",
    kya: Some("きゃ"),
};
