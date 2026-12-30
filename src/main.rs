#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
#[macro_use]
mod i18n;
mod bridge;
mod delimited;

fn bridge_hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    ring::hmac::sign(&key, data).as_ref().try_into().unwrap()
}

mod engine;
mod excel;
mod export;
mod grid;
mod headings;
mod parts_ui;
mod placement;
mod structure;
#[derive(Clone, Debug)]
pub struct ImportOptions {
    pub encoding: String,
    pub delimiter: Option<char>,
    pub header: Option<usize>,
    pub sheet: Option<String>,
    pub strict: bool,
}
impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            encoding: String::new(),
            delimiter: None,
            header: Some(1),
            sheet: None,
            strict: false,
        }
    }
}
pub enum Input {
    Header {
        names: Vec<String>,
        format: String,
    },
    Row {
        line: u64,
        values: Vec<Option<String>>,
    },
    Sheets(Vec<String>),
    Widen(usize),
}
mod app;
mod compare_ui;
mod jobs;
mod updates;
mod welcome;

fn main() -> eframe::Result<()> {
    let languages = i18n::Languages::load(updates::data_dir());
    updates::init();
    let files = std::env::args_os()
        .skip(1)
        .map(std::path::PathBuf::from)
        .collect::<Vec<_>>();
    let placement = placement::Placement::load(0, 1.);
    // Keep the bundle's Dock icon. Omitting the icon would select eframe's own.
    #[cfg(target_os = "macos")]
    let icon = eframe::egui::IconData::default();
    #[cfg(not(target_os = "macos"))]
    let icon = eframe::egui::IconData {
        rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
        width: 256,
        height: 256,
    };
    let options = eframe::NativeOptions {
        viewport: placement.builder.clone().with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "seere",
        options,
        Box::new(move |cc| {
            let queue = jobs::Queue::start()?;
            Ok(Box::new(app::Desktop::new(
                &cc.egui_ctx,
                queue,
                files,
                languages,
                placement,
            )))
        }),
    )
}
