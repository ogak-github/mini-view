# AGENTS.md

This file provides guidance to AI coding agents (Claude Code, Codex, Cursor, etc.) when working with code in this repository.

## Project

Mini View is a lightweight image viewer for Linux written in pure Rust + [GPUI](https://www.gpui.rs/) (Zed's UI framework). Motivation: the default GNOME image viewer on Ubuntu takes ~1s to show an image — startup and first-paint latency is the main thing this project optimizes for, so avoid adding dependencies or startup work that slows that down.

Planned features (from README):
- Open/view any common image format
- Navigate between images in the same folder with arrow keys or mouse scroll
- Fullscreen
- Zoom in/out

## Commands

```bash
cargo build -j 2                  # debug build (-j 2 keeps RAM usage down; GPUI is heavy to compile)
cargo build --release -j 2        # release build (use this when measuring startup speed)
cargo run -- <image-path>         # run the viewer
cargo test                        # all tests
cargo test <name>                 # single test by name filter
cargo clippy --all-targets        # lint
cargo fmt                         # format
```

Always pass `-j 2` to build/check/clippy/test — an unrestricted parallel GPUI build can exhaust RAM on the dev machine. A clean debug build takes ~2 min and the debug binary is ~340 MB (mostly debuginfo); that's expected.

## Architecture

**Display backend feature is required.** `gpui_platform` depends on `gpui_platform_linux` with `default-features = false`, so without `features = ["wayland"]` no display backend is compiled in: the app silently falls back to headless mode, opens an invisible window, and idles forever (looks "stuck" after `cargo run`). The `x11` feature is currently unusable with 0.3.0 — it requires `zed-xim = "=0.3.0"`, which isn't published on crates.io — so the app is Wayland-only for now.

Single binary (Rust edition **2024**, `gpui` + `gpui_platform` **0.3.0**):

- `src/main.rs` — app boot + the `Viewer` root view. `main()` takes the image path from `argv[1]`, boots GPUI via `gpui_platform::application().run(...)`, binds keys (`escape`/`q` quit, `left`/`right` prev/next image), quits when the last window closes (Linux doesn't do this automatically), and opens one window with `WindowDecorations::Client`.
- **Client-side decorations:** the app draws its own titlebar (file name on the left, minimize/maximize/close on the right) and its own invisible resize strips along the window edges/corners. Moving/resizing is handed to the compositor via `start_window_move` / `start_window_resize`. Titlebar move starts on the first mouse-move after mouse-down (not on mouse-down) so double-click-to-maximize still works. Resize strips are skipped when maximized or on tiled edges.
- **Folder navigation:** `Viewer` starts with only the opened file so first paint isn't blocked; the sibling-image scan (`gallery::sibling_images`) runs on the background executor and fills `images`/`index` afterwards. Navigation wraps around at both ends and updates the titlebar + window title.
- `src/gallery.rs` — pure, unit-tested logic: supported-extension filter (matches what GPUI's `img()` can decode) and natural sort (`img2` before `img10`).
- Image loading/decoding is GPUI's built-in `img(path)` asset pipeline — no custom decoder.

## GPUI skills — version caveat

`.claude/skills/gpui-*` (copied from `gpui-skills/`) were written for GPUI **0.2.x**. Their examples use `Application::new()` and `gpui = "0.2.2"`, which do **not** match this project: in 0.3.0 `Application::new()` doesn't exist — use `gpui_platform::application()` (or `gpui_platform::headless()` for headless/tests). When a skill example disagrees with the compiler, trust the 0.3.0 source in `~/.cargo/registry/src/*/gpui-0.3.0/`. Ignore the `gpui-init` skill's advice to gitignore `Cargo.lock` — this is a binary, keep the lockfile committed.

## Conventions

- Code comments and commit messages are written in English.
