//! The syntax themes of `sprcode`: `ansi` on the terminal's 16 colours, and
//! the palettes of the bundled TUI themes.

use std::str::FromStr;

use syntect::highlighting::{
    self as sh, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};

/// A colour of the `ansi` theme: the alpha 0 marks a terminal colour by its
/// index in `r`, as `bat` does.
const fn terminal(index: u8) -> sh::Color {
    sh::Color {
        r: index,
        g: 0,
        b: 0,
        a: 0,
    }
}

/// The terminal's own foreground.
const DEFAULT: sh::Color = sh::Color {
    r: 0,
    g: 0,
    b: 0,
    a: 1,
};

/// Scopes of the words that start a definition: `fn`, `struct`, `class`.
const DEFINITIONS: &str = "storage.type.function, storage.type.struct, storage.type.enum, \
     storage.type.union, storage.type.trait, storage.type.impl, storage.type.class, \
     storage.type.interface, storage.type.module, storage.type.namespace";

/// Scopes of the names of types, where they are defined or used.
const TYPE_NAMES: &str = "entity.name.type, entity.name.class, entity.name.struct, \
     entity.name.enum, entity.name.union, entity.name.trait, entity.name.impl, \
     entity.name.interface, support.type, support.class";

pub(super) fn ansi_theme() -> Theme {
    let item = |scopes: &str, colour: sh::Color, font: Option<FontStyle>| {
        ScopeSelectors::from_str(scopes)
            .ok()
            .map(|scope| ThemeItem {
                scope,
                style: StyleModifier {
                    foreground: Some(colour),
                    background: None,
                    font_style: font,
                },
            })
    };
    let items = [
        item(
            "comment, punctuation.definition.comment",
            terminal(8),
            Some(FontStyle::ITALIC),
        ),
        item(
            "string, constant.character, punctuation.definition.string",
            terminal(2),
            None,
        ),
        item(
            "constant.numeric, constant.language, constant.other",
            terminal(3),
            None,
        ),
        // Words that start a definition have their own scopes; a plain
        // `storage.type` is both `let` and `i32` in the grammars, and stays a
        // type here.
        item(
            &format!("keyword, storage.modifier, keyword.operator.word, {DEFINITIONS}"),
            terminal(5),
            None,
        ),
        item("keyword.operator, punctuation", DEFAULT, None),
        item(&format!("storage.type, {TYPE_NAMES}"), terminal(6), None),
        item(
            "entity.name.function, support.function, meta.function-call variable.function",
            terminal(4),
            None,
        ),
        item(
            "entity.name.tag, entity.other.attribute-name, variable.parameter",
            terminal(6),
            None,
        ),
        item("markup.heading", terminal(4), Some(FontStyle::BOLD)),
        item("markup.inserted", terminal(2), None),
        item("markup.deleted", terminal(1), None),
    ];
    Theme {
        name: Some("ansi".to_owned()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(DEFAULT),
            ..ThemeSettings::default()
        },
        scopes: items.into_iter().flatten().collect(),
    }
}

/// The colours of a syntax theme made from a palette, by role.
pub(crate) struct Palette {
    pub(crate) text: u32,
    pub(crate) comment: u32,
    pub(crate) keyword: u32,
    pub(crate) string: u32,
    pub(crate) number: u32,
    pub(crate) function: u32,
    pub(crate) kind: u32,
    pub(crate) variable: u32,
    pub(crate) operator: u32,
    pub(crate) tag: u32,
}

pub(crate) const fn rgb(hex: u32) -> sh::Color {
    sh::Color {
        r: ((hex >> 16) & 0xff) as u8,
        g: ((hex >> 8) & 0xff) as u8,
        b: (hex & 0xff) as u8,
        a: 0xff,
    }
}

