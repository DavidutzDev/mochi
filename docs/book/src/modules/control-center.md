# Control center

A panel that grows out of the island: a home screen of cards, pages of your own with other cards, and the pages of modules, in a navbar at the bottom. It has no content of its own: every card and page comes from a module. The [clock](clock.md) gives the Today card with the time and the date, and a page with its tabs, media a Now Playing card, audio a volume card and a Sound page, brightness a slider per display and one for the keyboard, night light a tile, notifications a card and a page, power a page, clipboard a card and a page, capture a Captures page, network a card and a page, bluetooth a tile and a page, battery a card with the peripherals' batteries, performance a page, the focus timer a card, weather a card with the next hours, a smaller one and a page. A module that isn't running provides nothing.

Clicking the clock opens it, and Escape or a click elsewhere closes it. A card whose module also has a page shows a chevron by its heading: clicking the heading, or the card beside its controls, opens that page.

| Action | What it does |
|---|---|
| `toggle [page]` | Opens the control center, on a page when you name one, or closes it when it's open |
| `open [page]` | Opens it, on a page like `power/power`, one of yours by its name, like `Games`, or `pages` for all of them |
| `close` | Closes it |
| `edit [page]` | Opens it arranging the home, or a page of yours, as the pencil does |
| `arrange <order> [hidden]` | Keeps the home's cards in an order and hides some, each a comma-separated list of cards like `network/status` |
| `arrange-pages <pages>` | Keeps these pages in the navbar, in this order: a comma-separated list of pages like `weather/page` or `board/Games` |
| `save-page <name> <icon> <cards> [was]` | Keeps a page of your own, with its cards as a comma-separated list. `was` is the name it had, to rename it |
| `delete-page <name>` | Deletes a page of your own |

It used to be called the hub. `hub` still works in `config.toml`, in `mochi ipc hub ...` and in plugin manifests, with a warning in the log, so older configs and keybinds keep working until you change them.

The home is a grid of three columns. The control center draws each card's frame, with the card's icon and title at the top, and places the cards in order, each in the first spot where it fits. A card is one or more columns wide and one or two rows tall. With the default modules, the first row has the Network toggles (two columns) and Bluetooth, the second Today, the latest missed notification and the battery, then Now playing takes two columns and two rows beside Clipboard and Colors, and the weather (two columns) comes last. Plugin cards come after. Some cards are spare, like the weather's one-column card: they wait under "Add a card" until you put them on a page.

## Arranging the cards

The pencil in the navbar arranges the page of cards you're on, the home or one of yours. The cards that aren't on it are in a row under it, "Add a card", outlined.

- Drag a card to move it. The others make room while you hold it.
- Click a card in the row to add it at the end, or drag it to where it goes.
- A card's cross takes it off, and so does dropping it in the row.
- From the keyboard, Tab goes from card to card, the arrows move the one you're on, Delete takes it off, and Enter adds one from the row.

Done keeps the page, and Escape or Cancel leaves it as it was. Escape while you hold a card only puts that card back. A card with nothing to show, like Now playing without a player, says so here and leaves no gap on the page.

## Pages of your own

All pages, the last button of the navbar, has your pages and those of every module and plugin. New page, there, makes one: give it a name and an icon, then add its cards, or start from the home's cards or from Games, Work or Music. Your pages are saved with your settings, and a card can be on as many as you like. The pencil also renames a page, changes its icon and deletes it.

A key can open one:

```sh
mochi ipc control-center toggle Games
```

## The navbar

The navbar has Home, the pages you pinned, and All pages. A new page of yours is pinned. In All pages, the pin of a page puts it in the navbar or takes it out, and dragging a tab along the navbar moves it. Ctrl+Tab and Ctrl+Shift+Tab go from tab to tab.

A page that isn't pinned still opens from All pages, from its card's heading, and with `mochi ipc control-center open weather/page`. Its tab shows while it's open. When there are more pinned pages than the panel has room for, the last ones are only in All pages. To be rid of a module's page altogether, turn its module off.

## Settings

`order` and `hidden` are the home's cards, `boards` your pages, and `pages` the navbar after Home. The control center writes them to `changes.toml`, as the settings panel does, so Copy in the settings panel hands them to your Nix or TOML config. The home's cards that `order` doesn't list come after the others, so the card of a module you turn on later joins at the end. A page of yours has the cards you gave it and no more. A new module's page goes in All pages.

The panel takes the height of what it shows, up to `height` and the screen; a longer page scrolls, and the navbar stays in place.

```toml
{{#include ../../../../modules/control-center/settings.toml}}
```
