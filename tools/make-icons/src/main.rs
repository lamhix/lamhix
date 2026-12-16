//! Run from the repository root: `cargo run --manifest-path tools/make-icons/Cargo.toml`.
//! Writes every icon file Lamhix ships, from the two SVG masters in `assets/`.

use std::fs;
use std::path::Path;

use resvg::{tiny_skia, usvg};

fn render(svg: &Path, side: u32) -> tiny_skia::Pixmap {
    let data = fs::read(svg).expect("read svg");
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default(), &usvg::Resolvers::default()).expect("parse svg");
    let mut pixmap = tiny_skia::Pixmap::new(side, side).unwrap();
    let scale = side as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

/// Straight (not premultiplied) RGBA, what ICO, ICNS and tray icons want.
fn rgba(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

fn main() {
    // `make-icons render <in.svg> <out.png> <side>` renders one file, for trying designs.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("render") {
        let side = args[4].parse().expect("side in pixels");
        render(Path::new(&args[2]), side).save_png(&args[3]).unwrap();
        return;
    }
    let assets = Path::new("assets");
    let icon = assets.join("icon.svg");
    let mark = assets.join("mark.svg");
    // Files the app embeds live inside its crate, so it still builds once published.
    let embedded = Path::new("crates/lamhix/resources");
    fs::create_dir_all(embedded).unwrap();

    // PNGs for the README, Linux desktop files and the macOS bundle.
    for side in [512, 256, 128] {
        render(&icon, side)
            .save_png(assets.join(format!("lamhix-{side}.png")))
            .unwrap();
    }

    // Windows executable icon.
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for side in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        let image = ico::IconImage::from_rgba_data(side, side, rgba(&render(&icon, side)));
        dir.add_entry(ico::IconDirEntry::encode(&image).unwrap());
    }
    dir.write(fs::File::create(embedded.join("lamhix.ico")).unwrap())
        .unwrap();

    // macOS bundle icon.
    let mut family = icns::IconFamily::new();
    for side in [16, 32, 64, 128, 256, 512, 1024] {
        let image =
            icns::Image::from_data(icns::PixelFormat::RGBA, side, side, rgba(&render(&icon, side)))
                .unwrap();
        family.add_icon(&image).unwrap();
    }
    family
        .write(fs::File::create(assets.join("lamhix.icns")).unwrap())
        .unwrap();

    // Tray / notification area: the bare mark reads better than the tile when tiny.
    for side in [16, 32] {
        fs::write(
            embedded.join(format!("tray-{side}.rgba")),
            rgba(&render(&mark, side)),
        )
        .unwrap();
    }
    // The window's footer shows the mark too.
    fs::copy(&mark, embedded.join("mark.svg")).unwrap();
    println!("icons written to assets/ and crates/lamhix/resources/");
}
