use eframe::egui::{self, Color32, RichText, Stroke, Ui, vec2};
pub const CREAM: Color32 = Color32::from_rgb(255, 246, 239);
const VIOLET: Color32 = Color32::from_rgb(112, 60, 106);
const LILAC: Color32 = Color32::from_rgb(161, 99, 164);
const INK: Color32 = Color32::from_rgb(67, 41, 68);
const MUTED: Color32 = Color32::from_rgb(104, 84, 105);

pub fn load(ctx: &egui::Context) -> egui::TextureHandle {
    ctx.load_texture(
        "seere",
        egui::ColorImage::from_rgba_unmultiplied(
            [504, 630],
            include_bytes!(concat!(env!("OUT_DIR"), "/mascot.rgba")),
        ),
        egui::TextureOptions::LINEAR,
    )
}

pub fn show(ui: &mut Ui, artwork: &egui::TextureHandle) -> bool {
    let rect = ui.available_rect_before_wrap();
    let (ink, muted) = if ui.visuals().dark_mode {
        (ui.visuals().strong_text_color(), ui.visuals().text_color())
    } else {
        (INK, MUTED)
    };
    let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
    if hovering {
        ui.painter().rect_stroke(
            rect.shrink(8.),
            12.,
            Stroke::new(1.5_f32, LILAC),
            egui::StrokeKind::Inside,
        );
    }
    let compact = rect.height() < 330.;
    let art_height = (rect.height() - 205.).clamp(0., 315.);
    let space = if compact { 12.0 } else { 20.0 };
    let title_size = (rect.width() / 15.).clamp(14., 23.);
    let used = art_height + 3. * space + title_size + 94.;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        ui.add_space(((rect.height() - used) * 0.47).max(0.));
        if art_height >= 80. {
            ui.image((artwork.id(), vec2(art_height * 0.8, art_height)));
            ui.add_space(space);
        }
        ui.label(
            RichText::new(if hovering {
                tr!(
                    "ここにドロップして開く",
                    "Drop here to open",
                    "松开即可打开",
                    "여기에 놓아 열기"
                )
            } else {
                tr!(
                    "ファイルやフォルダをここにドロップ",
                    "Drop files or folders here",
                    "将文件或文件夹拖放到此处",
                    "여기에 파일이나 폴더를 끌어다 놓으세요"
                )
            })
            .size(title_size)
            .strong()
            .color(ink),
        );
        ui.add_space(8.);
        ui.label(
            RichText::new("CSV  /  TSV  /  TXT  /  XLSX")
                .size(14.)
                .color(muted),
        );
        ui.add_space(space);
        let open = ui
            .add(
                egui::Button::new(
                    RichText::new(tr!("ファイルを開く", "Open files", "打开文件", "파일 열기"))
                        .size(15.)
                        .color(Color32::WHITE),
                )
                .min_size(vec2(178., 42.))
                .corner_radius(8)
                .fill(VIOLET),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
        ui.add_space(space);
        ui.label(
            RichText::new(tr!(
                "読み取り専用  ・  この端末内で処理",
                "Read-only  ·  Processed on this device",
                "只读  ·  在本机处理",
                "읽기 전용  ·  이 기기에서 처리"
            ))
            .size(13.)
            .color(muted),
        );
        open
    })
    .inner
}
