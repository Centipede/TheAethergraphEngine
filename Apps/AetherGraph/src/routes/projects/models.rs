use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Author {
    pub full_name: String,
    pub abbrev: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ProcessingSettings {
    #[serde(default)]
    pub desaturate: bool,
    #[serde(default)]
    pub contrast: f32,
    #[serde(default)]
    pub brightness: f32,
}

impl ProcessingSettings {
    pub fn has_effect(&self) -> bool {
        self.desaturate || self.contrast != 0.0 || self.brightness != 0.0
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorPalette {
    pub keep_color: String,
    pub discard_color: String,
    pub carea_overlay_color: String,
    pub block_overlay_color: String,
    pub line_overlay_color: String,
    pub word_overlay_color: String,
    pub hint_dropcap_color: String,
    pub hint_image_color: String,
    pub hint_callout_color: String,
    pub hint_garbage_color: String,
    /// Reads `hintBlockColor` too: the hint was called a Block before it was
    /// called a Box, and the palette is defaulted as a whole, so an unrecognised
    /// key would silently revert the colour rather than report anything.
    #[serde(alias = "hintBlockColor")]
    pub hint_box_color: String,
    #[serde(default)]
    pub part_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h1_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h2_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h3_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h4_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h5_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub h6_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub p_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub img_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub lst_color: crate::hocr_parser::ColorSpecification,
    #[serde(default)]
    pub tbl_color: crate::hocr_parser::ColorSpecification,
}

impl Default for EditorPalette {
    fn default() -> Self {
        Self {
            keep_color: "rgba(0, 180, 0, 0.12)".to_string(),
            discard_color: "rgba(220, 0, 0, 0.35)".to_string(),
            carea_overlay_color: "rgba(249, 115, 22, 1)".to_string(),
            block_overlay_color: "rgba(168, 85, 247, 1)".to_string(),
            line_overlay_color: "rgba(59, 130, 246, 1)".to_string(),
            word_overlay_color: "rgba(34, 197, 94, 1)".to_string(),
            part_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(50.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(20.0),
                ..Default::default()
            },
            h1_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(40.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(10.0),
                ..Default::default()
            },
            h2_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(30.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(0.0),
                ..Default::default()
            },
            h3_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(20.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(-10.0),
                ..Default::default()
            },
            h4_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(10.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(-20.0),
                ..Default::default()
            },
            h5_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(0.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(-20.0),
                ..Default::default()
            },
            h6_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(0.0),
                lightness_shift: Some(15.0),
                saturation_shift: Some(-20.0),
                ..Default::default()
            },
            p_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(0.0),
                ..Default::default()
            },
            img_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(-20.0),
                lightness_shift: Some(-15.0),
                ..Default::default()
            },
            lst_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(-40.0),
                lightness_shift: Some(-15.0),
                ..Default::default()
            },
            tbl_color: crate::hocr_parser::ColorSpecification {
                hue_shift: Some(-60.0),
                lightness_shift: Some(-15.0),
                ..Default::default()
            },
            hint_dropcap_color: "rgba(255, 140, 0, 1)".to_string(),
            hint_image_color: "rgba(0, 191, 255, 1)".to_string(),
            hint_callout_color: "rgba(40, 167, 69, 1)".to_string(),
            hint_garbage_color: "rgba(220, 53, 69, 1)".to_string(),
            hint_box_color: "rgba(138, 43, 226, 1)".to_string(),
        }
    }
}

/// A project as the start screen lists it.
///
/// The start screen only ever showed the name and the machine name, but it was
/// served the whole of `project.toml` -- palettes, flows, layouts -- for every
/// project on disk. This carries the identity fields plus the two numbers that
/// say how big a book is and how much is outstanding on it, and nothing else.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProjectListEntry {
    pub name: String,
    pub machine_name: String,
    pub abbrev: Option<String>,
    pub description: Option<String>,
    /// Pages in the page database.
    ///
    /// `None` when `pagedata.json` is there but will not parse: a damaged file
    /// is not an empty book, and showing "0 pages" for one would be a lie the
    /// user could act on.
    pub page_count: Option<usize>,
    /// Work items still open -- the same count the nav bar badges.
    ///
    /// `None` on an unreadable `worknotes.json`, for the reason above.
    pub open_work_items: Option<usize>,
}

