# Restcull

**Version 0.3.1.** A local photo-culling tool. It shows a whole shoot in a fast grid, groups burst series, flags closed eyes, blurry faces, soft frames and bad exposure, suggests the best frame in a series, and saves **your** 1–5 ratings, picks and colour labels to XMP sidecar files. It works with JPG and with **RAW** files from practically any camera brand. Everything happens on your computer; no photo is ever uploaded anywhere.

You are the one who rates. The program never judges for you: the flags and the "suggested" star are only hints, and **Apply suggestions** never touches a photo you have already decided on.

![Photo grid in Restcull: ratings, rejected frames, series, flags](docs/grid.png)
*The photo grid with the filter sidebar, ratings, rejected frames, picks, colour labels, series badges and flag icons (photos blurred for privacy).*

![Large view with face boxes, the "eyes closed" note and the inspector with a histogram](docs/loupe.png)
*The large view: face boxes (one face with closed eyes in red), the reason for the flag in the corner, and the inspector (`I`) with EXIF and a histogram.*

![The Suggestions dialog with three groups: pick, reject, look at these yourself](docs/suggest.png)
*Apply suggestions: nothing is changed until you choose the groups, and `Ctrl+Z` takes it all back.*

![Help panel with shortcuts](docs/help.png)
*The help panel (`?`).*

## What it does

- **Fast grid** of the whole folder (tens of thousands of photos), thumbnail size from the settings or with `-` / `+`. Photos appear while the folder is still being scanned; the analysis catches up in the background.
- **Series.** Burst frames are grouped; `G` groups or ungroups, `N` / `Shift+N` jump to the next / previous series, `S` keeps the chosen frame and rejects the rest of its series.
- **Flags**, each with a plain-language reason in the large view and in tooltips: closed or half-closed eyes, blurry face (and whether it is motion blur or missed focus), soft frame, over- and underexposure. How strict they are is a setting (Gentle, Balanced, Strict); changing it recalculates the flags from stored measurements, nothing is analysed again.
- **Suggestions.** One frame per series is marked as suggested. **Apply suggestions** sorts the photos you have not decided on into three groups, each with a reason: *pick* (the best frame of a series with no red flag), *reject* (a worse frame of a series: closed eyes, blurry face, much softer than its neighbours) and *review* (flags the program is not sure about). You choose which groups to apply, and **Undo** takes it all back.
- **Marks**: 1–5 stars, reject, pick, colour labels (Red, Yellow, Green, Blue, Purple), undo / redo, multi-select.
- **Large view and compare.** Full-screen preview, two frames side by side (`C`), zoom to 100 % with pan and a minimap (`Z`), zoom to a face (`F`), face boxes (`B`), an inspector with EXIF and a histogram that shows clipped highlights and crushed shadows (`I`).
- **Composition overlay** (`K`): guide lines, the composition rules the model sees in the frame and a note about a tilted horizon. Needs the optional models, see below.
- **Filters, search and sorting**: by status, rating, colour label, any flag, suggested frames, RAW; sort by file order, capture time, suggestion score, rating or name.
- **Settings** (`Ctrl+,`): English or Polish interface, auto-advance after a rating, the surround colour of the large view (judge exposure on grey), thumbnail size, reduce motion, quick culling, flag strictness, a list of all shortcuts.
- **Quiet motion.** Small, fast animations make clicks and panels feel solid, and they stay out of the way of keyboard culling: actions made with the keys are not animated. **Reduce motion** (or the system setting) turns the animations off. The design rules are in `docs/MIKROANIMACJE-PLAN.md`.

## Download and run (Windows 10/11, 64-bit)

1. Download **`Restcull.exe`** from the [Releases](../../releases) page and run it (nothing to install).
2. The program opens in its own window (it uses WebView2, which is part of Windows 11 and of current Windows 10). If the window cannot be created it opens your browser instead.
3. **The first run** prepares face analysis: it downloads Python and libraries (about 400–600 MB, a few minutes, internet required). After that the program works offline. Browsing and rating work right away (the bar at the bottom shows the setup status). If you load a folder before setup finishes, face analysis starts the next time you load that folder. Starting with `--engine rust` skips this download (see "Analysis engines").
4. Type a folder path in the "folder" box, click **Browse…**, or drop a folder on the window.

Windows may show a SmartScreen warning ("unrecognized app") because the file is not signed with a certificate (see `docs/SIGNING.md`). The SHA-256 checksum is published next to it as `Restcull.exe.sha256`.

If the program is already running, launching it again simply opens a window for the running instance.

