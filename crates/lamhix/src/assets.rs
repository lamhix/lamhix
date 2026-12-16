//! Files GPUI loads by path: vector icons drawn with `svg()`, embedded in the binary.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

pub const SEARCH_ICON: &str = "icons/search.svg";

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            SEARCH_ICON => Some(Cow::Borrowed(include_bytes!("../resources/search.svg"))),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![SEARCH_ICON.into()])
    }
}
