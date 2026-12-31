# Settings

A panel with every option: the theme, the island, the bubbles, which modules run, each module's settings and each plugin's. A change applies as you make it. Theme options apply while you drag. A module's own options apply 400 ms after you stop, since the module restarts to read them. Discover, under Plugins in the sidebar, installs plugins and themes from the registry, with whole setups: see [Bento](../bento.md#in-the-settings).

`mochi ipc settings open` opens it. `mochi ipc settings open osd` opens a page: a module's id, `basics`, `themes`, `text`, `layout`, `motion`, `island`, `bubbles`, `modules`, `changes` or `about`. An option's path, like `theme.colors.accent`, opens its page and points at the option. The control center's gear opens the panel at the page you're on, and the launcher finds "Settings", each page and each option by name.

## Finding an option

- The sidebar has fourteen places of Mochi's own, like Notifications, or Screen and power. A place with several pages shows them as tabs. Under them, Plugins has Discover, Installed and Share yours, then an entry for each plugin. One that's off says so, and an arrow under the list says when there is more of it. Basics, the first, has what most people change first, each a copy of the option on its own page.
- The search looks through names, descriptions, choices, everyday words for them, like "fps" or "transparent", and keys, like `timeout_ms`. When nothing has every word, it lists what has the most of them. Options work in the results, and the page's name opens the page.
- Options few people change are under **Advanced options**, at the end of their page. An option that only counts with another one, like a wallpaper to take colors from, shows once that one is set. The search finds both kinds, and says what the option waits for.
- A module's page starts with its switch. Turning a module off keeps its options.

## Changing it

- An option you changed has an undo button, which goes back to what your files say. A dot in the sidebar marks a place with changes. **Your changes**, under the sidebar, lists each one with the value before and after it, and undoes one or all of them. Double-clicking a slider undoes its change too.
- Themes are cards in their own colors. When your `[colors]` make another look than the theme they're over, a card named Yours comes first, ticked. Picking a theme replaces your colors, and its undo button brings back the ones in `theme.toml`.
- Numbers take their unit: type `2 min` for a time in seconds. A click on a number selects it.
- The font options list the fonts installed, each drawn in itself, with a search. A font that isn't installed shows in red.
- Time zones, like the clock's `zones`, pick from every zone the system has, with a search that finds a city, a country or an offset like `utc+9`. A zone's name the list doesn't have can be typed.
- A file, like the timer's `sound_file` or the theme's `wallpaper`, has a field to type its path and **Choose…**, which opens the desktop's own file chooser through the XDG desktop portal, showing only sound files or images where the option says so. Without a portal, or one without a file chooser, `zenity` or `kdialog` opens one. With none of them, the option says so and the field still takes a path.
- Options whose values come from somewhere pick them from a menu, and lists pick several: the apps installed, for the clipboard's ignored apps and terminals; the outputs and microphones for a recording's audio; the tray's apps for `pinned` and `hidden`; the players for media's `ignore`; the control center's cards for its order. A list whose order counts has numbered rows with arrows to move them.
- A command, like the idle clock's click, picks from what Mochi can do, then takes each of its arguments on a row of its own. Command lines, like the lock or the terminal, offer the programs installed by name, and **Write your own…** takes any other.
- When something else tries settings without keeping them, like `mochi ipc settings preview`, a bar offers **Keep**, which makes them changes like any other, or **Drop**. A reload drops them too, and Copy leaves them out.
- The page's ⋯ menu undoes the page's changes, or shows the page as TOML, every option at its value, to edit by hand. Save checks it first and shows what's wrong instead of changing anything.
- Copy, on Your changes, gives everything that isn't a default as Nix, the `settings` and `theme` attributes of home-manager's `programs.mochi`, ready to paste, or as TOML for `config.toml` and `theme.toml`.

## With the keyboard

Typing searches as soon as the panel opens. Up and Down go through the sidebar, Down from a search goes into its results, and Ctrl+F goes back to the search. Ctrl+Tab goes to the next tab. Tab enters the page, where Up and Down go from option to option: Enter or Space works the option or opens its menu, Left and Right move its value, and Delete undoes its change. Escape closes the menu, the editor, the search, then the panel.

## About

The About page, in the sidebar's About Mochi, says which Mochi runs and where: the version and build, the revision for a build from the source tree, the version of mochi-ui, the distribution, kernel, architecture, processor and memory, the desktop and compositor with its screens, the modules and plugins that run, and the memory and uptime of mochid and of the processes it started. "Copy details" puts all of it on the clipboard as text, to paste into a bug report; "Report a bug" opens a new issue on GitHub. A value in red says something is wrong, like a plugin that failed or a mochi-ui from another release.

## Where changes go

The panel never writes `config.toml` or `theme.toml`, which home-manager keeps read-only. It keeps its changes in `changes.toml` next to them, and `mochid` lays that file over both every time it reads them. A change goes away by itself once your files say the same, so pasting what Copy gave you and switching leaves nothing behind. Until then the changes survive restarts. **Undo everything**, on Your changes, drops them all.

When `changes.toml` has an option that no longer fits, after an update renamed it for example, `mochid` starts without the changes and logs why.

## Actions

| Action | |
|---|---|
| `open [section]`, `toggle`, `close` | The panel. |
| `set <path> <json>` | Sets an option, like `set theme.colors.accent '"#30d158"'`. `null` unsets it. |
| `reset <path>` | Undoes the change to an option, or to each option of a section, back to what the files say. |
| `arrange <json>` | Moves, sorts, shows or hides modules' bubbles, as the bubble editor does: `arrange '{"media": {"area": "left", "order": 0}}'`. `null` puts a key back to the module's own. |
| `discard` | Drops every change. |
| `preview <path> <json>`, `keep`, `drop` | Tries an option without keeping it, then keeps or drops what's being tried. |
| `try <json>` | Tries whole tables of settings, like `{"config": {...}, "theme": {...}}`, in place of what was being tried; `mochi bento try` sends it. |
| `bento-catalog [refresh]`, `bento-plan <source>`, `bento-show <source>` | Read Bento's registry and what it installed, or say what installing something does; `show` opens the Discover page on it, as `mochi://bento/` links do. See [Bento](../bento.md#in-the-settings). |
| `bento-cancel <job>`, `bento-dismiss <job>`, `bento-repository <id>` | Stop an install or an update, or take a waiting one off the list; close what the pages say about one that ended; open a package's repository in the browser. A job's number is in the settings' state. |
| `bento-add <source> [commit]`, `bento-remove <id>`, `bento-update [id]`, `bento-try <source>`, `bento-use <id\|mine>`, `bento-share <dir> [theme or parts] [name]`, `bento-parts` | What the Bento pages' buttons run, with `mochid bento`. `bento-forget` closes what a plan or a share shows. |
| `text <path>`, `edit <path> <toml>` | A section as TOML, and replacing it. |
| `export [nix\|toml]`, `copy [nix\|toml]` | Prints, or copies, every option that isn't at its default. |
| `about`, `about-copy` | Read what the About page shows, and copy it as text for a bug report. |
| `open-link <page>` | Opens `repository`, `documentation`, `issue` (a new issue on GitHub) or `mochi-clock` (credited by the clock and the timer) in the browser, with `xdg-open`. Nothing else opens. |
| `choose-file <path>` | Opens a file chooser for a file option, like `config.module.timer.sound_file`, and sets the option to the file picked; prints the path, or nothing when the chooser was closed. Another one while it's open takes its place. |

The settings module has no settings of its own.
