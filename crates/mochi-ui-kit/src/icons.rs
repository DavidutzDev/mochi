//! Icons from the freedesktop icon theme, like `Quickshell.iconPath`, and
//! the desktop entries of the installed apps, like Quickshell's
//! `DesktopEntries`.
//!
//! [`path`] finds an icon by name the way the icon theme spec says: the
//! user's theme, then the themes it inherits, then `hicolor`, then
//! `/usr/share/pixmaps`; in each, the directory whose size fits best.
//! Results are cached, found or not; [`forget`] clears the cache, like
//! after installing an app.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// File types GPUI's `img` can draw, best first.
const EXTENSIONS: [&str; 2] = ["svg", "png"];

/// The icon file for `name` at about `size` pixels, or `None`. A name that
/// is an absolute path, or a `file://` URL, is that file when it exists.
pub fn path(name: &str, size: u32) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if let Some(file) = name
        .strip_prefix("file://")
        .or(name.starts_with('/').then_some(name))
    {
        let file = PathBuf::from(file);
        return file.is_file().then_some(file);
    }
    let key = (name.to_owned(), size);
    if let Some(found) = cache().lock().ok().and_then(|c| c.found.get(&key).cloned()) {
        return found;
    }
    let found = lookup(name, size.max(1));
    if let Ok(mut c) = cache().lock() {
        c.found.insert(key, found.clone());
    }
    found
}

/// Forgets every icon found and every theme read.
pub fn forget() {
    if let Ok(mut c) = cache().lock() {
        *c = Cache::default();
    }
}

#[derive(Default)]
struct Cache {
    found: HashMap<(String, u32), Option<PathBuf>>,
    themes: HashMap<String, Option<Arc<Theme>>>,
    chain: Option<Vec<String>>,
    /// The folders of icons outside any theme.
    loose: HashMap<PathBuf, Arc<Listing>>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The folders icon themes live in, in the spec's order.
pub fn base_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(&home).join(".icons"));
    }
    dirs.push(data_home().join("icons"));
    dirs.extend(data_dirs().into_iter().map(|dir| dir.join("icons")));
    dirs
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("/nonexistent"))
}

fn data_dirs() -> Vec<PathBuf> {
    match std::env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        Some(value) => std::env::split_paths(&value).collect(),
        None => vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ],
    }
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/nonexistent"))
}

/// The user's icon theme: `MOCHI_ICON_THEME`, then GTK's setting, then
/// KDE's, and `hicolor` when none says.
pub fn theme_name() -> String {
    if let Some(name) = std::env::var("MOCHI_ICON_THEME")
        .ok()
        .filter(|v| !v.is_empty())
    {
        return name;
    }
    let config = config_home();
    for (file, group, key) in [
        ("gtk-4.0/settings.ini", "Settings", "gtk-icon-theme-name"),
        ("gtk-3.0/settings.ini", "Settings", "gtk-icon-theme-name"),
        ("kdeglobals", "Icons", "Theme"),
    ] {
        if let Ok(text) = std::fs::read_to_string(config.join(file))
            && let Some(value) = ini_value(&text, group, key)
        {
            return value;
        }
    }
    "hicolor".to_owned()
}

/// One key of one group of an ini-style file, unlocalized.
fn ini_value(text: &str, group: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == group;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            let value = v.trim().trim_matches('"').to_owned();
            return (!value.is_empty()).then_some(value);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fixed,
    Scalable,
    Threshold,
}

#[derive(Clone, Debug, PartialEq)]
struct Subdir {
    path: String,
    size: u32,
    scale: u32,
    kind: Kind,
    min: u32,
    max: u32,
    threshold: u32,
}

impl Subdir {
    fn matches(&self, size: u32) -> bool {
        match self.kind {
            Kind::Fixed => self.size == size,
            Kind::Scalable => (self.min..=self.max).contains(&size),
            Kind::Threshold => {
                self.size.saturating_sub(self.threshold) <= size
                    && size <= self.size + self.threshold
            }
        }
    }

    fn distance(&self, size: u32) -> u32 {
        match self.kind {
            Kind::Fixed => self.size.abs_diff(size),
            Kind::Scalable => {
                if size < self.min {
                    self.min - size
                } else {
                    size.saturating_sub(self.max)
                }
            }
            Kind::Threshold => {
                let low = self.size.saturating_sub(self.threshold);
                let high = self.size + self.threshold;
                if size < low {
                    low - size
                } else {
                    size.saturating_sub(high)
                }
            }
        }
    }
}

