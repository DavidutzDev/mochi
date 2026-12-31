//! This module's steps in the tour: its views with made-up data, and the
//! release each feature came in. See the tour module.

use mochi_core::ContributionSpec;
use serde_json::json;

pub fn steps() -> Vec<ContributionSpec> {
    vec![
        ContributionSpec::new("tour", "step", "home", "ControlCenter", "The control center")
            .icon("space_dashboard")
            .order(10)
            .options(json!({
                "chapter": "panels",
                "since": "0.0.1",
                "caption": "The control center: a card for each thing worth a glance, and the pages you pin below. The pencil adds, moves and removes cards. Bind mochi ipc control-center toggle to a key.",
                "payload": {
                    "page": "home",
                    "width": 860,
                    "height": 420
                }
            })),
        ContributionSpec::new("tour", "step", "pages", "ControlCenter", "All pages")
            .icon("apps")
            .order(11)
            .options(json!({
                "chapter": "panels",
                "since": "0.5.5",
                "caption": "All pages has yours and those of modules and plugins, and a pin puts one in the bar below. New page makes one of your own, for games or work, with the cards you pick.",
                "payload": {
                    "page": "pages",
                    "width": 860,
                    "height": 420
                }
            })),
    ]
}