#[derive(Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub machine_name: String,
    pub abbrev: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub authors: Vec<Author>,
    #[serde(default, with = "optional_date")]
    pub published: Option<time::Date>,
    pub ocr_language: Option<String>,
    #[serde(default)]
    pub flows: Vec<crate::hocr_parser::FlowSchema>,
    #[serde(default)]
    pub layouts: Vec<crate::hocr_parser::LayoutSchema>,
    #[serde(default)]
    pub processing: Option<ProcessingSettings>,
    #[serde(default)]
    pub editor_palette: EditorPalette,
    /// The per-tier naming scheme, one entry per level the book uses.
    ///
    /// Declared last on purpose. `toml::to_string` must emit every scalar
    /// before any table, and an array of tables written above `editor_palette`
    /// would push that table's own fields out of order -- so a new tier of
    /// configuration goes at the bottom, never in the middle.
    #[serde(default)]
    pub levels: Vec<LevelScheme>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct CropEdges {
    /// Scan pixels from left edge.
    pub left: u32,
    /// Scan pixels from top edge.
    pub top: u32,
    /// Scan pixels from right edge.
    pub right: u32,
    /// Scan pixels from bottom edge.
    pub bottom: u32,
}

/// Absolute scan-pixel coordinates of a rectangle's edges.
///
/// Unlike [`CropEdges`], whose fields are insets measured inwards from each
/// edge of the scan, these are plain coordinates in scan space.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PixelRect {
    /// Scan-space x of the left edge.
    pub left: u32,
    /// Scan-space y of the top edge.
    pub top: u32,
    /// Scan-space x of the right edge.
    pub right: u32,
    /// Scan-space y of the bottom edge.
    pub bottom: u32,
}

impl PixelRect {
    /// The same rectangle in the coordinate type the hOCR side works in.
    ///
    /// Hints are stored unsigned because a scan has no negative pixels, while
    /// hOCR boxes are signed; every consumer of a hint needs this conversion, so
    /// it lives here rather than being spelled out at each one.
    pub fn to_bbox(self) -> crate::hocr_parser::HocrBbox {
        crate::hocr_parser::HocrBbox([
            self.left as i32,
            self.top as i32,
            self.right as i32,
            self.bottom as i32,
        ])
    }

