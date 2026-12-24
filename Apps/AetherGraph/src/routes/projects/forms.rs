use crate::app_settings::{LocalTesseractSettings, OcrBackend};
use crate::ocr_poll::ServerStatus;
use serde::{Deserialize, Serialize};
use crate::hocr_parser::{HocrBbox, AddBlockType, DetectionThresholds};
use crate::hocr_parser::horizontal_tb::{HorizontalTbCluster, HorizontalTbOptions};

#[derive(Deserialize, Serialize, Clone)]
pub struct OcrServerData {
    pub host: String,
    pub port: u16,
}

#[derive(Deserialize, Serialize)]
pub struct OcrSettingsUpdate {
    #[serde(default)]
    pub server_1: Option<OcrServerData>,
    #[serde(default)]
    pub server_2: Option<OcrServerData>,
    /// Which backend actually runs recognition.
    #[serde(default)]
    pub backend: OcrBackend,
    #[serde(default)]
    pub local: LocalTesseractSettings,
}

#[derive(Deserialize, Serialize)]
pub struct SettingsUpdate {
    #[serde(default)]
    pub openai_api_key: Option<String>,
    #[serde(default)]
    pub perplexity_api_key: Option<String>,
    #[serde(default)]
    pub ocr: Option<OcrSettingsUpdate>,
    #[serde(default)]
    pub pdf: Option<crate::app_settings::PdfSettings>,
}

#[derive(Deserialize, Serialize)]
pub struct SettingsResponse {
    pub openai_api_key_set: bool,
    pub perplexity_api_key_set: bool,
    pub ocr_server_1: Option<OcrServerData>,
    pub ocr_server_2: Option<OcrServerData>,
    pub ocr_backend: OcrBackend,
    pub ocr_local: LocalTesseractSettings,
    pub ocr_server_1_status: ServerStatus,
    pub ocr_server_2_status: ServerStatus,
    pub pdf: crate::app_settings::PdfSettings,
}

/// Whether the configured local Tesseract can actually be run, so a missing
/// install or a typo in the path shows up in Settings rather than on the first
/// scan. The sibling of [`PdfAvailability`].
#[derive(Serialize)]
pub struct OcrLocalAvailability {
    pub available: bool,
    /// The binary that was probed, after defaulting to `tesseract`.
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Where Tesseract keeps its language data, so it is clear where a missing
    /// language pack would have to go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tessdata_dir: Option<String>,
    pub languages: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}


fn default_language() -> String {
    "eng".to_string()
}

#[derive(Deserialize, Serialize)]
pub struct ScanRequest {
    pub indices: Vec<usize>,
    #[serde(default)]
    pub force: bool,
    #[serde(default = "default_language")]
    pub language: String,
}

#[derive(Deserialize, Serialize)]
pub struct ChangeTextRequest {
    pub text: String,
    /// How sure of the new text the caller is, 0 to 100. Left out, the word keeps the
    /// confidence the recogniser gave it.
    #[serde(default)]
    pub wconf: Option<i32>,
}