#[derive(Debug, Default)]
struct Theme {
    /// The theme's folders, one per base dir that has it.
    roots: Vec<PathBuf>,
    inherits: Vec<String>,
    subdirs: Vec<Subdir>,
    /// What each root's subdir holds, root by root: `roots.len()` times
    /// `subdirs.len()`.
    listings: Vec<Listing>,
}

impl Theme {
    fn new(roots: Vec<PathBuf>, inherits: Vec<String>, subdirs: Vec<Subdir>) -> Self {
        let listings = (0..roots.len() * subdirs.len())
            .map(|_| Listing::default())
            .collect();
        Self {
            roots,
            inherits,
            subdirs,
            listings,
        }
    }

    /// `root/subdir/file` when the folder has it.
    fn file(&self, root: usize, subdir: usize, file: &str) -> Option<PathBuf> {
        let dir = self.roots[root].join(&self.subdirs[subdir].path);
        let listing = &self.listings[root * self.subdirs.len() + subdir];
        listing
            .has(&dir, file)
            .then(|| dir.join(file))
            .filter(|path| path.is_file())
    }

    /// Reads every folder of the theme now.
    fn list_all(&self) {
        for (index, listing) in self.listings.iter().enumerate() {
            let root = &self.roots[index / self.subdirs.len()];
            listing.read(&root.join(&self.subdirs[index % self.subdirs.len()].path));
        }
    }
}

/// The names of the files in one folder, read once: a lookup then tests a
/// few hashes instead of asking the file system for every folder of every
/// theme, which took 10 ms for an icon no theme has. Hashes keep it small;
/// a hit is still checked with one `is_file`. Like the found icons, it
/// stays until [`forget`].
#[derive(Debug, Default)]
struct Listing(OnceLock<Option<HashSet<u64>>>);

impl Listing {
    fn read(&self, dir: &Path) -> Option<&HashSet<u64>> {
        self.0
            .get_or_init(|| {
                let entries = std::fs::read_dir(dir).ok()?;
                Some(
                    entries
                        .filter_map(Result::ok)
                        .map(|entry| name_hash(entry.file_name().as_encoded_bytes()))
                        .collect(),
                )
            })
            .as_ref()
    }

    fn has(&self, dir: &Path, file: &str) -> bool {
        self.read(dir)
            .is_some_and(|names| names.contains(&name_hash(file.as_bytes())))
    }
}

fn name_hash(name: &[u8]) -> u64 {
    use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(name)
}

/// Reads a theme's `index.theme`.
fn parse_theme(text: &str) -> (Vec<String>, Vec<Subdir>) {
    let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.to_owned();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            groups
                .entry(current.clone())
                .or_default()
                .insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    let list = |value: Option<&String>| -> Vec<String> {
        value
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    };
    let main = groups.get("Icon Theme");
    let inherits = list(main.and_then(|g| g.get("Inherits")));
    let mut names = list(main.and_then(|g| g.get("Directories")));
    names.extend(list(main.and_then(|g| g.get("ScaledDirectories"))));
    let mut seen = HashSet::new();
    let subdirs = names
        .into_iter()
        .filter(|name| seen.insert(name.clone()))
        .filter_map(|name| {
            let group = groups.get(&name)?;
            let number = |key: &str| group.get(key).and_then(|v| v.parse::<u32>().ok());
            let size = number("Size")?;
            let kind = match group.get("Type").map(String::as_str) {
                Some("Fixed") => Kind::Fixed,
                Some("Scalable") => Kind::Scalable,
                _ => Kind::Threshold,
            };
            Some(Subdir {
                path: name,
                size,
                scale: number("Scale").unwrap_or(1),
                kind,
                min: number("MinSize").unwrap_or(size),
                max: number("MaxSize").unwrap_or(size),
                threshold: number("Threshold").unwrap_or(2),
            })
        })
        .collect();
    (inherits, subdirs)
}