    /// Whether this rectangle wholly encloses `other`. Edges touching counts.
    pub fn contains(self, other: crate::hocr_parser::HocrBbox) -> bool {
        other.left() >= self.left as i32
            && other.top() >= self.top as i32
            && other.right() <= self.right as i32
            && other.bottom() <= self.bottom as i32
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum HintType {
    DropCap {
        #[serde(default)]
        letter: String,
    },
    Image,
    Callout,
    Garbage,
    /// A region recognised on its own, after being whited out of the page around
    /// it.
    ///
    /// The other four kinds only ever remove something. This one removes the
    /// region from the mother page -- so the page's own lines stop at its edge
    /// instead of running through it -- and then puts the region through the
    /// same treatment a whole page gets, keeping the careas that come back.
    /// It is the tool for a page where Tesseract joins an info box to the
    /// column beside it.
    ///
    /// Scanning-time only: once the page is recognised the distinction lives on
    /// in the careas themselves, which the user assigns to flows and layouts.
    /// Nothing after the initial scan honours a Box, rescans included.
    ///
    /// Serialised as `box`, and reads `block` as well: this was named Block
    /// until it was found to clash with an hOCR block, which is an entirely
    /// different thing, and every page database written before the rename
    /// carries the old tag.
    #[serde(alias = "block")]
    Box,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Hint {
    #[serde(flatten)]
    pub hint_type: HintType,
    /// Absolute scan coordinates of the hinted region (not crop-style insets).
    pub area: PixelRect,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Page {
    pub index: usize,
    pub name: String,
    pub scan: String,
    #[serde(default)]
    pub scan_width: u32,
    #[serde(default)]
    pub scan_height: u32,
    #[serde(default)]
    pub thumb: String,
    #[serde(default)]
    pub thumb_width: u32,
    #[serde(default)]
    pub thumb_height: u32,
    #[serde(default)]
    pub batch: u32,
    #[serde(default)]
    pub import_order: u32,
    #[serde(default)]
    pub crop_edges: CropEdges,
    #[serde(default)]
    pub hints: Vec<Hint>,

    // --- Where this page came from, when it was rasterised out of a PDF.
    //
    // Without these a later "take the text from the PDF" has no way back to the
    // page it was made from. All optional: a page uploaded as a scan has no
    // PDF behind it, and that is the normal case.
    /// Filename of the source PDF within `pages/sources/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_source: Option<String>,
    /// Zero-based page index within that PDF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_page: Option<u16>,
    /// The resolution the scan was rendered at. This is what maps the PDF's
    /// points onto this image's pixels, so it must be the figure actually used,
    /// not the current default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_dpi: Option<u32>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct PageDb {
    pub pages: Vec<Page>,
    #[serde(default)]
    pub next_batch: u32,
}

pub const IMPORT_ORDER_GAP: u32 = 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Headline {
    pub page: String,
    pub block_id: String,
    pub is_linked: bool,
    /// The heading level, copied from the hOCR block the row points at.
    ///
    /// `None` only for rows written before this field existed. It must stay
    /// `#[serde(default)]`: [`crate::routes::projects::storage::try_load_structure_db`]
    /// is deliberately fallible, so a required field here would make every
    /// structure database written by an earlier version unreadable -- and the
    /// user would be shown an error where their outline used to be. A reconcile
    /// pass fills the field in; until then "not known" is a state the model has
    /// to be able to hold, which is why this is an `Option` rather than a
    /// defaulted variant that would masquerade as a real level.
    #[serde(default)]
    pub kind: Option<SectionKind>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SectionHeadline {
    pub page: String,
    pub block_id: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SubsectionType {
    Sections,
    Flows,
}

impl Default for SubsectionType {
    fn default() -> Self {
        Self::Sections
    }
}

/// How a level renders the ordinal of a section into its `number_code`.
///
/// Per level rather than per book, which is the whole point: it is what lets
/// `IV.4.1` run roman at chapter level and arabic below, as print ordinarily
/// does.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CodeStyle {
    #[default]
    Arabic,
    UpperRoman,
    LowerRoman,
    UpperAlpha,
    LowerAlpha,
}

impl CodeStyle {
    /// Render a one-based ordinal in this style.
    ///
    /// Zero and anything past the alphabet in the alpha styles have no
    /// rendering, so they come back `None` rather than as a plausible-looking
    /// wrong code. A sweep reports those positions instead of numbering them,
    /// which is the honest answer: a book with twenty-seven lettered appendices
    /// is using a scheme this enum does not describe.
    pub fn render(self, ordinal: usize) -> Option<String> {
        if ordinal == 0 {
            return None;
        }
        match self {
            CodeStyle::Arabic => Some(ordinal.to_string()),
            CodeStyle::UpperRoman => roman(ordinal).map(|r| r.to_uppercase()),
            CodeStyle::LowerRoman => roman(ordinal),
            CodeStyle::UpperAlpha => alpha(ordinal).map(|a| a.to_uppercase()),
            CodeStyle::LowerAlpha => alpha(ordinal),
        }
    }
}

/// Lowercase roman numerals. `None` past 3,999, where the plain notation runs
/// out and the overbar forms begin -- no book this tool ingests numbers its
/// chapters that far.
fn roman(mut n: usize) -> Option<String> {
    if n > 3_999 {
        return None;
    }
    const TABLE: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (value, numeral) in TABLE {
        while n >= value {
            out.push_str(numeral);
            n -= value;
        }
    }
    Some(out)
}

/// `a` to `z`. `None` beyond, rather than `aa`: doubling is one convention
/// among several and guessing it would put a wrong code in a book silently.
fn alpha(n: usize) -> Option<String> {
    if n > 26 {
        return None;
    }
    char::from_u32(b'a' as u32 + (n as u32 - 1)).map(String::from)
}

/// How one tier of a book names and numbers itself.
///
/// `path_id`, `number_code` and `title_prefix` all follow a pattern that
/// belongs to the tier rather than to the individual section, so the scheme is
/// configured once per project and swept across the book from there.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LevelScheme {
    /// The tier this entry governs.
    pub kind: SectionKind,
    /// Prepended to the ordinal to make a `path_id`: `ch` → `ch4`.
    pub path_prefix: String,
    /// The word this book uses for the tier, for composing a `title_prefix`:
    /// `Chapter` → `Chapter IV`.
    pub title_word: String,
    /// How `number_code` is rendered at this tier.
    #[serde(default)]
    pub code_style: CodeStyle,
    /// Whether this tier contributes a segment to `path_coded` at all.
    ///
    /// Dropped where the tier's codes carry no information: a book that numbers
    /// its chapters straight through its parts is already unambiguous at
    /// chapter level, and the library owner may well prefer `4.1` to `2.4.1`.
    /// The part is real structure -- it stays in `path_full` and in the outline
    /// -- but it is noise in a citation.
    ///
    /// Not always available. A book that restarts its chapter numbering inside
    /// each part collapses two chapters onto one coded path when the part tier
    /// is dropped, so the choice has to be checked against the composed paths
    /// rather than merely offered; see `structure_validate`.
    #[serde(default = "default_true")]
    pub in_path_coded: bool,
}

fn default_true() -> bool {
    true
}

impl LevelScheme {
    /// The scheme a tier falls back on where the project configures none.
    ///
    /// A fallback rather than a seed written into every new `project.toml`:
    /// seeding would leave books created before this existed with an empty
    /// scheme and books created after with a full one, and the Codex would
    /// behave differently on the two for no reason the operator can see. This
    /// way the configuration file stays empty until somebody has an opinion,
    /// and both kinds of book compose the same codes meanwhile.
    ///
    /// `title_word` is empty below `Section`, because no book prints
    /// "Subsubsection 1". An empty word composes a `title_prefix` of the bare
    /// code, which is what those tiers actually print.
    pub fn conventional(kind: SectionKind) -> LevelScheme {
        let (path_prefix, title_word) = match kind {
            SectionKind::Part => ("part", "Part"),
            SectionKind::Chapter => ("ch", "Chapter"),
            SectionKind::Section => ("sec", "Section"),
            SectionKind::Subsection => ("subsec", ""),
            SectionKind::Subsubsection => ("subsubsec", ""),
            SectionKind::Subsubsubsection => ("subsubsubsec", ""),
            SectionKind::Subsubsubsubsection => ("subsubsubsubsec", ""),
        };
        LevelScheme {
            kind,
            path_prefix: path_prefix.to_string(),
            title_word: title_word.to_string(),
            code_style: CodeStyle::Arabic,
            in_path_coded: true,
        }
    }
}

impl Project {
    /// This book's scheme for a tier, or the conventional one where it declares
    /// none.
    pub fn level_scheme(&self, kind: SectionKind) -> LevelScheme {
        self.levels
            .iter()
            .find(|level| level.kind == kind)
            .cloned()
            .unwrap_or_else(|| LevelScheme::conventional(kind))
    }

    /// The flow name this book marks as its default, if it marks one.
    ///
    /// `None` is a state the Codex has to report rather than work around: a
    /// parent organised into flows must name a default, so without a marked
    /// name there is nothing valid to assign and the operator has to mark one
    /// in the project overview first.
    pub fn default_flow_name(&self) -> Option<&str> {
        self.flows
            .iter()
            .find(|flow| flow.is_default)
            .map(|flow| flow.name.as_str())
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SectionKind {
    Part,
    Chapter,
    Section,
    Subsection,
    Subsubsection,
    Subsubsubsection,
    Subsubsubsubsection,
}

impl SectionKind {
    /// Every level, from the top of a book down.
    pub const ALL: [SectionKind; 7] = [
        SectionKind::Part,
        SectionKind::Chapter,
        SectionKind::Section,
        SectionKind::Subsection,
        SectionKind::Subsubsection,
        SectionKind::Subsubsubsection,
        SectionKind::Subsubsubsubsection,
    ];

    /// The tier one step down, or this one again at the bottom.
    ///
    /// Used where a node has to be given a level from its parent's -- a flow
    /// interposed under a chapter, for instance. Saturating rather than
    /// `Option`, because a book nested past the deepest level has a markup
    /// problem that a `None` here could neither describe nor fix.
    pub fn below(self) -> SectionKind {
        let index = Self::ALL.iter().position(|k| *k == self).unwrap_or(0);
        Self::ALL[(index + 1).min(Self::ALL.len() - 1)]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SectionKind::Part => "part",
            SectionKind::Chapter => "chapter",
            SectionKind::Section => "section",
            SectionKind::Subsection => "subsection",
            SectionKind::Subsubsection => "subsubsection",
            SectionKind::Subsubsubsection => "subsubsubsection",
            SectionKind::Subsubsubsubsection => "subsubsubsubsection",
        }
    }

    /// Parse a level by the name the MCP tools and the UI use for it.
    pub fn parse(name: &str) -> Option<SectionKind> {
        Self::ALL.into_iter().find(|k| k.as_str() == name)
    }
}

/// Map an hOCR block kind onto its structure-database counterpart.
///
/// `None` for the kinds that cannot anchor a section (`Paragraph`, `Image`,
/// `Table`, `List`); this mirrors [`crate::hocr_parser::HocrBlockKind::is_headline`].
impl From<crate::hocr_parser::HocrBlockKind> for Option<SectionKind> {
    fn from(kind: crate::hocr_parser::HocrBlockKind) -> Self {
        use crate::hocr_parser::HocrBlockKind as K;
        match kind {
            K::Part => Some(SectionKind::Part),
            K::Chapter => Some(SectionKind::Chapter),
            K::Section => Some(SectionKind::Section),
            K::Subsection => Some(SectionKind::Subsection),
            K::Subsubsection => Some(SectionKind::Subsubsection),
            K::Subsubsubsection => Some(SectionKind::Subsubsubsection),
            K::Subsubsubsubsection => Some(SectionKind::Subsubsubsubsection),
            K::Paragraph | K::Image | K::Table | K::List => None,
        }
    }
}

/// A node of the structure tree: a numbered section of the book, or a flow.
///
/// Which of the two it is is not stored. The parent's [`SubsectionType`] already
/// says whether its children are sections or flows, and a book cannot mix the
/// two under one parent, so a node's own kind is derivable from where it sits.
/// Recording it a second time would only create a pair of fields that can
/// disagree, and no reader would know which to believe. See
/// [`is_flow`](crate::routes::projects::structure_paths::is_flow).
///
/// The four fields below `title` all default: the structure loader
/// ([`crate::routes::projects::storage::try_load_structure_db`]) is deliberately
/// fallible, so a field required here would make every structure database
/// written before it existed unreadable, and the operator would meet an error
/// where their outline used to be. Same reasoning as [`Headline::kind`].
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Section {
    pub path_id: String,
    pub kind: SectionKind,
    pub title: String,
    /// The human-facing code this node contributes to a coded path: `IV`, not
    /// `Chapter IV` -- codes are joined with dots, so the level word would
    /// compose into `Chapter IV.4.1`.
    ///
    /// Required of every node but one, and unique among its siblings. The
    /// exception is a parent's default flow, which carries none: that is what
    /// makes the default flow transparent. `None` here is therefore either a
    /// default flow or a validation error, never a cue to fall back on
    /// `path_id` -- see `structure_validate`.
    #[serde(default)]
    pub number_code: Option<String>,
    /// The name alone, with the designation stripped: `The Mongol Invasion`.
    /// Absent where a book numbers a section without naming it.
    #[serde(default)]
    pub pure_title: Option<String>,
    /// The printed designation: `Chapter IV`. Normally composed from the
    /// level's `title_word` and this node's `number_code`, and stored only
    /// where a book breaks its own pattern -- `Part One`, `Appendix A`, a
    /// chapter the OCR renders as `IV ·`. Stored means overridden: it has to
    /// survive a later change to the level's `title_word`.
    #[serde(default)]
    pub title_prefix: Option<String>,
    /// The `path_id` of the default child flow, when `subsection_type` is
    /// `Flows`: the track a bare coded path resolves to, which the breadcrumb
    /// leaves out and the viewer opens inline.
    ///
    /// Obligatory whenever the children are flows, and absent when they are
    /// sections. It sits on the parent rather than as a flag on each flow
    /// because the invariant is about the sibling set -- exactly one default --
    /// which a per-node bool cannot enforce. Same reason `subsection_type` is
    /// here.
    #[serde(default)]
    pub subsection_default_flow: Option<String>,
    pub is_linked: bool,
    pub is_orphaned: bool,
    pub is_suggested: bool,
    pub headline: Option<SectionHeadline>,
    pub subsection_type: SubsectionType,
    pub subsections: Vec<Section>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct StructureDb {
    pub sections: Vec<Section>,
    pub headlines: Vec<Headline>,
}


mod optional_date {
    use serde::{Deserialize, Deserializer, Serializer};
    use time::{Date, Month};

    pub fn serialize<S>(date: &Option<Date>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match date {
            Some(date) => serializer.serialize_str(&format!(
                "{:04}-{:02}-{:02}",
                date.year(),
                date.month() as u8,
                date.day()
            )),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Date>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let Some(s) = Option::<String>::deserialize(deserializer)? else {
            return Ok(None);
        };

        let mut parts = s.splitn(3, '-');
        let year: i32 = parts
            .next()
            .ok_or_else(|| serde::de::Error::custom("missing year"))?
            .parse()
            .map_err(serde::de::Error::custom)?;
        let month: u8 = parts
            .next()
            .ok_or_else(|| serde::de::Error::custom("missing month"))?
            .parse()
            .map_err(serde::de::Error::custom)?;
        let day: u8 = parts
            .next()
            .ok_or_else(|| serde::de::Error::custom("missing day"))?
            .parse()
            .map_err(serde::de::Error::custom)?;

        let month = Month::try_from(month).map_err(serde::de::Error::custom)?;
        let date = Date::from_calendar_date(year, month, day).map_err(serde::de::Error::custom)?;

        Ok(Some(date))
    }
}
// ── WORK ITEMS ───────────────────────────────────────────────────────────────
//
// Small typed records attached to a book, a page or a section, written by
// either the user or an agent and closed by either. See
// `Documentation/Planning/WorkItems.md`.
//
// These are post-it notes, not source control: there is no history, no
// revision counter and no undo. Deliberate -- a work item is expected to live
// for days and be thrown away once the page it is about has been dealt with.

/// Who did something: the user at the keyboard, or an agent over MCP.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Worker {
    Human,
    Agent,
}

/// A worker, plus whatever name they go by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    pub by: Worker,
    /// Free text, typically a model name. Display only: `by` is the identity,
    /// and nothing may be decided from this field.
    #[serde(default)]
    pub label: Option<String>,
}

impl Actor {
    pub fn human() -> Self {
        Self { by: Worker::Human, label: None }
    }

    pub fn agent(label: Option<String>) -> Self {
        Self { by: Worker::Agent, label }
    }
}

/// Who a work item is waiting on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    Human,
    Agent,
    #[default]
    Anyone,
}

/// What a work item is attached to.
///
/// A generic level name, not an identity: what the item actually points at is
/// decided by the ids in [`WorkTarget`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum WorkScope {
    #[default]
    Book,
    Page,
    Section,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkItemKind {
    /// A dispatch from one worker to another; done once it has been read and
    /// acknowledged.
    Message,
    /// A note to self, where self is whoever comes back to this page.
    Note,
    /// This page, or these areas of it, is too poor to repair: scan it again.
    Rescan,
    /// The markup here is wrong, with instructions for putting it right.
    FixHocr,
    /// I cannot read this word -- what does it say?
    InterpretWord,
}

impl WorkItemKind {
    pub fn json_name(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Note => "note",
            Self::Rescan => "rescan",
            Self::FixHocr => "fix_hocr",
            Self::InterpretWord => "interpret_word",
        }
    }

    /// Every kind, for error messages that have to list them.
    pub const ALL: [Self; 5] = [
        Self::Message,
        Self::Note,
        Self::Rescan,
        Self::FixHocr,
        Self::InterpretWord,
    ];

    /// Whether this kind means anything away from a single page.
    ///
    /// Only a message and a note do: the other three name work on a scan, and
    /// a book-level "rescan this page" says nothing about which page.
    pub fn allows_scope(self, scope: WorkScope) -> bool {
        match self {
            Self::Message | Self::Note => true,
            Self::Rescan | Self::FixHocr | Self::InterpretWord => scope == WorkScope::Page,
        }
    }

    /// Whether this kind is meaningless without element ids.
    ///
    /// `Rescan` is not in here on purpose: no ids means the whole page, which
    /// is the commonest rescan request there is.
    pub fn requires_element_ids(self) -> bool {
        matches!(self, Self::FixHocr | Self::InterpretWord)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum WorkStatus {
    #[default]
    Open,
    Done,
}

/// What a work item points at.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct WorkTarget {
    pub scope: WorkScope,
    /// The page's scan stem (`side-011`), never its printed name. Pages are
    /// keyed by stem everywhere else -- routes, agent focus, hOCR paths -- and
    /// the printed name is looked up from the page database for display.
    #[serde(default)]
    pub page: Option<String>,
    /// A section's `path_id`, when the scope is a section.
    #[serde(default)]
    pub section: Option<String>,
    /// hOCR carea, block, line or word ids.
    ///
    /// These go stale: a merge, a split or a rescan renumbers them. Nothing
    /// repairs them and nothing treats a stale id as an error; the item's
    /// `excerpt` is what carries the meaning once an id no longer resolves.
    #[serde(default)]
    pub element_ids: Vec<String>,
}

/// One line of conversation on a work item.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorkReply {
    #[serde(flatten)]
    pub author: Actor,
    /// RFC 3339, UTC.
    pub at: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorkItem {
    /// Short and stable, e.g. `wi-11`. Agents cite these back to the user in
    /// prose, which is why they are not UUIDs.
    pub id: String,
    pub kind: WorkItemKind,
    pub status: WorkStatus,
    pub target: WorkTarget,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    /// What the text said when the item was written.
    ///
    /// The fallback for a tile whose element ids no longer resolve, and the
    /// reason a stale id is a shrug rather than a failure.
    #[serde(default)]
    pub excerpt: Option<String>,
    pub author: Actor,
    #[serde(default)]
    pub audience: Audience,
    /// RFC 3339, UTC.
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub closed_at: Option<String>,
    /// Who closed it. Both sides may, so this is how "the AI closed this" stays
    /// visible rather than silent.
    #[serde(default)]
    pub closed_by: Option<Worker>,
    #[serde(default)]
    pub replies: Vec<WorkReply>,
}

/// A project's work items, as `metadata/worknotes.json` holds them.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct WorkNotes {
    /// Shape version, so a later change has something to branch on. There is
    /// no migration machinery and this is not a revision counter.
    pub version: u32,
    /// The number the next item's id is made from. Monotonic, never reused, so
    /// an id in a chat transcript still means what it meant.
    pub next_id: u64,
    pub items: Vec<WorkItem>,
}

pub const WORK_NOTES_VERSION: u32 = 1;

impl Default for WorkNotes {
    fn default() -> Self {
        Self {
            version: WORK_NOTES_VERSION,
            next_id: 1,
            items: vec![],
        }
    }
}

// Name <-> value mappings for the work-item enums.
//
// Needed because the MCP tools take these as plain strings: schemars would
// happily generate an enum schema, but a mistyped value then comes back as a
// deserialisation error from inside rmcp rather than as a message that says
// what the accepted values are and which one the caller probably meant.

impl WorkItemKind {
    pub fn from_json_name(name: &str) -> Option<Self> {
        match name.trim() {
            "message" => Some(Self::Message),
            "note" => Some(Self::Note),
            "rescan" => Some(Self::Rescan),
            "fix_hocr" => Some(Self::FixHocr),
            "interpret_word" => Some(Self::InterpretWord),
            _ => None,
        }
    }
}

impl WorkScope {
    pub fn json_name(self) -> &'static str {
        match self {
            Self::Book => "book",
            Self::Page => "page",
            Self::Section => "section",
        }
    }

    pub fn from_json_name(name: &str) -> Option<Self> {
        match name.trim() {
            "book" => Some(Self::Book),
            "page" => Some(Self::Page),
            "section" => Some(Self::Section),
            _ => None,
        }
    }

    pub const ALL: [Self; 3] = [Self::Book, Self::Page, Self::Section];
}

impl WorkStatus {
    pub fn json_name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Done => "done",
        }
    }

