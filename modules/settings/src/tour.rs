//! This module's steps in the tour: its views with made-up data, and the
//! release each feature came in. See the tour module.

use mochi_core::ContributionSpec;
use serde_json::json;

pub fn steps() -> Vec<ContributionSpec> {
    vec![
        ContributionSpec::new("tour", "step", "panel", "Panel", "Settings")
            .icon("settings")
            .order(10)
            .options(json!({
                "chapter": "settings",
                "since": "0.5.5",
                "caption": "Settings: every option of Mochi, applied as you change it. Basics has the ones most people change first, and the search takes everyday words, like \"how long popup\". Your changes are listed at the bottom, to undo or to copy as Nix or TOML.",
                "payload": {
                    "section": "basics",
                    "option": ""
                }
            })),
        ContributionSpec::new("tour", "step", "preview", "Panel", "Preview")
            .icon("visibility")
            .order(11)
            .options(json!({
                "chapter": "settings",
                "since": "0.0.8",
                "caption": "Preview tries changes without keeping them: they apply at once, and Keep or Drop decides. A reload drops them too.",
                "payload": {
                    "section": "layout",
                    "option": ""
                }
            })),
        ContributionSpec::new("tour", "step", "bento", "Panel", "Discover")
            .icon("storefront")
            .order(12)
            .options(json!({
                "chapter": "settings",
                "since": "0.5.5",
                "caption": "Plugins, themes and whole setups other people share. A plugin or a theme installs with one click, and Installed says when one has an update. It stays off until you turn Bento on.",
                "payload": {
                    "section": "bento",
                    "option": ""
                }
            })),
        ContributionSpec::new("tour", "step", "about", "Panel", "About")
            .icon("info")
            .order(13)
            .options(json!({
                "chapter": "settings",
                "since": "0.0.9",
                "caption": "About says which Mochi runs, on what system, and how it's doing. Copy details puts it all in a bug report.",
                "payload": {
                    "section": "about",
                    "option": ""
                }
            })),
    ]
}