fn load_theme(name: &str) -> Option<Arc<Theme>> {
    if let Some(theme) = cache()
        .lock()
        .ok()
        .and_then(|c| c.themes.get(name).cloned())
    {
        return theme;
    }
    let roots: Vec<PathBuf> = base_dirs()
        .into_iter()
        .map(|dir| dir.join(name))
        .filter(|dir| dir.is_dir())
        .collect();
    let index = roots
        .iter()
        .find_map(|root| std::fs::read_to_string(root.join("index.theme")).ok());
    let theme = index.map(|text| {
        let (inherits, subdirs) = parse_theme(&text);
        Arc::new(Theme::new(roots, inherits, subdirs))
    });
    if let Ok(mut c) = cache().lock() {
        c.themes.insert(name.to_owned(), theme.clone());
    }
    theme
}

/// The user's theme and every theme it inherits, then `hicolor`.
fn chain() -> Vec<String> {
    if let Some(chain) = cache().lock().ok().and_then(|c| c.chain.clone()) {
        return chain;
    }
    let mut out: Vec<String> = Vec::new();
    let mut queue = vec![theme_name()];
    while let Some(name) = queue.first().cloned() {
        queue.remove(0);
        if out.contains(&name) || out.len() > 16 {
            continue;
        }
        if let Some(theme) = load_theme(&name) {
            out.push(name);
            queue.extend(theme.inherits.iter().cloned());
        }
    }
    if !out.iter().any(|n| n == "hicolor") {
        out.push("hicolor".to_owned());
    }
    if let Ok(mut c) = cache().lock() {
        c.chain = Some(out.clone());
    }
    out
}

fn find_in(theme: &Theme, name: &str, size: u32) -> Option<PathBuf> {
    let files: Vec<String> = EXTENSIONS
        .iter()
        .map(|ext| format!("{name}.{ext}"))
        .collect();
    let file =
        |root: usize, subdir: usize| files.iter().find_map(|file| theme.file(root, subdir, file));
    // An exact fit first, then the closest size.
    for (index, subdir) in theme.subdirs.iter().enumerate() {
        if subdir.scale == 1 && subdir.matches(size) {
            for root in 0..theme.roots.len() {
                if let Some(path) = file(root, index) {
                    return Some(path);
                }
            }
        }
    }
    let mut best: Option<(u32, PathBuf)> = None;
    for (index, subdir) in theme.subdirs.iter().enumerate() {
        let distance = subdir.distance(size * subdir.scale.max(1));
        if best.as_ref().is_some_and(|(d, _)| *d <= distance) {
            continue;
        }
        for root in 0..theme.roots.len() {
            if let Some(path) = file(root, index) {
                best = Some((distance, path));
                break;
            }
        }
    }
    best.map(|(_, path)| path)
}

fn lookup(name: &str, size: u32) -> Option<PathBuf> {
    for theme_name in chain() {
        if let Some(theme) = load_theme(&theme_name)
            && let Some(path) = find_in(&theme, name, size)
        {
            return Some(path);
        }
    }
    // Icons outside any theme.
    loose_dirs().into_iter().find_map(|(dir, listing)| {
        EXTENSIONS.iter().find_map(|ext| {
            let file = format!("{name}.{ext}");
            listing
                .has(&dir, &file)
                .then(|| dir.join(&file))
                .filter(|path| path.is_file())
        })
    })
}

/// The folders of icons outside any theme, with what they hold.
fn loose_dirs() -> Vec<(PathBuf, Arc<Listing>)> {
    let mut dirs: Vec<PathBuf> = base_dirs();
    dirs.push(PathBuf::from("/usr/share/pixmaps"));
    dirs.extend(data_dirs().into_iter().map(|dir| dir.join("pixmaps")));
    let Ok(mut c) = cache().lock() else {
        return Vec::new();
    };
    dirs.into_iter()
        .map(|dir| {
            let listing = c.loose.entry(dir.clone()).or_default().clone();
            (dir, listing)
        })
        .collect()
}

/// Reads the icon themes and the folders they have, so the first [`path`]
/// calls don't. Slow (tens of ms with a big theme): call it off the main
/// thread, after startup.
pub fn warm() {
    for name in chain() {
        if let Some(theme) = load_theme(&name) {
            theme.list_all();
        }
    }
    for (dir, listing) in loose_dirs() {
        listing.read(&dir);
    }
}

// ---------------------------------------------------------------------------
// Desktop entries