## Usage

Press **?** (or the "? Help" button) to see the shortcuts; **Settings → Shortcuts** lists them all. The main ones:

| Key | Action |
|---|---|
| arrows, Home / End | move between photos (with Shift: extend the selection), `Ctrl+A` selects all shown |
| 1–5 | rate, 0 clears the rating, X rejects |
| P, U | pick, remove the pick / reject |
| 6–9 | colour label: red, yellow, green, blue |
| Ctrl+Z, Ctrl+Y | undo, redo |
| Enter / Space / Esc | large view / close it |
| G, N / Shift+N, S | series: group, next / previous series, keep this frame and reject the rest |
| C | pin a photo for comparison |
| Z, F, B, K, I | zoom 100 %, zoom to a face, face boxes, composition overlay, inspector |
| - / + | thumbnail size |
| Ctrl+B, Ctrl+, | sidebar, settings |

**Export** (button in the header) moves rejected photos to a folder of your choice or copies the best ones (from a given rating up, the picked ones, or both). You choose the folder name and location. The program deletes nothing and overwrites nothing (name collisions get a ` (2)` suffix).

## RAW files

- Supported formats include: ARW, SR2, SRF (Sony), CR2, CR3, CRW (Canon), NEF, NRW (Nikon), ORF, ORI (Olympus / OM System), RW2 (Panasonic), RAF (Fujifilm), PEF (Pentax), DNG (including phones and drones), SRW (Samsung), RWL (Leica), IIQ (Phase One), 3FR, FFF (Hasselblad), X3F (Sigma), MRW (Minolta), KDC, DCR (Kodak), ERF (Epson), MEF (Mamiya), MOS (Leaf) and more.
- **A RAW + JPG with the same name in one folder is one photo.** The rating is written for both files, and export moves and copies both together.
- RAW files are not "developed": the preview is taken from the JPEG embedded in the file (fast). When a file has no usable preview (missing or under 1000 px), the image is decoded by LibRaw (slower, about 0.6 s per file; this still uses the Python environment).
- XMP sidecars: `file.JPG.xmp` and `file.RAW.xmp` (darktable, digiKam) and `file.xmp` (Lightroom, Bridge, Capture One). Existing XMP files keep their content; only the rating, label and pick change.

