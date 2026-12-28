//! Drawings (SVG) with as many pixels as they take on this screen, so that they are sharp.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Global, ImageSource, size};

#[derive(Default)]
struct Drawn(HashMap<(Arc<str>, i32), Option<ImageSource>>);
impl Global for Drawn {}

/// `svg` for a square of `side` on a screen of this scale. Drawn once and kept.
pub fn draw(svg: &Arc<str>, side: f32, scale: f32, cx: &mut App) -> Option<ImageSource> {
    let width = (side * scale).round() as i32;
    let key = (svg.clone(), width);
    if let Some(drawn) = cx.default_global::<Drawn>().0.get(&key) {
        return drawn.clone();
    }
    let renderer = cx.svg_renderer();
    let pixels = size(gpui::DevicePixels(width), gpui::DevicePixels(width));
    let drawn = renderer
        .parse_svg(svg.as_bytes())
        .and_then(|svg| renderer.render_parsed(&svg, gpui::SvgSize::Size(pixels)))
        .inspect_err(|err| log::warn!("a drawing: {err}"))
        .ok()
        .map(ImageSource::Render);
    cx.default_global::<Drawn>().0.insert(key, drawn.clone());
    drawn
}
