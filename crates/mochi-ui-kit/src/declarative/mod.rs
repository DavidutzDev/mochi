//! Declarative views: `<View>.json` trees of kit controls, for plugins that
//! aren't written in Rust and for Rust plugins that ship release archives
//! (PLAN.md section 3). The format is in `docs/gpui-port/declarative.md`.
//!
//! A file is parsed once, when a view is first built from it: every
//! expression, theme name and property is checked then, and a file that
//! fails is logged and gives way to the builtin view. A parsed file is
//! shown by [`DeclarativeView`], which evaluates its bindings on every
//! render against the payload, the module states it reads (`state('x')`,
//! watched), the passing values (`live('x')`), its own `local` values and
//! the items of the lists it repeats.
//!
//! Two ways in:
//!
//! - [`install`] puts [`loader`] on a [`Registry`]: `(module, view)` builds
//!   from `<shell_dir>/modules/<module>/<View>.json` when that file exists.
//! - [`add`] then `reg.register::<DeclarativeView>(module, view)` registers a
//!   parsed file like a native view.

mod bind;
mod expr;
mod node;
mod render;
mod view;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use gpui::{App, AppContext as _, Window};
use serde_json::Value;

pub use bind::{Bind, Coerce};
pub use expr::{Env, Expr, ParseError};
pub use node::{
    Action, Align, Common, EventName, Flex, Justify, Kind, Node, Radius, Role, SegmentOption, Size,
    SizeName, Space, TextAlign, TextSize, Tone, ViewFile, Weight,
};
pub use view::{DeclarativeView, add, set_host};

use crate::registry::{AnyMochiView, DeclarativeLoad, Registry};
use crate::view::ViewInit;

/// Parse a view file's text. The error says where: the node types on the
/// way down, then the property, then what was wrong.
pub fn parse(text: &str) -> Result<ViewFile, String> {
    serde_json::from_str(text).map_err(|error| error.to_string())
}

/// The JSON schema of view files, for editors and `mochi-ui --schema`.
pub fn schema() -> Value {
    let schema = schemars::schema_for!(ViewFile);
    serde_json::to_value(schema).unwrap_or(Value::Null)
}

/// Where `(module, view)`'s file is under the shell directory.
pub fn path(shell_dir: &Path, module: &str, view: &str) -> PathBuf {
    shell_dir.join("modules").join(module).join(format!("{view}.json"))
}

/// Parsed files by path, kept while the file's modification time stays
/// the same, so a file saved under `MOCHI_WATCH=1` loads anew.
#[derive(Default)]
struct Cache {
    files: HashMap<PathBuf, (Option<SystemTime>, Rc<ViewFile>)>,
}

/// The registry's declarative loader for `shell_dir`.
pub fn loader(
    shell_dir: PathBuf,
) -> impl Fn(&str, &str, &Value, ViewInit, &mut Window, &mut App) -> DeclarativeLoad + 'static {
    let cache = Rc::new(RefCell::new(Cache::default()));
    move |module, view, payload, init, _window, cx| {
        // Module ids and view names are plain names; anything that could
        // leave the shell directory is not a file of it.
        let plain = |name: &str| {
            !name.is_empty() && !name.contains(['/', '\\']) && name != ".." && name != "."
        };
        if !plain(module) || !plain(view) {
            return DeclarativeLoad::Missing;
        }
        let path = path(&shell_dir, module, view);
        match load(&cache, &path) {
            Ok(None) => DeclarativeLoad::Missing,
            Ok(Some(file)) => {
                let entity = cx.new(|cx| DeclarativeView::with_file(file, payload, init, cx));
                DeclarativeLoad::Loaded(AnyMochiView::new(entity))
            }
            Err(error) => DeclarativeLoad::Failed(format!("{}: {error}", path.display())),
        }
    }
}

fn load(cache: &RefCell<Cache>, path: &Path) -> Result<Option<Rc<ViewFile>>, String> {
    let modified = match std::fs::metadata(path) {
        Ok(meta) => meta.modified().ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if let Some((when, file)) = cache.borrow().files.get(path)
        && *when == modified
        && modified.is_some()
    {
        return Ok(Some(file.clone()));
    }
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let file = Rc::new(parse(&text)?);
    cache
        .borrow_mut()
        .files
        .insert(path.to_owned(), (modified, file.clone()));
    Ok(Some(file))
}

/// Make `registry` look in `shell_dir` for declarative views first.
pub fn install(registry: &mut Registry, shell_dir: PathBuf) {
    registry.set_declarative(loader(shell_dir));
}

#[cfg(test)]
mod tests;
