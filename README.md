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
  - **Custom J2ME Keymap (`Keymap`)**: Fixed-slot key binder for all 20 standard J2ME hardware buttons (D-Pad, Fire/OK, Soft Left/Right, Clear, `0–9`, `*`, `#`). Only explicitly bound keys are forwarded to the VM (`F1` / `F2` default to Soft Left / Soft Right), plus an optional virtual Nokia keypad.
  - **On-Screen Touch Map (`Touch Map`)**: Click anywhere on the game screen to place touch points and bind PC keys directly to simulated touch coordinates (`pointerPressed` / `pointerReleased`), with drag-to-reposition, right-click to delete, toggleable on-screen overlay, and LIFO held-key restoration.
  - **Full Mouse Touch**: `pointerPressed`, `pointerDragged`, and `pointerReleased` mapped directly to the game canvas.
  - **Quality-of-Life**: Resolution presets (`128×160` up to `640×360`), custom `W × H` resolution, one-click rotate (`⟳`), `1x / 2x / 3x` speed control, drag-and-drop `.jar` loading, recent games list, persistent `superj2me.cfg`, debug inspector, and **English / Vietnamese** UI (`EN` / `VI`).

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

## Controls

| Input | Action |
| :--- | :--- |
| **F1 / F2** | Soft Left / Soft Right (default in `Keymap`, customizable) |
| **Keymap** | Bind any PC key to any J2ME hardware button (D-Pad, OK, Clear, `0–9`, `*`, `#`); unbound keys are ignored |
| **Touch Map** | Click on the game screen in edit mode to place a touch point, then press a PC key to simulate touch at that position (drag to move, right-click to delete) |
| **Mouse Click & Drag** | Direct touch screen (`pointerPressed` / `pointerDragged` / `pointerReleased`) |
| **Virtual Keypad** | Optional on-screen Nokia keypad toggleable from the toolbar |

---

## Contributors

- **Mặt Nạ Coder**

---

## License

MIT
