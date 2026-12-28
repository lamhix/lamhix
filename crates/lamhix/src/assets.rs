//! Files GPUI loads by path: vector icons drawn with `svg()`, embedded in the binary.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

pub const SEARCH_ICON: &str = "icons/search.svg";
pub const SETTINGS_ICON: &str = "icons/settings.svg";
pub const AI_ICON: &str = "icons/ai.svg";
pub const BACK_ICON: &str = "icons/back.svg";
pub const LEAVE_ICON: &str = "icons/leave.svg";

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            SEARCH_ICON => Some(Cow::Borrowed(include_bytes!("../resources/search.svg"))),
            SETTINGS_ICON => Some(Cow::Borrowed(include_bytes!("../resources/settings.svg"))),
            AI_ICON => Some(Cow::Borrowed(include_bytes!("../resources/ai.svg"))),
            BACK_ICON => Some(Cow::Borrowed(include_bytes!("../resources/back.svg"))),
            LEAVE_ICON => Some(Cow::Borrowed(include_bytes!("../resources/leave.svg"))),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![
            SEARCH_ICON.into(),
            SETTINGS_ICON.into(),
            AI_ICON.into(),
            BACK_ICON.into(),
            LEAVE_ICON.into(),
        ])
    }
}
