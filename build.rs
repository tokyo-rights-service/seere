mod windows_resource;

use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{FilterType, crop_imm, resize},
};
use std::{env, fs, path::PathBuf};

fn main() {
    for path in ["build.rs", "windows_resource.rs", "assets/seere.png"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sheet = image::open("assets/seere.png")
        .expect("seere brand sheet")
        .into_rgba8();
    assert_eq!(
        sheet.dimensions(),
        (1254, 1254),
        "check brand sheet coordinates"
    );

    // The left panel contains the full mascot and the original wordmark.
    let panel = crop_imm(&sheet, 30, 123, 840, 1050).to_image();
    let mascot = resize(&panel, 504, 630, FilterType::Lanczos3);
    fs::write(out.join("mascot.rgba"), mascot.as_raw()).unwrap();

    // Pack the lower-right app badge with transparent corners for desktop launchers.
    let mut badge = crop_imm(&sheet, 880, 664, 306, 302).to_image();
    for (x, y, pixel) in badge.enumerate_pixels_mut() {
        let dx = x.abs_diff(x.clamp(71, 234)) as f32;
        let dy = y.abs_diff(y.clamp(71, 230)) as f32;
        pixel[3] = (255.0 * (71.0 - dx.hypot(dy)).clamp(0.0, 1.0)) as u8;
    }
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let mut frames = Vec::new();
    for size in [16, 24, 32, 48, 64, 128, 256] {
        let icon = resize(&badge, size, size, FilterType::Lanczos3);
        if size == 256 {
            fs::write(out.join("icon.rgba"), icon.as_raw()).unwrap();
            if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
                icon.save(out.join("seere.png"))
                    .expect("write macOS app icon");
            }
        }
        if windows {
            frames.push(
                IcoFrame::as_png(icon.as_raw(), size, size, ExtendedColorType::Rgba8).unwrap(),
            );
        }
    }
    if windows {
        let ico = out.join("seere.ico");
        IcoEncoder::new(fs::File::create(&ico).unwrap())
            .encode_images(&frames)
            .unwrap();
        windows_resource::embed(&ico);
    }
}
