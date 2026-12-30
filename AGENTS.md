# Form

Native Rust, egui and wgpu. All UI text is English, even though Magnus writes in Norwegian.

- Check: `cargo check --workspace` · tests: `cargo test --profile quick --workspace` · run: `cargo run --profile quick -p app`
- Windows file: `cargo build --release --target x86_64-pc-windows-gnu -p app` (needs mingw-w64)
- Look at quads without the window: `cargo run --profile quick -p app_retopo --example look <sample|file> <quads> <picture> [turn] [part]` (`RUST_LOG=app_retopo=debug`, `RINGS=1` tells how long the loops are)
- Look at filled areas: `cargo run --profile quick -p app_retopo --example fill <sample|file> <quad %> <picture> [turn]` (what is kept and marked is at the top of the file)
- Look at letters: `cargo run --profile quick -p app_outline --example letters` (what it takes is at the top of the file); `shapes - -` draws the simple shapes
- Pictures for the shelf: `cargo run --release -p app_engine --example thumbs <out> [library]`
- For tries: `FORM_MAP=512` smaller maps, `FORM_ANSWER=<folder>` answers file dialogs, `FORM_LIBRARY=<folder>`, `FORM_WAY=0..3` way to the graphics card

Rules
- Words live only in `app_labels/src/labels.txt`, colours and sizes only in `app_ui_kit/src/tokens.rs`.
- Own code for retopo, UV, baking and painting. Never copy from other projects; recipes may be studied.
- Nothing may panic, and the window never waits: slow work goes through `work.rs`.
- When a retopo change looks good on one model, run the fuel can, the field case and a flat plate with holes too, and look at the picture. Magnus judges by looks.
- After a change in `app_outline`, run the letters example with several fonts, thin and serif too: no holes, no FAILED, and look at the picture.
- When a row of quads is torn, look for `torn at` in the log: whole numbers in `map.rs` did not go together.
- He sees a push to `experimental` seconds later, built on his PC with Rust 1.97.0. All tests must be green before the push. The first line of a commit is one plain English sentence about what he will notice: it is shown to him.
- Work goes to `experimental`; rebase, never merge. `main` is Stable and only moves when Magnus says so (tag the old one `stable-YYYYMMDD-HHMM`).
- No GitHub Actions. Finished programs are made on his PC with `pc/publish.ps1`, once in a while.
- The collection is on the branch `collection`, not in the app. A new kind of thing in it needs a reader in `app_engine/src/library.rs`.
- Try the update button in a folder of its own (a bare copy of the project as `origin`, `APP_CHANNEL` and `APP_COMMIT` set, `pc/build.sh`), never in his real install.
- Names and logic follow his apps Create and Imagine, so that he can jump between them. Where Substance Painter does it otherwise, his apps win. Docking in `app_docking` works as in Create.
- One action is one undo. Esc or right click cancels a drag.
