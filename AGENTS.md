# Form

Native Rust, egui and wgpu. All UI text is English, even though Magnus writes in Norwegian.

- Check: `cargo check --workspace` · tests: `cargo test --profile quick --workspace` · run: `cargo run --profile quick -p app`
- Windows file: `cargo build --release --target x86_64-pc-windows-gnu -p app` (needs mingw-w64)
- Look at quads without the window: `cargo run --profile quick -p app_retopo --example look <sample|file> <quads> <picture> [turn] [part]` (`RUST_LOG=app_retopo=debug`, `RINGS=1` tells how long the loops are)
- Pictures for the shelf: `cargo run --release -p app_engine --example thumbs <out> [library]`
- For tries: `FORM_MAP=512` smaller maps, `FORM_ANSWER=<folder>` answers file dialogs, `FORM_LIBRARY=<folder>`, `FORM_WAY=0..3` way to the graphics card

Rules
- Words live only in `app_labels/src/labels.txt`, colours and sizes only in `app_ui_kit/src/tokens.rs`.
- Own code for retopo, UV, baking and painting. Never copy from other projects; recipes may be studied.
- Nothing may panic, and the window never waits: slow work goes through `work.rs`.
- When a retopo change looks good on one model, run the fuel can, the field case and a flat plate with holes too, and look at the picture. Magnus judges by looks.
- When a row of quads is torn, look for `torn at` in the log: whole numbers in `map.rs` did not go together.
- One action is one undo. Esc or right click cancels a drag.