Tested on 156 real files from [raw.pixls.us](https://raw.pixls.us) (CC0) covering 80+ brands: 149 open correctly (95.5%). The ones that do not: Arri cine camera (ARI), GoPro GPR, a Plustek scanner and a few exotic `.RAW` files from action cameras. Such files are marked "error" in the grid and the program carries on.

## Analysis engines

Face analysis (faces, eyes, smile, face sharpness, global sharpness) runs on 2048 px previews and has two interchangeable engines that write the same database rows:

- **python** (default): `worker/analyze.py` with OpenCV YuNet and the MediaPipe Face Landmarker. Needs the first-run download described above.
- **rust**: `Restcull.exe --engine rust`. ONNX Runtime inside the program, no Python and no download for ordinary JPG and RAW-with-preview files. Details, model origins and how it was checked against the Python engine: `docs/ENGINE.md`.

### Optional models

The composition overlay, the face blur type (motion or missed focus) and the extra suggestion score use small models trained on datasets with non-commercial licences. Those models are **not in this repository** and are not in the downloadable `Restcull.exe`; they are used only when the files `compo_cnn.onnx`, `blur_cnn.onnx` and `suggest_app.json` are present in `worker/models` of a local build. Without them the program works fully, only these extras are absent.

## Data safety

- Originals are only read. Ratings go to separate `.xmp` files.
- The program never deletes anything. "Export" moves or copies.
- Database and thumbnails: `%LOCALAPPDATA%\Restcull` (change with `--db`, `--cache`). Working files, including the analysis environment: `%LOCALAPPDATA%\Restcull\runtime`. Deleting those folders removes only the ratings stored in the database and the cache, not your photos or `.xmp` files.

## Options

`Restcull.exe --port 47831 --db <file.db> --cache <folder> --procs 6 --engine rust --no-window`

| Option | Meaning |
|---|---|
| `--port` | port of the local server (default 47831) |
| `--db`, `--cache` | database file and thumbnail cache folder |
| `--procs` | number of parallel analysis jobs (default 6) |
| `--engine rust` | use the in-process Rust engine instead of the Python worker |
| `--no-window` (`--no-browser`) | only serve; open nothing (for scripts and tests, or to use your own browser at `http://127.0.0.1:47831`) |
| `--worker-dir` | use the worker scripts from a folder instead of the embedded ones (development) |

## Building from source

The program is Rust (core, native window, optional in-process engine) + Python (analysis worker) + Svelte/Vite (UI, built with Node.js; there is no Next.js). Building the release `.exe` needs the tools below. They are only needed to **build**: people who just run `Restcull.exe` need nothing.

### 1. Install the build dependencies (Windows 10/11)

Open PowerShell and run (each line is one tool; skip those you already have):

```powershell
winget install --id Git.Git -e                # git, to clone the repository
winget install --id Rustlang.Rustup -e        # Rust (cargo); afterwards run: rustup default stable
winget install --id OpenJS.NodeJS.LTS -e     # Node.js 22+ and npm, builds the UI
winget install --id Kitware.CMake -e          # CMake, needed to compile turbojpeg
winget install --id NASM.NASM -e              # NASM assembler, needed by turbojpeg
winget install --id astral-sh.uv -e          # uv, embedded in the exe (it installs Python for the worker)
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The last line installs the MSVC C++ compiler and the Windows SDK (needed by Rust and for embedding the icon). It is a large download.

After installing, **open a new terminal** so PATH is refreshed and check that every tool is found:

```powershell
cargo --version; node --version; npm --version; cmake --version; nasm -v; uv --version
```

If `nasm` or `cmake` is not found, add its folder to PATH for the current session, for example:

```powershell
$env:PATH += ";$env:LOCALAPPDATA\bin\NASM;C:\Program Files\CMake\bin"
```

### 2. Build

```powershell
git clone https://github.com/Rezurmas/Restcull.git
cd Restcull
./package.ps1    # npm ci + UI build, embeds uv and the worker scripts, compiles, writes dist\Restcull.exe
```

The first build takes several minutes (it compiles all Rust dependencies and compresses the embedded files). The UI is embedded at compile time; `build.rs` watches `ui/dist` so a rebuild after a UI change never ships the old UI. `./package.ps1 -SkipUi -Out <folder>` reuses an already built UI and writes the exe elsewhere.

### 3. Run the tests (optional)

```powershell
cd ui; npm ci; npm test           # UI unit tests: filters, keys, history, suggestions, grid, motion rules
cd ..; cargo test --release       # Rust unit tests (run after the UI build: rust-embed needs ui/dist)
```

Both run on every push in GitHub Actions (`.github/workflows/ci.yml`); a `v*` tag builds the exe and attaches it to a release (`release.yml`).

### 4. Development

`./dev.ps1` runs the program from source. By hand: `cd ui; npm ci; npm run build`, then `cargo run --release -- --worker-dir worker` (the first run creates `worker/.venv` with `uv`). In debug builds the UI and the worker are read from disk, so UI changes need no recompile. `cargo build --profile fastrel` gives a quick optimised build for experiments.

Layout: `src/` (Rust core: scan, thumbnails, series, ranking, exposure, export, server, window, engine), `worker/` (Python: face analysis, composition, fallback RAW decoder; `worker/models` holds the ONNX models), `ui/` (Svelte: `src/components`, `src/lib`), `docs/` (engine notes, motion design, signing), `tools/` (model conversion, motion benchmark), `bundle/` (where `uv.exe` goes before compiling).

## Changes in 0.3.1

A small patch with two fixes:

- Export copies picked photos. The "or picked" checkbox did nothing before; rating and picked are now two separate checkboxes, so you can also export only the picked photos.
- The folder picker no longer gets stuck when the last folder was deleted or its drive is unplugged: it opens at the closest folder that still exists.

## Changes in 0.3.0

- A native window instead of a console plus a browser tab (the browser is still the fallback; `--no-window` serves only).
- A new interface: sidebar with filters, a quick bar, tabs, settings, an inspector with a histogram, a 100 % zoom, a context menu, a welcome screen, English and Polish.
- Picks, colour labels, undo / redo, multi-select, **Apply suggestions** with three groups.
- Exposure and soft-frame flags next to the eye and blur flags, with strictness levels.
- An optional composition overlay and a face blur type from local models.
- The in-process Rust analysis engine (`--engine rust`).
- Micro-animations that follow the rules in `docs/MIKROANIMACJE-PLAN.md`: transform and opacity only, none for keyboard actions, all off with Reduce motion.
- CI on every push, and the release build now runs the UI tests.

## Licenses of components

See `THIRD-PARTY.txt`. Restcull itself is under the MIT license (`LICENSE` file).

## About

Developed with the help of Claude Sonnet 5.5 (an AI model by Anthropic).