/// The syntax colours of the bundled themes of the same name, from their
/// published palettes (see `rfcs/0031-more-bundled-themes.md`, "Syntax
/// colours"). `solarized-light` and `solarized-dark` use `syntect`'s.
pub(crate) const OWN_PALETTES: [(&str, Palette); 12] = [
    (
        "atom-one-dark",
        Palette {
            text: 0xabb2bf,
            comment: 0x5c6370,
            keyword: 0xc678dd,
            string: 0x98c379,
            number: 0xd19a66,
            function: 0x61afef,
            kind: 0xe5c07b,
            variable: 0xe06c75,
            operator: 0x56b6c2,
            tag: 0xe06c75,
        },
    ),
    (
        "nord",
        Palette {
            text: 0xd8dee9,
            comment: 0x616e88,
            keyword: 0x81a1c1,
            string: 0xa3be8c,
            number: 0xb48ead,
            function: 0x88c0d0,
            kind: 0x8fbcbb,
            variable: 0xd8dee9,
            operator: 0x81a1c1,
            tag: 0x81a1c1,
        },
    ),
    (
        "gruvbox-dark",
        Palette {
            text: 0xebdbb2,
            comment: 0x928374,
            keyword: 0xfb4934,
            string: 0xb8bb26,
            number: 0xd3869b,
            function: 0x8ec07c,
            kind: 0xfabd2f,
            variable: 0x83a598,
            operator: 0xfe8019,
            tag: 0xfb4934,
        },
    ),
    (
        "emacs",
        Palette {
            text: 0x000000,
            comment: 0xb22222,
            keyword: 0xa020f0,
            string: 0x8b2252,
            number: 0x008b8b,
            function: 0x0000ff,
            kind: 0x228b22,
            variable: 0xa0522d,
            operator: 0x000000,
            tag: 0x0000ff,
        },
    ),
    (
        "flexoki-dark",
        Palette {
            text: 0xcecdc3,
            comment: 0x878580,
            keyword: 0x879a39,
            string: 0x3aa99f,
            number: 0x8b7ec8,
            function: 0xda702c,
            kind: 0xd0a215,
            variable: 0x4385be,
            operator: 0x878580,
            tag: 0xd14d41,
        },
    ),
    (
        "flexoki-light",
        Palette {
            text: 0x100f0f,
            comment: 0x6f6e69,
            keyword: 0x66800b,
            string: 0x24837b,
            number: 0x5e409d,
            function: 0xbc5215,
            kind: 0xad8301,
            variable: 0x205ea6,
            operator: 0x6f6e69,
            tag: 0xaf3029,
        },
    ),
    (
        "material-oceanic",
        Palette {
            text: 0xb0bec5,
            comment: 0x546e7a,
            keyword: 0xc792ea,
            string: 0xc3e88d,
            number: 0xf78c6c,
            function: 0x82aaff,
            kind: 0xffcb6b,
            variable: 0xeeffff,
            operator: 0x89ddff,
            tag: 0xf07178,
        },
    ),
    (
        "monokai",
        Palette {
            text: 0xf8f8f2,
            comment: 0x75715e,
            keyword: 0xf92672,
            string: 0xe6db74,
            number: 0xae81ff,
            function: 0xa6e22e,
            kind: 0x66d9ef,
            variable: 0xfd971f,
            operator: 0xf92672,
            tag: 0xf92672,
        },
    ),
    (
        "nightfox",
        Palette {
            text: 0xcdcecf,
            comment: 0x738091,
            keyword: 0x9d79d6,
            string: 0x81b29a,
            number: 0xf4a261,
            function: 0x86abdc,
            kind: 0xdbc074,
            variable: 0xcdcecf,
            operator: 0xaeafb0,
            tag: 0xc94f6d,
        },
    ),
    (
        "one-light",
        Palette {
            text: 0x383a42,
            comment: 0xa0a1a7,
            keyword: 0xa626a4,
            string: 0x50a14f,
            number: 0x986801,
            function: 0x4078f2,
            kind: 0xc18401,
            variable: 0xe45649,
            operator: 0x0184bc,
            tag: 0xe45649,
        },
    ),
    (
        "textual-dark",
        Palette {
            text: 0xd4d4d4,
            comment: 0x6a9955,
            keyword: 0x569cd6,
            string: 0xce9178,
            number: 0xb5cea8,
            function: 0xdcdcaa,
            kind: 0x4ec9b0,
            variable: 0x9cdcfe,
            operator: 0xd4d4d4,
            tag: 0x569cd6,
        },
    ),
    (
        "tokyo-night",
        Palette {
            text: 0xc0caf5,
            comment: 0x565f89,
            keyword: 0xbb9af7,
            string: 0x9ece6a,
            number: 0xff9e64,
            function: 0x7aa2f7,
            kind: 0x2ac3de,
            variable: 0xe0af68,
            operator: 0x89ddff,
            tag: 0xf7768e,
        },
    ),
];

pub(crate) fn palette_theme(name: &str, p: &Palette) -> Theme {
    let item = |scopes: &str, colour: u32, font: Option<FontStyle>| {
        ScopeSelectors::from_str(scopes)
            .ok()
            .map(|scope| ThemeItem {
                scope,
                style: StyleModifier {
                    foreground: Some(rgb(colour)),
                    background: None,
                    font_style: font,
                },
            })
    };
    let items = [
        item(
            "comment, punctuation.definition.comment",
            p.comment,
            Some(FontStyle::ITALIC),
        ),
        item(
            "string, constant.character, punctuation.definition.string",
            p.string,
            None,
        ),
        item(
            "constant.numeric, constant.language, constant.other",
            p.number,
            None,
        ),
        // As in the published themes: `storage.type` (`let`, `fn`,
        // `struct`, also `i32`) is a keyword; type names are types.
        item(
            &format!("keyword, storage, storage.type, keyword.operator.word, {DEFINITIONS}"),
            p.keyword,
            None,
        ),
        item("keyword.operator", p.operator, None),
        item("punctuation", p.text, None),
        item(TYPE_NAMES, p.kind, None),
        item(
            "entity.name.function, support.function, meta.function-call variable.function",
            p.function,
            None,
        ),
        item(
            "variable.parameter, variable.other.member",
            p.variable,
            None,
        ),
        item("entity.name.tag", p.tag, None),
        item("entity.other.attribute-name", p.number, None),
        item("markup.heading", p.function, Some(FontStyle::BOLD)),
        item("markup.inserted", p.string, None),
        item("markup.deleted", p.tag, None),
    ];
    Theme {
        name: Some(name.to_owned()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(rgb(p.text)),
            ..ThemeSettings::default()
        },
        scopes: items.into_iter().flatten().collect(),
    }
}

pub(super) fn own_themes() -> Vec<(&'static str, Theme)> {
    OWN_PALETTES
        .iter()
        .map(|(name, palette)| (*name, palette_theme(name, palette)))
        .collect()
}
