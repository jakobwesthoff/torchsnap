// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The kinds and properties the host's decoder knows. `vocabulary.json`
//! beside this crate lists the same table in a machine-readable form; a
//! test keeps the two equal.

/// The vocabulary level this host draws. A node that asks for a higher
/// one through `requires-ui` is unusable.
pub const HOST_LEVEL: u32 = 1;

/// The value type of a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    Text,
    Int,
    Float,
    Flag,
    Nodes,
    Texts,
    Ints,
    Floats,
}

impl PropType {
    pub(crate) fn of(value: &torchsnap_gadget_ui::Value) -> Option<Self> {
        use torchsnap_gadget_ui::Value;
        Some(match value {
            Value::Text(_) => Self::Text,
            Value::Int(_) => Self::Int,
            Value::Float(_) => Self::Float,
            Value::Flag(_) => Self::Flag,
            Value::Nodes(_) => Self::Nodes,
            Value::Texts(_) => Self::Texts,
            Value::Ints(_) => Self::Ints,
            Value::Floats(_) => Self::Floats,
            Value::Data(_) => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Int => "int",
            Self::Float => "float",
            Self::Flag => "flag",
            Self::Nodes => "nodes",
            Self::Texts => "texts",
            Self::Ints => "ints",
            Self::Floats => "floats",
        }
    }
}

/// How an older host copes with a property it does not know: a
/// decorative one is ignored, a must-understand one makes the SDK ask
/// for a vocabulary level (`requires-ui`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Decorative,
    MustUnderstand,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Self::Decorative => "decorative",
            Self::MustUnderstand => "must-understand",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PropDef {
    pub name: &'static str,
    pub ty: PropType,
    pub required: bool,
    /// The wire text of the value used when the property is absent.
    pub default: Option<&'static str>,
    /// The closed set of a text property, empty when any text is fine.
    pub values: &'static [&'static str],
    pub class: Class,
    pub since: u32,
}

impl PropDef {
    const fn new(name: &'static str, ty: PropType) -> Self {
        Self {
            name,
            ty,
            required: false,
            default: None,
            values: &[],
            class: Class::Decorative,
            since: 1,
        }
    }

    const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    const fn must(mut self) -> Self {
        self.class = Class::MustUnderstand;
        self
    }

    /// A closed set without a default: the property is required.
    const fn closed(mut self, values: &'static [&'static str]) -> Self {
        self.values = values;
        self
    }

    const fn one_of(mut self, default: &'static str, values: &'static [&'static str]) -> Self {
        self.default = Some(default);
        self.values = values;
        self
    }
}

#[derive(Debug, Clone, Copy)]
pub struct KindDef {
    pub kind: &'static str,
    pub since: u32,
    pub props: &'static [PropDef],
}

/// The kinds that are not display content: the roots and rows of the
/// search response, and what only a view places. A content tree never
/// decodes them as nodes.
pub(crate) const PLACEMENT_KINDS: &[&str] = &[
    "ts.inline",
    "ts.results",
    "ts.item",
    "ts.collection",
    "ts.empty",
    "ts.status",
    "ts.split",
    "ts.detail",
];

/// Kinds an inline view cannot hold yet, though a view can. An inline
/// that uses one is refused with a reason that names a later step, not
/// dropped as unknown.
pub(crate) const LATER_KINDS: &[&str] = &["ts.scroll", "ts.group"];

/// Kinds that exist in the architecture's vocabulary but cannot sit in
/// an inline view.
pub(crate) const NOT_INLINE_KINDS: &[&str] = &[
    "ts.collection",
    "ts.empty",
    "ts.status",
    "ts.detail",
    "ts.split",
    "ts.form",
    "ts.item",
    "ts.results",
    "ts.inline",
];

/// Properties every kind accepts.
pub const COMMON_PROPS: &[PropDef] = &[
    PropDef::new("requires-ui", PropType::Int),
    PropDef::new("fallback", PropType::Nodes),
    PropDef::new("required", PropType::Flag),
];

