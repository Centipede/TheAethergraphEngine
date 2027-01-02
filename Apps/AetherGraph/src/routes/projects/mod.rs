pub mod models;
pub mod forms;
pub mod storage;
pub mod images;
pub mod handlers_web;
pub mod handlers_api;
pub mod handlers_api_pdf;
pub mod handlers_api_pdf_text;
pub mod handlers_api_hocr;
pub mod hint_boxes;
pub mod pages_ops;
pub mod hocr_edit;
pub mod structure_sync;
pub mod structure_paths;
pub mod structure_validate;
pub mod structure_edit;
pub mod section_map;
pub mod section_compile;
pub mod export;
pub mod structure_commit;
mod structure_fixtures;
pub mod worknotes;
pub mod handlers_api_worknotes;
pub mod agent_files;
pub mod handlers_api_agent;
pub mod handlers_api_compile;
pub mod handlers_api_export;

#[allow(dead_code)]
fn parse_date(s: &str) -> Option<time::Date> {
    let mut parts = s.splitn(3, '-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    let month = time::Month::try_from(month).ok()?;
    time::Date::from_calendar_date(year, month, day).ok()
}
