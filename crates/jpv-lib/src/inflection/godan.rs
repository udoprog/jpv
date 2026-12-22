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
    pub(super) past: &'static str,
    pub(super) tara: &'static str,
    pub(super) kya: Option<&'static str>,
    pub(super) nake_kya: Option<&'static str>,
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
    past: "った",
    tara: "ったら",
    kya: Some("やぁ"),
    nake_kya: Some("なけやぁ"),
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
    past: "うた",
    tara: "うたら",
    kya: Some("やぁ"),
    nake_kya: Some("なけやぁ"),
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
    past: "った",
    tara: "ったら",
    kya: None,
    nake_kya: None,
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
    past: "った",
    tara: "ったら",
    kya: Some("りゃ"),
    nake_kya: Some("なけりゃ"),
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
    past: "いた",
    tara: "いたら",
    kya: Some("きゃ"),
    nake_kya: Some("なけきゃ"),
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
    past: "いだ",
    tara: "いだら",
    kya: None,
    nake_kya: None,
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
    past: "んだ",
    tara: "んだら",
    kya: None,
    nake_kya: None,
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
    past: "んだ",
    tara: "んだら",
    kya: None,
    nake_kya: None,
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
    past: "んだ",
    tara: "んだら",
    kya: None,
    nake_kya: None,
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
    past: "した",
    tara: "したら",
    kya: None,
    nake_kya: None,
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
    past: "った",
    tara: "ったら",
    kya: Some("きゃ"),
    nake_kya: Some("なけきゃ"),
};