pub const GAPS: &[&str] = &["none", "small", "medium", "large"];
pub const ALIGNS: &[&str] = &["start", "center", "end", "stretch"];
pub const AXES: &[&str] = &["vertical", "horizontal"];
pub const TEXT_STYLES: &[&str] = &["body", "caption", "title", "display", "mono"];
pub const TONES: &[&str] = &["normal", "muted", "accent", "success", "warning", "danger"];
pub const TIME_STYLES: &[&str] = &["relative", "date", "date-time"];
pub const ICON_SIZES: &[&str] = &["small", "regular"];
pub const ICON_KINDS: &[&str] = &["hero-icon", "data-url", "asset-icon", "emoji", "app-icon"];
pub const FACT_KINDS: &[&str] = &["text", "relative", "date", "date-time"];
pub const LAYOUTS: &[&str] = &["rows", "grid"];
pub const CELL_SIZES: &[&str] = &["small", "medium", "large"];
pub const ASPECTS: &[&str] = &["square", "landscape", "portrait"];
pub const ROW_SIZES: &[&str] = &["single", "double", "triple"];
pub const FILTERS: &[&str] = &["gadget", "matcher"];
pub const SHARES: &[&str] = &["third", "two-fifths", "half"];
pub const IMAGE_SOURCES: &[&str] = &["asset", "key"];
pub const IMAGE_FITS: &[&str] = &["contain", "cover"];

