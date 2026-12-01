# Web prototype

The P1/P2 browser frontend uses the same Rust E0C6200 CPU/MCU, profile metadata,
ROM decoder, LCD coordinates/icon coverage, native state serializer and shared
RHCLK001 host timestamp container as Windows. No firmware is included. Other
backends remain native-only in this milestone. P1/P2 have no verified clock-only
resume adapter: closed/hidden time is deliberately frozen, not replayed.

## Validation

Private firmware tests cover real P1 boot/LCD, independent active-low A/B/C touch
signals, pause, original PCM generation, native save import/export, IndexedDB
restart/reload and 60-second pacing. A blocked main-thread test verifies bounded
resume without CPU catch-up. Phone viewport/DPR tests check control bounds and
subdirectory asset requests. In headless Chromium, Playwright can force all tabs
visible; the tool reports that limitation explicitly and exercises the visibility
adapter with an injected event instead. This is separate from the real
main-thread suspension test. Physical iPhone/Android and audible speaker output
are not established by these browser tests. Tests use disposable browser profiles
and never access personal Windows saves. Run opt-in tests with
`python -B app/tools/test_web_browser.py --site PATH_TO_RETROHATCH_SITE --rom PRIVATE_ROM --output NEW_EXTERNAL_DIRECTORY`.
Playwright is a development-only external tool, not a runtime dependency.

## Build

Install the audited Rust toolchain and `rustup target add wasm32-unknown-unknown`.
On Windows run `python -B app/tools/build_web.py --install-tool --output app/target/web`.
Alternatively install `cargo install wasm-bindgen-cli --version 0.2.130 --locked`
and omit `--install-tool`. An explicit `--bindgen PATH` is supported. Cargo.lock
and the exact bindgen version are required. The Windows prebuilt tool has a
pinned SHA-256. This equivalent to Trunk's wasm-bindgen pipeline avoids another
framework, Node and implicit downloads/upgrades. Build output must be empty.

## Deploy at /retrohatch/

Extract the Web release ZIP into the webspace's `retrohatch/` directory, preserving
`pkg/` and its `snippets/` hierarchy. Serve `index.html` using HTTPS (localhost HTTP
is suitable for development). Configure `.wasm` as `application/wasm` and `.js` as
`text/javascript`; do not rewrite asset requests to PHP or an HTML error page.
All module paths are relative. No Node, Rust, backend, database, service worker,
COOP/COEP headers or TamaTown modification is required. Do not deploy ROMs/saves.

## Storage and lifecycle

ROM bytes and full saves stay in origin-local IndexedDB `RetroHatchWeb`, keyed
by device and ROM identity. Writes replace ROM+state+active selection in one
transaction, serialized in order. Errors are visible; export remains available.
Native `.rhstate` files, both wrapped and legacy, can be imported with the matching
ROM/profile. Native directories are never accessed. P1/P2 selection is explicit
for ambiguous content; exact catalog fingerprints take precedence over filenames.

Automatic checkpoints run every 15 seconds and on visibility/page lifecycle
changes. Closing a browser can terminate pending I/O, so no host can guarantee
an asynchronous last-moment write: use Save/Export for important progress.
The host drops long frame gaps and releases inputs/audio when hidden; it never
accumulates missed CPU cycles or applies an unverified P1 clock correction.
Storage is browser/origin-specific and may be evicted, cleared or limited in
private browsing. Export backups. Moving origins does not migrate native saves.

Audio requires a user gesture and uses original 44.1-kHz PCM through Web Audio,
with the browser handling device-rate conversion. No firmware signal filtering
is applied. Actual iOS/Android hardware and physical speaker validation remain
separate from desktop browser/mobile viewport tests.

Upload the complete directory together and allow HTML, JS and WASM revalidation
after an update; do not cache these unversioned paths immutably. Removing only
`/retrohatch/` removes the frontend without changing TamaTown. Clearing just
IndexedDB `RetroHatchWeb` removes its local progress; it does not touch other
applications' databases. No eframe/global localStorage persistence is enabled.

Validated private images: the catalogued Japanese P1 and P2. In separate
60-second Chromium runs, measured speeds were 99.995% and 100.016% respectively.
Both passed real touch press/release, save export/import, persisted ROM/state
restart and reload. The 360x640, 390x844, 430x932 and 1280x800 layouts passed
control bounds checks at DPR 3. Nonzero original PCM reached Web Audio; headless
output-clock stalls produced bounded queue drops/underrun counters, so audible
speaker quality remains unverified. No arbitrary signal filtering was added.

A forced IndexedDB quota error was checked in Chromium: the error dialog was
visible and the previously committed ROM/state record remained byte-identical.
Startup imports wait for storage restoration, preventing a delayed old restore
from replacing a newly selected device. Web Locks prevent competing writable
sessions where the browser provides that API.
