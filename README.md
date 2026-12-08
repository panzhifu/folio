[工程文档（中文）](doc/文档索引.md) | English

<p align="center"><img src="packaging/icons/folio.png" width="112" alt="Folio icon"></p>

<h1 align="center">Folio</h1>

<p align="center">
  <strong>A native GPU e-book reader for desktop and Android, written in Rust.</strong><br>
  No WebView, no browser engine — every page is typeset by Folio's own layout engine.
</p>

---

Folio opens books in a GPU-rendered native window and lays the text out itself:
a DOM → CSS-subset → layout pipeline across `folio-format` and `folio-render`, built on GPUI's text
primitives (shaping, line breaking, per-glyph painting) and the application shell
from [gpui-kit](https://gpui-kit.com). Doing the typesetting in-house is what makes
book typography possible without shipping a browser: first-line indents, centered
chapter titles, mixed text runs, images that respect `width` / `max-width`,
footnotes, vertical writing.

## Highlights

- **An engine that knows books** — reflowable and fixed-layout documents share one
  anchor system; reading positions survive font-size and window-resize changes
  because they are chapter-internal character offsets, never page numbers.
- **21 formats, 33 file extensions** — see the table below.
- **Three reading modes** — continuous scroll, paged, and two-page spread (it steps
  down automatically when the window is too narrow). Fixed-layout books get a
  page-by-page mode with zoom, share and save.
- **Read aloud** — one button in the reading bar: it starts from the paragraph you
  are looking at, keeps going paragraph by paragraph, turns to the paragraph it is
  reading and highlights it, with adjustable rate and pitch (Linux, Windows, Android
  and macOS; the entry stays hidden when no speech engine is available, and iOS /
  HarmonyOS have no backend in this version).
- **A library that remembers** — shelf groups, per-book progress, reading
  statistics, and full-text search inside a book.
- **9 interface languages** — 简体中文 · 繁體中文 · English · 日本語 · 한국어 ·
  Français · Deutsch · Español · Русский.
- **Small native packages on four platforms** — Linux, macOS, Windows, Android.

## Supported formats

| State | Formats |
|---|---|
| Reflowable, fully readable | EPUB (incl. fixed-layout), MOBI / AZW / AZW3 / PRC (KF7 & KF8, incl. hybrid files), FB2 (incl. `.fb2.zip` / `.fbz`), TXT, Markdown, HTML / MHTML / HTMLZ, RTF, DOCX (incl. `.dotx` / `.docm`), legacy DOC, ODT (incl. `.ott`), PDB / PalmDoc, CHM |
| Fixed-layout, page-by-page | PDF, AZW4 (PalmDB-embedded PDF), DjVu (pure-Rust decoder, both container shapes; NAVM bookmarks become the TOC), CBZ / CB7 / CBR / CBT (CBR via a pure-Rust RAR reader) |
| Partial | PDF / AZW4 / DjVu carry a text layer when the file has one — selection, annotations and search work inside them. A page with no text (a scan without OCR, or a PDF page whose `/Rotate` is not 0) has nothing to select. Word lists driven by styles (and per-section restart numbering) and ODT `text:continue-numbering` are not followed |
| Not supported | DRM-protected books (a DRM-flagged PDB is detected and reported, not decrypted), encrypted RAR archives |

Notes:

- Comics: a `ComicInfo.xml` in the package (as written by ComicRack, CDisplayEx or
  Calibre) fills in series, number, credits and summary; a `folder.jpg` /
  `cover.jpg` is treated as the **cover**, not as a phantom first page.
- Word / ODT: lists follow the spec's numbering, footnotes and endnotes render as
  tappable superscripts with the note body back in the chapter that cites them.
- DjVu: the text layer is the OCR product already stored in the file. A page without
  one is image-only; where it exists, per-character boxes are split evenly from the
  word box, so selecting part of a word can be off by up to one character width.

## Download

Packages are published on the
[Releases](https://github.com/panzhifu/folio/releases) page, one set per tagged
version. The app checks that page for updates on startup by default (configure it
in Settings → About), always anonymously — no account, no token.

| Platform | Package | Notes |
|---|---|---|
| Linux x86_64 | `.tar.xz` · `.deb` · `.rpm` | Needs a working Vulkan driver; Wayland and X11 both verified |
| macOS Apple Silicon | `.zip` containing `Folio.app` | macOS 11+; unsigned — allow it once under Privacy & Security on first open |
| Windows x64 | NSIS installer or portable `.zip` | Built in CI; not yet exercised on real hardware |
| Android | `arm64-v8a` `.apk` | Android 8.0 (API 26) or newer, 64-bit devices |

## Known limitations

- macOS builds are unsigned and not notarized (no developer certificate).
- The Windows package has never been run on a real Windows machine yet — treat the
  first install as a test.
- Android ships `arm64-v8a` only, and the APK does not bundle the third-party
  license texts (every desktop package does).
- Notes group annotations and bookmarks by book, support jumping back to the text,
  and export to text, Markdown or HTML. Backups can also be restored from within
  the app (data-only or full, with optional credentials), activated on next launch.
- HarmonyOS and iOS host projects live in the tree, but are not part of the
  release matrix.

## Roadmap

Directions, not promises:

1. **Data reliability** — strengthen sync convergence and cross-device version relations.
2. **iOS and HarmonyOS hosts**, once they enter the release matrix.

## Building from source

```bash
cargo run                      # desktop window (Linux / macOS / Windows)
cargo test --workspace --lib   # the fast, complete test loop
```

Linux needs the development packages for fontconfig, Wayland and xkbcommon, plus a
working Vulkan driver. Building from source also needs two compile-time
dependencies for the read-aloud feature: **libclang** (used by bindgen) and the
**libspeechd development headers** (`libspeechd-dev` on Debian/Ubuntu,
`speech-dispatcher` on Arch). Android cross-compilation, packaging, logging
configuration and the release process are described in
**[AGENTS.md](AGENTS.md)** and the **[engineering standard](doc/工程规范.md)** (中文).

## Under the hood

```
crates/folio-format/ format providers, DOM and CSS subset
crates/folio-render/ layout and pagination, zero GPUI dependency
crates/folio-store/  SQLite library, progress, annotations and reading statistics
crates/folio-core/   anchors, import and service orchestration, zero GPUI dependency

crates/folio-app/    the shell: adaptive navigation, reader, shelf, settings,
                     stats; desktop and Android share one rendering path — only
                     the platform host layer differs
```

Two rules keep this honest:

- `folio-core` never depends on GPUI. That is what makes it fully coverable by
  `cargo test` and reusable inside the Android host.
- Anchors are **chapter-internal character offsets**, not page numbers. Page
  numbers die the moment font size or window width changes; offsets don't.

## License

MIT.