pub const KINDS: &[KindDef] = &[
    KindDef {
        kind: "ts.stack",
        since: 1,
        props: &[
            PropDef::new("axis", PropType::Text).one_of("vertical", AXES),
            PropDef::new("gap", PropType::Text).one_of("small", GAPS),
            PropDef::new("align", PropType::Text).one_of("start", ALIGNS),
        ],
    },
    KindDef {
        kind: "ts.group",
        since: 1,
        props: &[PropDef::new("title", PropType::Text).required().must()],
    },
    KindDef {
        kind: "ts.divider",
        since: 1,
        props: &[],
    },
    KindDef {
        kind: "ts.spacer",
        since: 1,
        props: &[],
    },
    KindDef {
        kind: "ts.text",
        since: 1,
        props: &[
            PropDef::new("text", PropType::Text).required().must(),
            PropDef::new("style", PropType::Text).one_of("body", TEXT_STYLES),
            PropDef::new("tone", PropType::Text).one_of("normal", TONES),
            PropDef::new("highlights", PropType::Ints),
            PropDef::new("max-lines", PropType::Int),
        ],
    },
    KindDef {
        kind: "ts.icon",
        since: 1,
        props: &[
            PropDef::new("icon-kind", PropType::Text)
                .required()
                .must()
                .closed(ICON_KINDS),
            PropDef::new("icon", PropType::Text).required().must(),
            PropDef::new("size", PropType::Text).one_of("regular", ICON_SIZES),
            PropDef::new("tone", PropType::Text).one_of("normal", TONES),
            PropDef::new("label", PropType::Text),
        ],
    },
    KindDef {
        kind: "ts.badge",
        since: 1,
        props: &[
            PropDef::new("label", PropType::Text).required().must(),
            PropDef::new("tone", PropType::Text).one_of("normal", TONES),
        ],
    },
    KindDef {
        kind: "ts.facts",
        since: 1,
        props: &[
            PropDef::new("labels", PropType::Texts).required().must(),
            PropDef::new("values", PropType::Texts).required().must(),
            PropDef::new("kinds", PropType::Texts),
        ],
    },
    KindDef {
        kind: "ts.progress",
        since: 1,
        props: &[
            PropDef::new("label", PropType::Text).required().must(),
            PropDef::new("fraction", PropType::Float),
        ],
    },
    KindDef {
        kind: "ts.time",
        since: 1,
        props: &[
            PropDef::new("unix-seconds", PropType::Int)
                .required()
                .must(),
            PropDef::new("style", PropType::Text).one_of("relative", TIME_STYLES),
        ],
    },
    KindDef {
        kind: "ts.inline",
        since: 1,
        props: &[
            PropDef::new("title", PropType::Text).required().must(),
            PropDef::new("score", PropType::Int),
            PropDef::new("action.primary.label", PropType::Text),
            PropDef::new("action.primary.command", PropType::Text),
            PropDef::new("action.primary.destructive", PropType::Flag),
            PropDef::new("action.secondary.label", PropType::Text),
            PropDef::new("action.secondary.command", PropType::Text),
            PropDef::new("action.secondary.destructive", PropType::Flag),
            PropDef::new("action.copy.label", PropType::Text),
            PropDef::new("action.copy.command", PropType::Text),
            PropDef::new("action.copy.destructive", PropType::Flag),
            PropDef::new("action.reveal.label", PropType::Text),
            PropDef::new("action.reveal.command", PropType::Text),
            PropDef::new("action.reveal.destructive", PropType::Flag),
            PropDef::new("action.delete.label", PropType::Text),
            PropDef::new("action.delete.command", PropType::Text),
            PropDef::new("action.delete.destructive", PropType::Flag),
            PropDef::new("action.open-settings.label", PropType::Text),
            PropDef::new("action.open-settings.command", PropType::Text),
            PropDef::new("action.open-settings.destructive", PropType::Flag),
        ],
    },
    KindDef {
        kind: "ts.results",
        since: 1,
        props: &[],
    },
    KindDef {
        kind: "ts.item",
        since: 1,
        props: &[
            PropDef::new("title", PropType::Text).required().must(),
            PropDef::new("subtitle", PropType::Text),
            PropDef::new("score", PropType::Int),
            PropDef::new("title-highlights", PropType::Ints),
            PropDef::new("subtitle-highlights", PropType::Ints),
            PropDef::new("keywords", PropType::Texts),
            PropDef::new("icon-kind", PropType::Text).closed(ICON_KINDS),
            PropDef::new("icon", PropType::Text),
            PropDef::new("accessories", PropType::Nodes),
            PropDef::new("cell", PropType::Nodes),
            PropDef::new("action.primary.label", PropType::Text),
            PropDef::new("action.primary.command", PropType::Text),
            PropDef::new("action.primary.destructive", PropType::Flag),
            PropDef::new("action.secondary.label", PropType::Text),
            PropDef::new("action.secondary.command", PropType::Text),
            PropDef::new("action.secondary.destructive", PropType::Flag),
            PropDef::new("action.copy.label", PropType::Text),
            PropDef::new("action.copy.command", PropType::Text),
            PropDef::new("action.copy.destructive", PropType::Flag),
            PropDef::new("action.reveal.label", PropType::Text),
            PropDef::new("action.reveal.command", PropType::Text),
            PropDef::new("action.reveal.destructive", PropType::Flag),
            PropDef::new("action.delete.label", PropType::Text),
            PropDef::new("action.delete.command", PropType::Text),
            PropDef::new("action.delete.destructive", PropType::Flag),
            PropDef::new("action.open-settings.label", PropType::Text),
            PropDef::new("action.open-settings.command", PropType::Text),
            PropDef::new("action.open-settings.destructive", PropType::Flag),
        ],
    },
    KindDef {
        kind: "ts.collection",
        since: 1,
        props: &[
            PropDef::new("label", PropType::Text).required().must(),
            PropDef::new("layout", PropType::Text).one_of("rows", LAYOUTS),
            PropDef::new("initial", PropType::Text),
            PropDef::new("filter", PropType::Text)
                .must()
                .one_of("gadget", FILTERS),
            PropDef::new("loading", PropType::Flag),
            PropDef::new("empty", PropType::Nodes),
            PropDef::new("section-titles", PropType::Texts),
            PropDef::new("section-firsts", PropType::Ints),
            PropDef::new("total", PropType::Int).must(),
            PropDef::new("offset", PropType::Int).must(),
            PropDef::new("selected-index", PropType::Int),
            PropDef::new("select-index", PropType::Int),
            PropDef::new("initial-index", PropType::Int),
            PropDef::new("row-size", PropType::Text).one_of("single", ROW_SIZES),
            PropDef::new("cell-size", PropType::Text).one_of("small", CELL_SIZES),
            PropDef::new("aspect", PropType::Text).one_of("square", ASPECTS),
            PropDef::new("matcher-applied", PropType::Flag).must(),
            PropDef::new("no-matches", PropType::Flag),
        ],
    },
    KindDef {
        kind: "ts.empty",
        since: 1,
        props: &[
            PropDef::new("title", PropType::Text).required().must(),
            PropDef::new("description", PropType::Text),
            PropDef::new("icon-kind", PropType::Text).closed(ICON_KINDS),
            PropDef::new("icon", PropType::Text),
            PropDef::new("action.primary.label", PropType::Text),
            PropDef::new("action.primary.command", PropType::Text),
            PropDef::new("action.primary.destructive", PropType::Flag),
        ],
    },
    KindDef {
        kind: "ts.status",
        since: 1,
        props: &[PropDef::new("text", PropType::Text).required().must()],
    },
    KindDef {
        kind: "ts.split",
        since: 1,
        props: &[PropDef::new("share", PropType::Text).one_of("two-fifths", SHARES)],
    },
    KindDef {
        kind: "ts.detail",
        since: 1,
        props: &[PropDef::new("for", PropType::Text)],
    },
    KindDef {
        kind: "ts.scroll",
        since: 1,
        props: &[],
    },
    KindDef {
        kind: "ts.code",
        since: 1,
        props: &[
            PropDef::new("text", PropType::Text).required().must(),
            PropDef::new("wrap", PropType::Flag),
        ],
    },
    KindDef {
        kind: "ts.markdown",
        since: 1,
        props: &[PropDef::new("source", PropType::Text).required().must()],
    },
    KindDef {
        kind: "ts.image",
        since: 1,
        props: &[
            PropDef::new("source-kind", PropType::Text)
                .required()
                .must()
                .closed(IMAGE_SOURCES),
            PropDef::new("source", PropType::Text).required().must(),
            PropDef::new("alt", PropType::Text),
            PropDef::new("decorative", PropType::Flag),
            PropDef::new("fit", PropType::Text).one_of("contain", IMAGE_FITS),
        ],
    },
];