    pub fn from_json_name(name: &str) -> Option<Self> {
        match name.trim() {
            "open" => Some(Self::Open),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

impl Audience {
    pub fn json_name(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
            Self::Anyone => "anyone",
        }
    }

    pub fn from_json_name(name: &str) -> Option<Self> {
        match name.trim() {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            "anyone" => Some(Self::Anyone),
            _ => None,
        }
    }

    pub const ALL: [Self; 3] = [Self::Human, Self::Agent, Self::Anyone];
}

impl Worker {
    pub fn json_name(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page database written before the Box hint was renamed.
    ///
    /// The variant is internally tagged, so the rename changed what serde looks
    /// for; without the alias every hint on every page already scanned would
    /// fail to parse, and `page_count` would report a damaged book.
    #[test]
    fn a_hint_stored_as_block_still_reads_as_a_box() {
        let legacy = r#"{
            "type": "block",
            "area": { "left": 100, "top": 200, "right": 900, "bottom": 400 }
        }"#;

        let hint: Hint = serde_json::from_str(legacy).expect("legacy hint must still parse");

        assert_eq!(hint.hint_type, HintType::Box);
        assert_eq!(hint.area, PixelRect { left: 100, top: 200, right: 900, bottom: 400 });
    }

    /// The old spelling is read, never written: one save migrates the file.
    #[test]
    fn a_box_hint_is_written_as_box() {
        let hint = Hint {
            hint_type: HintType::Box,
            area: PixelRect { left: 1, top: 2, right: 3, bottom: 4 },
        };

        let json = serde_json::to_string(&hint).unwrap();

        assert!(json.contains(r#""type":"box""#), "{json}");
        assert!(!json.contains("block"), "{json}");
    }

    /// `project.toml` files carry the camelCase key, and [`EditorPalette`] is
    /// defaulted as a whole -- so a missed alias would not fail, it would quietly
    /// hand back the default purple. Hence the assertion on the colour itself.
    #[test]
    fn a_palette_written_with_hint_block_color_keeps_its_colour() {
        let legacy = r#"hintBlockColor = "rgba(10, 20, 30, 1)""#;

        let palette: EditorPalette = toml::from_str(legacy).expect("legacy palette must parse");

        assert_eq!(palette.hint_box_color, "rgba(10, 20, 30, 1)");
    }
}