#[derive(Deserialize, Serialize)]
pub struct RescanRequest {
    #[serde(default = "default_language")]
    pub language: String,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct ScanPageResult {
    pub scan: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
pub enum JobState {
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct ScanJobStatus {
    pub total_pages: usize,
    pub processed_pages: usize,
    pub status: JobState,
    pub results: Vec<ScanPageResult>,
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct ScanResponse {
    pub results: Vec<ScanPageResult>,
}

#[derive(Deserialize, Serialize)]
pub struct ScanConflict {
    pub pages: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub struct CreateProject {
    pub name: String,
    pub machine_name: String,
}

#[derive(Deserialize, Serialize)]
pub struct IngestQuery {
    pub after: Option<usize>,
    pub before: Option<usize>,
}

#[derive(Deserialize, Serialize)]
pub struct AddRequest {
    pub to_carea: Option<String>,
    pub to_block: Option<String>,
    pub to_line: Option<String>,
    pub bbox: HocrBbox,
    pub block_type: Option<AddBlockType>,
    pub text: Option<String>,
    pub shrink_wrap_carea: Option<bool>,
    pub erase_underneath: Option<bool>,
    pub erase_overlap: Option<u8>
}

#[derive(Deserialize, Serialize)]
pub struct RemoveRequest {
    pub indices: Vec<usize>,
}

#[derive(Deserialize, Serialize)]
pub struct MergeRequest {
    pub other_id: String,
}

#[derive(Deserialize, Serialize)]
pub struct MergeItemsRequest {
    pub item_ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub struct SplitRequest {
    pub before_id: String,
    pub after_id: String,
}

#[derive(Deserialize, Serialize)]
pub struct MorphRequest {
    #[serde(default)]
    pub item_ids: Vec<String>,
    pub turn_into: String,
    #[serde(default)]
    pub merge: bool,
}

/// What the carea clusters endpoint answers with.
///
/// The clusters are the parser's own types rather than a shape of this layer's own: the
/// agent-facing views in `mcp::dto` carry the schema an MCP tool contracts on, and
/// mirroring them here would be two descriptions of one thing, drifting apart.
/// `options` is echoed back so that a sweep over the thresholds documents itself.
#[derive(Serialize)]
pub struct CareaClustersResponse {
    pub body_leading: Option<f32>,
    pub options: HorizontalTbOptions,
    pub clusters: Vec<HorizontalTbCluster>,
}

#[derive(Deserialize, Serialize)]
pub struct AutoAssistRequest {
    pub stems: Vec<String>,
    #[serde(default)]
    pub carea_ids: Option<Vec<String>>,
}

/// The pages a deliberate structure reconcile should cover.
///
/// Distinct from [`AutoAssistRequest`], which would also accept a `carea_ids`
/// this operation has no meaning for: headlines are per block, found by reading
/// the page, never nominated by the caller.
#[derive(Deserialize, Serialize)]
pub struct SyncHeadlinesRequest {
    pub stems: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub struct AutoBridgeRequest {
    pub thresholds: DetectionThresholds,
    pub flow_set: Option<Vec<String>>,
}
/// Where an agent says it is working, as polled by the UI so the view can follow along.
///
/// `age_seconds` exists so the UI can ignore stale focus: without it, an agent that stops
/// mid-task would leave the "agent is driving" indicator lit and the view hijacked.
#[derive(Serialize)]
pub struct AgentFocusResponse {
    pub machine_name: String,
    /// Scan stem, which is also the `:page` route param.
    pub page: String,
    pub mode: String,
    pub seq: u64,
    pub age_seconds: u64,
}

// ── PDF ingestion ────────────────────────────────────────────────────────

/// Whether PDF import can run at all, so the UI can disable it with a reason
/// instead of failing at the first click.
#[derive(Serialize)]
pub struct PdfAvailability {
    pub available: bool,
    /// Which renderer answered, so a reader can see why the text-layer options
    /// are or are not on offer.
    pub backend: crate::pdf::PdfRenderBackend,
    /// Whether this backend can take a PDF's own text layer. The frontend gates
    /// on this one flag rather than knowing which backends can do what.
    pub can_extract_text: bool,
    /// Platform filename of the shared library, e.g. `libpdfium.so`. `null` for
    /// a renderer that has no library -- Hayro is compiled in.
    pub library: Option<String>,
    /// The pdfium-binaries release these bindings are pinned to, likewise.
    pub pinned_release: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A source PDF stored in the project, ready to probe and import from.
#[derive(Deserialize, Serialize, Clone)]
pub struct PdfSourceResponse {
    /// Filename as stored under `pages/sources/`.
    pub name: String,
    pub size_bytes: u64,
    pub page_count: u16,
}

#[derive(Deserialize)]
pub struct PdfProbeQuery {
    pub dpi: Option<u32>,
}

/// Everything the import dialog needs to show before committing.
#[derive(Serialize)]
pub struct PdfProbeResponse {
    pub name: String,
    pub page_count: u16,
    pub has_text_layer: bool,
    /// What *sort* of text layer, so the UI can say whether this is the
    /// typesetter's own text or somebody else's OCR painted over a scan.
    pub text_layer: crate::pdf::TextLayerKind,
    pub pages: Vec<crate::pdf::PdfProbePage>,
    pub dpi: u32,
    /// Filename to prefill the "first page filename" field with: continues
    /// the project's existing numbering when there is one.
    pub suggested_first_filename: String,
}

#[derive(Deserialize)]
pub struct PdfPreviewQuery {
    pub page: u16,
    pub dpi: Option<u32>,
    pub grayscale: Option<bool>,
}

#[derive(Deserialize)]
pub struct PdfTextQuery {
    pub page: u16,
}

#[derive(Serialize)]
pub struct PdfTextResponse {
    pub page: u16,
    pub text: String,
    pub has_text: bool,
}

/// Ask for the names a given set of options would produce, without importing.
/// Lets the dialog echo the first and last filename as the user types.
#[derive(Deserialize)]
pub struct PdfNamePreviewRequest {
    pub source: String,
    #[serde(default)]
    pub first_page_filename: String,
    #[serde(default)]
    pub from_page: Option<u16>,
    #[serde(default)]
    pub to_page: Option<u16>,
    #[serde(default)]
    pub format: Option<crate::pdf::PdfImageFormat>,
}

#[derive(Serialize)]
pub struct PdfNamePreviewResponse {
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
    /// Names that already exist in the project; non-empty means the import
    /// would be refused.
    pub conflicts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct PdfImportRequest {
    /// Filename of a source previously uploaded to `pages/sources/`.
    pub source: String,
    /// Inclusive, zero-based page range. Omitted means the whole document.
    #[serde(default)]
    pub from_page: Option<u16>,
    #[serde(default)]
    pub to_page: Option<u16>,
    /// Filename for the first imported page, e.g. `side-437`.
    pub first_page_filename: String,
    #[serde(default)]
    pub dpi: Option<u32>,
    #[serde(default)]
    pub format: Option<crate::pdf::PdfImageFormat>,
    #[serde(default)]
    pub grayscale: Option<bool>,
    /// Also turn the PDF's text layer into hOCR as each page is rendered.
    ///
    /// Whole-page only: a page being imported has no crop and no hints yet, so
    /// there is nothing to respect. Rerun it from Recognise once the book has
    /// been through Crop and Hint.
    #[serde(default)]
    pub import_text: bool,
    /// Insert position, mirroring [`IngestQuery`]. Both set is a bad request;
    /// neither appends.
    #[serde(default)]
    pub after: Option<usize>,
    #[serde(default)]
    pub before: Option<usize>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct PdfImportPageResult {
    /// Zero-based page index within the source PDF.
    pub pdf_page: u16,
    pub scan: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Progress of a PDF import.
///
/// A sibling of [`ScanJobStatus`] rather than a reuse of it: that type's
/// `results` are OCR outcomes keyed by scan name, which says nothing about
/// which PDF page a row came from.
#[derive(Deserialize, Serialize, Clone)]
pub struct PdfImportJobStatus {
    pub source: String,
    pub total_pages: usize,
    pub processed_pages: usize,
    pub status: JobState,
    pub results: Vec<PdfImportPageResult>,
    pub error: Option<String>,
}

/// Returned with 409 when the requested names overlap existing scans.
#[derive(Serialize)]
pub struct PdfImportConflict {
    pub error: String,
    pub conflicts: Vec<String>,
}

// ── STRUCTURE ────────────────────────────────────────────────────────────────
//
// What the Codex sends for each of the three structure operations. Each goes
// through `structure_edit`, the same functions the MCP tools call, so that the
// screen and the agent cannot drift into two conventions for the same job.

/// Properties for a set of sections, and optionally a change to how their
/// children are organised.
///
/// A field left out is not touched; a field already set is left alone and
/// reported unless `reassign` says otherwise. There is no way to clear a field
/// here, because every one of these is either required or an optional override
/// whose absence is expressed by never having set it.
#[derive(Deserialize, Serialize)]
pub struct SectionPropertiesRequest {
    /// The sections to write, by `path_full`. The properties pane edits the
    /// table's whole pick, and the same names across different parents --
    /// `ch1.notes`, `ch2.notes` -- are the ordinary case rather than a mistake.
    pub sections: Vec<String>,
    #[serde(default)]
    pub path_id: Option<String>,
    #[serde(default)]
    pub number_code: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub pure_title: Option<String>,
    #[serde(default)]
    pub title_prefix: Option<String>,
    /// Switching this is not a relabelling: see
    /// [`crate::routes::projects::structure_edit::set_subsection_type`].
    #[serde(default)]
    pub subsection_type: Option<crate::routes::projects::models::SubsectionType>,
    /// Overwrite values that are already set.
    #[serde(default)]
    pub reassign: bool,
}

/// Add parallel tracks to a set of sections, or take them off again.
#[derive(Deserialize, Serialize)]
pub struct FlowsRequest {
    /// The sections to reorganise, by `path_full`. The whole selection in one
    /// request: the tree is written once either way, and a half-applied
    /// reorganisation is worse than none.
    pub sections: Vec<String>,
    /// The tracks, by name, from the project's flow vocabulary.
    pub flow_names: Vec<String>,
    /// False adds, true removes. One field rather than two routes, because the
    /// two are the same operation read in opposite directions and the Codex
    /// offers them as one pair of buttons.
    #[serde(default)]
    pub remove: bool,
    /// Remove a track that still holds sections, discarding them. There is no
    /// undo, so the button that sets this asks first.
    #[serde(default)]
    pub discard_contents: bool,
}

/// Sweep one level's codes.
#[derive(Deserialize, Serialize)]
pub struct NumberingRequest {
    pub level: crate::routes::projects::models::SectionKind,
    /// Limit the sweep to one subtree, by `path_full`.
    #[serde(default)]
    pub under: Option<String>,
    #[serde(default)]
    pub reassign: bool,
}

/// Headlines the Codex is turning into sections.
#[derive(Deserialize, Serialize)]
pub struct AddSectionsRequest {
    /// Where they go: a section's `path_full`, or null for the root of the
    /// book. Two selections meet in this request -- the section picked in the
    /// table, and the headings picked in the outline.
    #[serde(default)]
    pub parent: Option<String>,
    /// The headings, in the order they should be added, each as it appears in
    /// `StructureDb::headlines`.
    pub headlines: Vec<HeadlineRef>,
}

/// OrganiseSectionsRequest names the StructureDb headlines the Codex is to file
/// under the Sections they belong to.
///
/// No parent: that is the whole point. Where each heading hangs is worked out
/// from where it sits in the book, which is the one thing the operator cannot
/// do in bulk by hand.
#[derive(Deserialize, Serialize)]
pub struct OrganiseSectionsRequest {
    /// The headings, in any order -- they are sorted into reading order before
    /// anything is placed.
    pub headlines: Vec<HeadlineRef>,
    /// Report what would happen and write nothing. Bulk nesting has no undo, so
    /// the Codex offers the placement list before the press that keeps it.
    #[serde(default)]
    pub preview: bool,
}

#[derive(Deserialize, Serialize)]
pub struct HeadlineRef {
    /// The printed page name, as the headline row holds it.
    pub page: String,
    pub block_id: String,
}

/// Sections to delete.
#[derive(Deserialize, Serialize)]
pub struct DeleteSectionsRequest {
    pub sections: Vec<String>,
    /// Delete a section that still holds subsections, taking them with it.
    /// There is no undo, so the button that sets this asks first.
    #[serde(default)]
    pub with_subsections: bool,
}
