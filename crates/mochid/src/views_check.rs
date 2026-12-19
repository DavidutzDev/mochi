//! A test that every view a builtin module names is one mochi-ui draws, and
//! the reverse: each module's `VIEWS` list against mochi-ui's registry. A
//! view a module names but mochi-ui lacks would log "the module has no such
//! view" on someone's screen instead of failing the build.

use std::collections::BTreeSet;

use mochi_core::Assets;

use crate::modules::builtin;

/// The registry's modules with no backend module: the daemon's own views.
const DAEMON: &str = "mochi";

#[test]
fn every_named_view_is_registered_and_the_reverse() {
    let registry = mochi_ui::registry().names();
    let modules = builtin();
    let mut problems = Vec::new();

    for module in &modules {
        let id = module.id();
        let Assets::Names(names) = module.assets() else {
            problems.push(format!("{id}: a builtin module lists its views by name"));
            continue;
        };
        let named: BTreeSet<&str> = names.iter().copied().collect();
        let drawn: BTreeSet<&str> = registry
            .iter()
            .filter(|(module, _)| module == id)
            .map(|(_, view)| view.as_str())
            .collect();
        for view in named.difference(&drawn) {
            problems.push(format!(
                "{id}/{view} is in VIEWS, but mochi-ui has no such view"
            ));
        }
        for view in drawn.difference(&named) {
            problems.push(format!(
                "{id}/{view} is registered, but not in the module's VIEWS"
            ));
        }
        for offer in module.contributions() {
            if !offer.view.is_empty() && !named.contains(offer.view.as_str()) {
                problems.push(format!(
                    "{id} offers {}, which isn't in its VIEWS",
                    offer.view
                ));
            }
        }
    }

    let ids: BTreeSet<&str> = modules.iter().map(|module| module.id()).collect();
    let registered: BTreeSet<&str> = registry.iter().map(|(module, _)| module.as_str()).collect();
    for id in registered.difference(&ids) {
        // The demo module is left out of a build without the `demo` feature.
        if *id != DAEMON && !(*id == "demo" && cfg!(not(feature = "demo"))) {
            problems.push(format!(
                "mochi-ui registers views of {id}, which isn't a builtin module"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(registry.len() > 100, "only {} views", registry.len());
}
