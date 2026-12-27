//! Runtime snapshot to Feishu Card JSON 2.0 renderer.

use crabui::{Diagnostic, RuntimeSnapshot};
use serde_json::json;

use crate::card::FeishuCard;

pub(crate) struct Rendered {
    pub(crate) card: FeishuCard,
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Renders one runtime snapshot into a Feishu Card JSON 2.0 document.
pub(crate) fn render_snapshot(_snapshot: &RuntimeSnapshot) -> Rendered {
    let json = json!({
        "schema": "2.0",
        "config": {"update_multi": true},
        "body": {"elements": [{"tag": "markdown", "content": "…"}]},
    });
    Rendered {
        card: FeishuCard::new(json, "…".to_owned()),
        diagnostics: Vec::new(),
    }
}
