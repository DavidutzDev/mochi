# Drop

Drag files onto the island. While they hover, its outline turns to the accent and it says to drop them. Once dropped, it names what came, like "3 PDFs" or "report.pdf", and offers what fits:

| Action | For | With |
|---|---|---|
| Compress | anything, into a ZIP | nothing: Mochi does it itself |
| Extract | ZIP, 7z, RAR, tar, and tars compressed with gzip, bzip2, xz or zstd | nothing |
| Merge PDFs | two PDFs or more, in the order dropped | `pdfunite` (poppler), or `qpdf` |
| Copy paths | anything | `wl-copy` |
| Open | anything, up to 10 files | `xdg-open` |

Under **Convert to**, a button for each format the files convert to:

| From | To | With |
|---|---|---|
| PNG, JPEG, WebP, GIF, BMP, TIFF | PNG, JPEG, WebP, GIF, BMP, TIFF, ICO | nothing: Mochi converts them itself |
| HEIC, AVIF | the same | ImageMagick (`magick`) |
| images | SVG, traced into shapes | `vtracer` |
| images | PDF | ImageMagick |
| videos | MP4, WebM, MKV, GIF, MP3 (the sound) | `ffmpeg` |
| sound | MP3, Ogg, FLAC, WAV | `ffmpeg` |
| Word, Writer, Excel, PowerPoint files | PDF, Word, ODT, HTML | LibreOffice (`soffice`) |
| documents, Markdown, HTML | Markdown, Word, ODT, HTML | `pandoc` |
| every archive Extract takes | ZIP, 7z, tar, tar.gz, tar.xz, tar.zst | nothing |

When videos are dropped, a row of video encoders sits under the formats: Auto, which lets ffmpeg pick, then the ones your ffmpeg has, like H.264, HEVC, AV1 and VP9 on the CPU, and NVIDIA's or AMD's when such a GPU is in the machine. The one picked goes to every conversion to a file it fits: H.264 in MP4 or MKV, VP9 in WebM; for the others ffmpeg picks. `video_encoder` sets the one it starts with.

A JPEG has no transparency, so transparent pixels land on white; an icon is at most 256 pixels a side. An archive converts by extracting into a scratch folder next to it and packing that again, so the new one holds the same files and folders; the scratch folder goes once it's done, or when you stop it. Mochi reads RAR and never writes it. For a RAR in several parts, drop the first one with the others next to it.

When an archive has a password, extracting it stops, removes the folder it began, and the panel asks for the password, opening again if it was closed. Enter or **Extract** tries again with it, and a wrong one asks again. Mochi tries the password on the other archives of the drop too, keeps it in memory until the action ends, and never writes it to disk. **Cancel**, or closing the panel, gives up on that archive and keeps the ones already extracted. Converting an archive with a password asks the same way, and the new one has none.

While an action runs, a bubble next to the island shows what the files are and a ring that fills as it goes, from ffmpeg's own progress for videos and sound; the panel can close meanwhile. Resting the pointer on the bubble says what it's doing and how far, and a click opens the panel again. There, **Stop**, or `mochi ipc drop stop`, ends it: a program it runs is killed, and what it made, finished or half written, is removed. The dropped files are never touched. When it finishes with the panel closed, the island says how it went.

When something dropped needs a program that isn't installed, the panel says which, like "Install ffmpeg to convert videos", and the other files still convert: an image and a video dropped together still offer GIF for the image.

An action that needs a program shows only when one is installed; `mochi doctor` lists the ones missing. New files go next to the first dropped one, and never over an old one: a second `Archive.zip` becomes `Archive 2.zip`, and an archive extracts into a new folder named after it. After an action, the island says what it made, with Show to open its folder, and closes a few seconds later. Escape closes it sooner.

```toml
{{#include ../../../../modules/drop/settings.toml}}
```

`mochi ipc drop files` takes paths or `file://` URIs, one a line, to do the same from a script:

```sh
mochi ipc drop files "$(printf '%s\n' "$PWD"/*.pdf)"
mochi ipc drop run merge
```

`mochi ipc drop password <text>` answers the panel when it asks for one. The password is then in your shell's history, and other users can read it in the list of processes while the command runs.
