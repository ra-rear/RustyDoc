# RustyDoc

A lightweight, fully offline file viewer for Android, built with a **Rust core**
and a tiny **Java/WebView shell**. No Gradle, no Flutter, no AndroidX.

<p align="center">
  <img src="docs/screenshots/home.webp" width="240" alt="RustyDoc home screen">
  <img src="docs/screenshots/markdown.webp" width="240" alt="Markdown viewer">
  <img src="docs/screenshots/pdf-search.webp" width="240" alt="PDF search">
</p>

- **App name:** RustyDoc
- **Package:** `com.rustydoc`
- **APK size:** ~766 KB
- **Min Android:** 8.0 (API 26), arm64-v8a
- **Permissions:** none

## Features

- Opens PDF, EPUB, Word (DOCX), Excel (XLSX), PowerPoint (PPTX), plain text, code,
  JSON, Markdown, HTML, images, video, audio and archives (ZIP, 7z, TAR, TGZ/TAR.GZ)
- Browse archive entries and open any entry in its own viewer, without unpacking the whole archive
- Find in text and in PDFs (pdf.js text layer, highlights, previous/next match)
- Recent files, night mode, file info, share, light/dark theme
- Zero permissions: files arrive through the Storage Access Framework and
  "Open with" intents, so the app only ever sees documents you pick
- No internet permission, no ads, no tracking

## Screenshots

| Home | Home (dark) | Markdown |
| --- | --- | --- |
| ![Home](docs/screenshots/home.webp) | ![Home dark](docs/screenshots/home-dark.webp) | ![Markdown](docs/screenshots/markdown.webp) |

| Code | ZIP | PDF search |
| --- | --- | --- |
| ![Code](docs/screenshots/code.webp) | ![ZIP](docs/screenshots/zip.webp) | ![PDF search](docs/screenshots/pdf-search.webp) |

| About | |
| --- | --- |
| ![About](docs/screenshots/about.webp) | |

## Supported formats

| Category | Formats | How |
| --- | --- | --- |
| Documents | PDF | pdf.js in the WebView, native `PdfRenderer` fallback |
| Office | DOCX, XLSX, PPTX | Rust: ZIP + XML parsing |
| Text | TXT, code, JSON, XML, logs | Rust (UTF-8 with lossy fallback) |
| Markup | Markdown, HTML | Rust reads, UI renders (HTML sandboxed) |
| Images | JPG, PNG, WebP, GIF, BMP, HEIC* | Decoded natively, shown in the UI |
| Media | MP4, MKV, WebM, MP3, M4A, FLAC, WAV | WebView media player |
| Archives | ZIP | Rust lists and extracts entries |

\* HEIC depends on the Android version's decoder.

## Architecture

```
core/                 Rust document engine
  src/analyze.rs        file type detection, text decoding
  src/office.rs         ZIP, DOCX, XLSX, PPTX parsing
  src/pdftext.rs        lightweight PDF text extraction (search fallback)
  src/jni_bridge.rs     JNI entry points
android/              Java shell + WebView UI + APK build script
  assets/www/           interface (HTML/CSS/JS), pdf.js vendor build
```

The Rust core does file analysis and parsing over JNI; Java handles
Storage Access Framework access, PDF page rendering (fallback), image decoding,
media playback, recents and sharing; the UI is plain HTML/CSS/JS in a WebView.

## Build

Requirements: Rust with the `aarch64-linux-android` target, JDK 17+,
Android SDK platform 35 and build-tools, `aapt2`.

```bash
./android/build.sh
# -> android/RustyDoc.apk
```

On Termux/Android everything runs natively. On a desktop host, set
`ANDROID_NDK_HOME` and the script cross-compiles with the NDK toolchain.
CI builds every push and pull request; tagged pushes (`v*`) publish a release APK.

The APK is signed with `android/debug.keystore` so successive builds install
over each other. It is a shared development key - do not use it for production.

## Credits

RustyDoc was inspired by [Gander](https://github.com/mokshablr/gander), an
offline file viewer for Android. PDF rendering and search use
[pdf.js](https://github.com/mozilla/pdf.js) (Apache-2.0). The Rust core builds on
[zip](https://github.com/zip-rs/zip2), [quick-xml](https://github.com/tafia/quick-xml),
[serde_json](https://github.com/serde-rs/json) and [flate2](https://github.com/rust-lang/flate2).

## License

[MIT](LICENSE) © 2026 ra-rear
