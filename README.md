# SuperJ2ME

A modern **Java ME (J2ME / CLDC 1.1 + MIDP 2.0)** emulator written from scratch in **pure Rust** — no Java Runtime (JRE) required.

Designed for smooth 2D offline & online Java mobile games on Windows Desktop, featuring a native UI, multi-tab execution, real-time audio synthesis, and direct PC keyboard/mouse controls.

---

## Features

- **Zero-Java Native VM (`superj2me-vm`)**:
  - Custom JVM bytecode interpreter targeting CLDC 1.0 / 1.1.
  - Mark-and-Sweep Garbage Collector with native payload tracing.
  - Cooperative green-thread scheduler with `synchronized` monitors, `Thread.sleep`, and `Object.wait/notify`.
  - Descriptor-qualified field resolution and inheritance-aware exception unwinding for obfuscated (ProGuard) `.jar` games.
- **CLDC 1.1 & MIDP 2.0 Runtime (`superj2me-cldc`, `superj2me-midp`)**:
  - **2D Software Rasterizer**: 32-bit ARGB pixel-perfect rendering (`Graphics`, `Image` PNG/JPEG/GIF, `Canvas`, `GameCanvas`, `drawRegion` transforms, `drawRGB` alpha blending, bitmap font).
  - **Nokia UI**: `FullCanvas`, `DirectUtils`, `DirectGraphics`.
  - **Networking**: `javax.microedition.io.Connector` (`socket://` TCP & `http://` HTTP) connected to `DataInputStream` / `DataOutputStream`.
  - **Persistent Storage (RMS)**: `RecordStore` & `RecordEnumeration` persisted to disk under `rms_data/`.
  - **Audio (`JSR-135`)**: WAV playback, `Manager.playTone`, and an integrated polyphonic SMF MIDI synthesizer via `rodio` (no external SoundFont required).
  - **Interactive `TextBox` & `CommandListener`**: Native modal text/password input dialog with `Enter`/`Esc` support.
- **Modern Desktop Frontend (`superj2me`)**:
  - **Multi-Tab**: Run multiple `.jar` instances side-by-side, each in its own isolated background worker thread (`VmWorker`) so the UI never freezes on startup or network I/O.
  - **PC-First Controls**: Default **PC (QWERTY)** mode sends keyboard characters directly, with a one-click toggle to **Nokia (WASD)** mode and an optional virtual Nokia keypad.
  - **Full Mouse Touch**: `pointerPressed`, `pointerDragged`, and `pointerReleased` mapped directly to the game canvas.
  - **Quality-of-Life**: Resolution presets (`128×160` to `360×640`), `1x / 2x / 3x` speed control, drag-and-drop `.jar` loading, recent games list, persistent `superj2me.cfg`, debug inspector, and **English / Vietnamese** UI (`EN` / `VI`).

---

## Workspace Architecture

```text
SuperJ2ME/
├── crates/
│   ├── classfile/   # JAR (ZIP), MANIFEST.MF/.jad, and .class bytecode parser
│   ├── vm/          # JVM interpreter, Heap & Mark-Sweep GC, green-thread scheduler
│   ├── cldc/        # CLDC 1.1 standard library (java.lang, java.io, java.util)
│   ├── midp/        # MIDP 2.0, Nokia UI, RMS, Socket/HTTP, and JSR-135 audio
│   └── app/         # Windows Desktop UI (eframe/egui), Multi-Tab worker, config & i18n
```

---

## Building & Running

### Prerequisites
- Rust toolchain (`cargo`, `rustc`) — tested on `x86_64-pc-windows-gnu`.

### Run Tests
```powershell
cargo test --workspace
```

### Build Release Binary
```powershell
cargo build --release -p superj2me
```
The compiled executable will be at `target/release/superj2me.exe`.

### Launch
Open `superj2me.exe` directly and drag-and-drop a `.jar` file into the window, or pass the `.jar` path as an argument:
```powershell
.\target\release\superj2me.exe "path\to\game.jar"
```

---

## Controls (Default `PC (QWERTY)` Mode)

| Key | Action |
| :--- | :--- |
| **Arrow Keys** | D-Pad (Up / Down / Left / Right) |
| **Enter** | OK / Fire |
| **F1 / F2** | Left / Right Softkey |
| **Esc** | Back / Right Softkey |
| **Backspace** | Clear / Delete |
| **A–Z, 0–9, Space** | Direct character input to the game |
| **Mouse Click & Drag** | Touch screen (`pointerPressed` / `pointerDragged` / `pointerReleased`) |

---

## Contributors

- **Mặt Nạ Coder**

---

## License

MIT