/// A property of a WIT record that ends in `props`, which the host reads by
/// name.
#[derive(Debug, Clone, Copy)]
pub struct RecordPropDef {
    pub name: &'static str,
    pub ty: PropType,
    pub since: u32,
}

/// A WIT record of the gadget package that ends in `props`, with the
/// properties the host reads from it. A gadget may send other properties; the
/// host ignores what it does not read.
#[derive(Debug, Clone, Copy)]
pub struct RecordDef {
    pub record: &'static str,
    pub props: &'static [RecordPropDef],
}

/// The records of the gadget package and of the host package that end in
/// `props`. `node` is left out: its properties are those of the kinds.
pub const RECORDS: &[RecordDef] = &[
    RecordDef {
        record: "tree",
        props: &[],
    },
    RecordDef {
        record: "view-request",
        props: &[],
    },
    RecordDef {
        record: "view-info",
        props: &[],
    },
    RecordDef {
        record: "collection-state",
        props: &[],
    },
    RecordDef {
        record: "open-request",
        props: &[],
    },
    RecordDef {
        record: "close-info",
        props: &[],
    },
    RecordDef {
        record: "host-state",
        props: &[],
    },
    RecordDef {
        record: "view-update",
        props: &[],
    },
    RecordDef {
        record: "update-request",
        props: &[],
    },
    RecordDef {
        record: "gadget-update",
        props: &[],
    },
    RecordDef {
        record: "stats-request",
        props: &[],
    },
    RecordDef {
        record: "timer",
        props: &[],
    },
    RecordDef {
        record: "query-request",
        props: &[],
    },
    RecordDef {
        record: "query-info",
        props: &[],
    },
    RecordDef {
        record: "query-response",
        props: &[],
    },
    RecordDef {
        record: "publish-outcome",
        props: &[],
    },
    RecordDef {
        record: "http-request",
        props: &[],
    },
    RecordDef {
        record: "http-response",
        props: &[],
    },
    RecordDef {
        record: "command-options",
        props: &[],
    },
    RecordDef {
        record: "command-result",
        props: &[],
    },
    RecordDef {
        record: "file-metadata",
        props: &[],
    },
    RecordDef {
        record: "cache-entry",
        props: &[],
    },
    RecordDef {
        record: "frecency-item",
        props: &[],
    },
];

/// An extension kind the host knows. At this level it knows none: an
/// extension is a name a gadget may send in an effect or a node, and the
/// host drops one it does not know.
#[derive(Debug, Clone, Copy)]
pub struct ExtensionDef {
    pub kind: &'static str,
    pub since: u32,
}

/// The extension kinds of this level.
pub const EXTENSIONS: &[ExtensionDef] = &[];

pub(crate) fn find(kind: &str) -> Option<&'static KindDef> {
    KINDS.iter().find(|def| def.kind == kind)
}

impl KindDef {
    /// The definition of a property of this kind, common ones included.
    pub(crate) fn prop(&self, name: &str) -> Option<&'static PropDef> {
        self.props
            .iter()
            .chain(COMMON_PROPS)
            .find(|prop| prop.name == name)
    }
}