/// An installed app, from its `.desktop` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    /// The file's id, like `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    /// An icon name for [`path`], or a file.
    pub icon: String,
    pub exec: String,
    pub working_dir: String,
    pub terminal: bool,
    pub no_display: bool,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    pub startup_wm_class: String,
}

impl DesktopEntry {
    /// The id without `.desktop`, as the settings' app picker stores it.
    pub fn short_id(&self) -> &str {
        self.id.strip_suffix(".desktop").unwrap_or(&self.id)
    }

    /// `Exec` split into arguments, without the field codes (`%f`, `%U`,
    /// ...); `%%` becomes `%`.
    pub fn command(&self) -> Vec<String> {
        split_exec(&self.exec)
            .into_iter()
            .filter_map(|arg| {
                if arg.len() == 2 && arg.starts_with('%') && arg != "%%" {
                    return None;
                }
                let mut out = String::new();
                let mut chars = arg.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '%' {
                        if chars.next() == Some('%') {
                            out.push('%');
                        }
                    } else {
                        out.push(c);
                    }
                }
                (!out.is_empty()).then_some(out)
            })
            .collect()
    }
}

/// Splits an `Exec` value into arguments, with its quoting rules.
fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut any = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if any || !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            c => current.push(c),
        }
    }
    if any || !current.is_empty() {
        args.push(current);
    }
    args
}

/// Undoes the escapes of a desktop entry's string values.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn split_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    if next == ';' {
                        current.push(';');
                    } else {
                        current.push('\\');
                        current.push(next);
                    }
                }
            }
            ';' => items.push(unescape(&std::mem::take(&mut current))),
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        items.push(unescape(&current));
    }
    items.into_iter().filter(|s| !s.is_empty()).collect()
}

/// Reads one `.desktop` file. `None` for anything but a shown app.
pub fn parse_desktop_entry(id: &str, path: &Path, text: &str) -> Option<DesktopEntry> {
    let mut inside = false;
    let mut values: HashMap<&str, &str> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        if inside && let Some((k, v)) = line.split_once('=') {
            values.entry(k.trim()).or_insert(v.trim());
        }
    }
    let get = |key: &str| values.get(key).map(|v| unescape(v)).unwrap_or_default();
    let flag = |key: &str| values.get(key).is_some_and(|v| *v == "true");
    if get("Type") != "Application" || flag("Hidden") {
        return None;
    }
    let name = get("Name");
    if name.is_empty() {
        return None;
    }
    Some(DesktopEntry {
        id: id.to_owned(),
        path: path.to_owned(),
        name,
        generic_name: get("GenericName"),
        comment: get("Comment"),
        icon: get("Icon"),
        exec: get("Exec"),
        working_dir: get("Path"),
        terminal: flag("Terminal"),
        no_display: flag("NoDisplay"),
        keywords: values
            .get("Keywords")
            .map(|v| split_list(v))
            .unwrap_or_default(),
        categories: values
            .get("Categories")
            .map(|v| split_list(v))
            .unwrap_or_default(),
        startup_wm_class: get("StartupWMClass"),
    })
}

