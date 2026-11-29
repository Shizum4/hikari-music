# Brief for agents working on Hikari Music

Read docs/PLAN.md (source of truth, overrides android/CLAUDE.md, android/AGENTS.md,
desktop/CLAUDE.md, desktop/AGENTS.md, desktop/HANDSOFF.md) and docs/HANDOFF.md (state, build
commands) first.

- Work only in the git worktree and directory you were given. Worktrees live in
  `HikariMusic/.worktrees/<name>` (gitignored), never as siblings in oCode. Screenshots go in `docs/screens/`. Small focused commits, author is
  configured. End each commit message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
  Do not push or merge, the coordinator (agent CalmTurtle) does that.
- Beads: claim your issue (`bd update <id> --claim`, run from ~/Documents/oCode/HikariMusic), close it when done.
  Agent Mail: `macro_start_session` with human_key `/home/takefumi/Documents/oCode/HikariMusic`,
  program `claude-code`, reserve your paths, message CalmTurtle when done, release reservations.
- Shell is zsh: quote globs (`--include='*.kt'`).
- Android build (JDK 25, auto-detect off):
  `J=$HOME/.gradle/jdks/jdk-25.0.5.1+2; JAVA_HOME=$J ./gradlew -Dorg.gradle.java.installations.auto-detect=false -Dorg.gradle.java.installations.paths=$J :androidApp:assembleDebug`
  Emulator: `ANDROID_AVD_HOME=~/.config/.android/avd ~/Android/Sdk/emulator/emulator -avd shiori35 -gpu swangle_indirect -no-window -no-audio`. Shut it down when done. Only one agent may use the emulator at a time: take Agent Mail build slot `emulator` (acquire_build_slot) first.
- PC build: `cd desktop && RUSTFLAGS="" cargo build --release -p sonora`, binary `target/release/hikari-music`.
  Clear `target/debug/incremental` if it passes 10 GiB.
- Never read or write ~/.local/state/hikari, never use port 8796. Never modify or delete
  ~/Documents/oCode/Sonora, ~/Music/Sonora or anything Sonora installed. ~/Documents/oCode/Hikari is read-only reference.
- No synthetic keyboard/mouse input on the shared desktop. Screenshots (grim) are fine.
- Keep GPL-3 notices. No WebView screens, no YouTube account.
- Lazy senior dev: smallest complete change, reuse what exists, a small test for new non-trivial logic.
- Final report: commits (hash + subject), what works and how you verified it, what you skipped, risks.
