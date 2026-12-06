# Restcull

<p align="center"><img src="docs/logo.gif" alt="Restcull logo animation" width="420"></p>

A local photo-culling tool. It shows a whole shoot in a fast grid, groups burst series, flags closed eyes and blurry faces, suggests the best frame in a series, and saves **your** 1–5 ratings to XMP sidecar files. It works with JPG and with **RAW** files from practically any camera brand. Everything happens on your computer; no photo is ever uploaded anywhere.

You are the one who rates. The program never judges for you: the flags and the "suggested" star are only hints.

![Photo grid in Restcull: ratings, rejected frames, series](docs/grid.png)

*The photo grid with ratings and rejected frames (photos blurred for privacy).*

![Help panel with shortcuts and badges](docs/help.png)

## Download and run (Windows 10/11, 64-bit)

1. Download **`Restcull.exe`** from the [Releases](../../releases) page and run it (nothing to install).
2. Your browser opens with the program. The console window is the server: close it to quit.
3. **The first run** prepares face analysis: it downloads Python and libraries (about 400–600 MB, a few minutes, internet required). After that the program works offline. Browsing and rating work right away (the bar at the top shows the setup status). If you load a folder before setup finishes, face analysis starts the next time you load that folder.
4. Type a folder path in the "folder" box or click **Browse…** and pick a folder with photos.

A short intro animation (the logo assembling itself, then the name surfacing letter by letter out of the water) plays when the page opens, once per browser tab. Click or press any key to skip it.

Windows may show a SmartScreen warning ("unrecognized app") because the file is not signed with a certificate. The SHA-256 checksum is published next to it as `Restcull.exe.sha256`.

If the program is already running, launching it again simply opens the browser with the running instance.

## Usage

Press **?** (or the "? Help" button in the top right corner) to see the shortcuts. The main ones:

| Key | Action |
|---|---|
| arrows | move between photos |
| 1–5 | rate, 0 clears the rating, X rejects |
| Enter / Esc | full-screen preview |
| G, N / P | series: grouping, next / previous series |
| C | pin a photo for comparison |
| F, B | zoom to a face, face boxes |

**Export** (button in the header) moves rejected photos to a folder of your choice or copies the best ones (from a given rating up). You choose the folder name and location. The program deletes nothing and overwrites nothing (name collisions get a ` (2)` suffix).

## RAW files

- Supported formats include: ARW, SR2, SRF (Sony), CR2, CR3, CRW (Canon), NEF, NRW (Nikon), ORF, ORI (Olympus / OM System), RW2 (Panasonic), RAF (Fujifilm), PEF (Pentax), DNG (including phones and drones), SRW (Samsung), RWL (Leica), IIQ (Phase One), 3FR, FFF (Hasselblad), X3F (Sigma), MRW (Minolta), KDC, DCR (Kodak), ERF (Epson), MEF (Mamiya), MOS (Leaf) and more.
- **A RAW + JPG with the same name in one folder is one photo.** The rating is written for both files, and export moves and copies both together.
- RAW files are not "developed": the preview is taken from the JPEG embedded in the file (fast). When a file has no usable preview (missing or under 1000 px), the image is decoded by LibRaw (slower, about 0.6 s per file).
- XMP sidecars: `file.JPG.xmp` and `file.RAW.xmp` (darktable, digiKam) and `file.xmp` (Lightroom, Bridge, Capture One). Existing XMP files keep their content; only the rating changes.

Tested on 156 real files from [raw.pixls.us](https://raw.pixls.us) (CC0) covering 80+ brands: 149 open correctly (95.5%). The ones that do not: Arri cine camera (ARI), GoPro GPR, a Plustek scanner and a few exotic `.RAW` files from action cameras. Such files are marked "error" in the grid and the program carries on.

## Data safety

- Originals are only read. Ratings go to separate `.xmp` files.
- The program never deletes anything. "Export" moves or copies.
- Database and thumbnails: `%LOCALAPPDATA%\Restcull` (change with `--db`, `--cache`). Working files, including the analysis environment: `%LOCALAPPDATA%\Restcull\runtime`. Deleting those folders removes only the ratings stored in the database and the cache, not your photos or `.xmp` files.

## Options

`Restcull.exe --port 47831 --db <file.db> --cache <folder> --procs 6 --no-browser`

## Building from source

The program is Rust (core) + Python (analysis worker) + Svelte/Vite (UI, built with Node.js; there is no Next.js). Building the release `.exe` needs the tools below. They are only needed to **build**: people who just run `Restcull.exe` need nothing.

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

The first build takes several minutes (it compiles all Rust dependencies and compresses the embedded files).

### 3. Run the tests (optional)

```powershell
cargo test --release              # Rust unit tests (run after package.ps1: the UI must be built first)
cd ui; node --test src/grid.test.js
```

For development without packaging: `cd ui; npm ci; npm run build`, then `cargo run --release -- --worker-dir worker` (the first run creates `worker/.venv` with `uv`).

Layout: `src/` (Rust core: scan, thumbnails, series, ranking, export, server), `worker/` (Python: face analysis, fallback RAW decoder), `ui/` (Svelte), `bundle/` (where `uv.exe` goes before compiling).

## Licenses of components

See `THIRD-PARTY.txt`. Restcull itself is under the MIT license (`LICENSE` file).

## About

Developed with the help of Claude Sonnet 5.5 (an AI model by Anthropic).

The title font in the intro is [Tokyo Matcha](https://www.dafont.com/tokyo-matcha.font) by Khurasan Studio (free for personal and commercial use).