/// Every app installed, by id, the user's own first: a file in
/// `$XDG_DATA_HOME/applications` hides one of the same id further down
/// `$XDG_DATA_DIRS`. Sorted by name.
pub fn desktop_entries() -> Vec<DesktopEntry> {
    let mut dirs = vec![data_home().join("applications")];
    dirs.extend(data_dirs().into_iter().map(|dir| dir.join("applications")));
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        collect_desktop_files(&dir, &dir, &mut files, 0);
        for (id, path) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(entry) = parse_desktop_entry(&id, &path, &text) {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

/// `.desktop` files under `dir`, with their ids: the path below the
/// `applications` folder with `/` as `-`.
fn collect_desktop_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>, depth: u32) {
    if depth > 4 {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_desktop_files(root, &path, out, depth + 1);
        } else if path.extension().is_some_and(|ext| ext == "desktop")
            && let Ok(relative) = path.strip_prefix(root)
        {
            let id = relative.to_string_lossy().replace('/', "-");
            out.push((id, path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_theme_index() {
        let (inherits, subdirs) = parse_theme(
            "[Icon Theme]\nName=Test\nInherits=Adwaita,hicolor\nDirectories=16x16/apps,scalable/apps\n\n\
             [16x16/apps]\nSize=16\nType=Fixed\n\n[scalable/apps]\nSize=48\nMinSize=8\nMaxSize=512\nType=Scalable\n",
        );
        assert_eq!(inherits, vec!["Adwaita", "hicolor"]);
        assert_eq!(subdirs.len(), 2);
        assert!(subdirs[0].matches(16) && !subdirs[0].matches(32));
        assert!(subdirs[1].matches(64));
        assert_eq!(subdirs[0].distance(40), 24);
    }

    #[test]
    fn finds_an_icon_in_a_theme_folder() {
        let root = std::env::temp_dir().join(format!("mochi-icons-{}", std::process::id()));
        let theme_dir = root.join("icons/hicolor");
        std::fs::create_dir_all(theme_dir.join("48x48/apps")).unwrap();
        std::fs::create_dir_all(theme_dir.join("scalable/apps")).unwrap();
        std::fs::write(
            theme_dir.join("index.theme"),
            "[Icon Theme]\nDirectories=48x48/apps,scalable/apps\n[48x48/apps]\nSize=48\nType=Fixed\n[scalable/apps]\nSize=48\nMinSize=1\nMaxSize=256\nType=Scalable\n",
        )
        .unwrap();
        std::fs::write(theme_dir.join("48x48/apps/demo.png"), b"png").unwrap();
        std::fs::write(theme_dir.join("scalable/apps/vector.svg"), b"<svg/>").unwrap();
        let theme = Theme::new(
            vec![theme_dir.clone()],
            vec![],
            parse_theme(&std::fs::read_to_string(theme_dir.join("index.theme")).unwrap()).1,
        );
        assert_eq!(
            find_in(&theme, "demo", 48),
            Some(theme_dir.join("48x48/apps/demo.png"))
        );
        // No exact size: the closest one.
        assert_eq!(
            find_in(&theme, "demo", 22),
            Some(theme_dir.join("48x48/apps/demo.png"))
        );
        assert_eq!(
            find_in(&theme, "vector", 22),
            Some(theme_dir.join("scalable/apps/vector.svg"))
        );
        assert_eq!(find_in(&theme, "missing", 22), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_a_desktop_entry() {
        let text = "[Desktop Entry]\nType=Application\nName=Files\nName[fr]=Fichiers\n\
                    Icon=org.gnome.Nautilus\nExec=nautilus --new-window %U\n\
                    Keywords=folder;manager;explore\\;disk;\nCategories=GNOME;Utility;\n\
                    [Desktop Action new]\nName=New\nExec=other\n";
        let entry = parse_desktop_entry("org.gnome.Nautilus.desktop", Path::new("/x"), text)
            .expect("an app");
        assert_eq!(entry.name, "Files");
        assert_eq!(entry.short_id(), "org.gnome.Nautilus");
        assert_eq!(entry.icon, "org.gnome.Nautilus");
        assert_eq!(entry.command(), vec!["nautilus", "--new-window"]);
        assert_eq!(entry.keywords, vec!["folder", "manager", "explore;disk"]);
        assert_eq!(entry.categories, vec!["GNOME", "Utility"]);
    }

    #[test]
    fn skips_hidden_and_non_apps() {
        let hidden = "[Desktop Entry]\nType=Application\nName=X\nHidden=true\n";
        assert!(parse_desktop_entry("x.desktop", Path::new("/x"), hidden).is_none());
        let link = "[Desktop Entry]\nType=Link\nName=X\n";
        assert!(parse_desktop_entry("x.desktop", Path::new("/x"), link).is_none());
    }

    #[test]
    fn exec_quoting() {
        assert_eq!(
            split_exec(r#"sh -c "echo \"hi there\"" %f"#),
            vec!["sh", "-c", "echo \"hi there\"", "%f"]
        );
        let entry = DesktopEntry {
            exec: "app --pct=100%% %u".to_owned(),
            ..Default::default()
        };
        assert_eq!(entry.command(), vec!["app", "--pct=100%"]);
    }

    #[test]
    fn absolute_paths_pass_through() {
        assert_eq!(path("/nonexistent/icon.png", 24), None);
        let file = std::env::temp_dir().join(format!("mochi-icon-{}.png", std::process::id()));
        std::fs::write(&file, b"png").unwrap();
        assert_eq!(path(file.to_str().unwrap(), 24), Some(file.clone()));
        let _ = std::fs::remove_file(&file);
    }
}
