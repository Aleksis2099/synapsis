# AGENTS.md

Context for AI agents working on **synapsis**. Read it before changing anything.

## What this is

synapsis is a terminal UI (TUI) written in Rust for chatting with AI models, local (Ollama, LM Studio,
llama.cpp) or in the cloud (OpenAI-compatible APIs, Anthropic). The command is **`syn`**. It has two
modes: *Chat*, and *Agent*, where the model reads, edits and runs commands in a folder with tools,
under one of four access levels (Ask, Accept edits, Plan, Auto). It works with keyboard and mouse,
on Linux, macOS and Windows (native, or inside WSL), in Spanish or English.

The maintainer writes in **Spanish** and is new to GitHub: answer them in Spanish, plainly, step by
step. The public repository is `Aleksis2099/synapsis`.

## Principles

- **KISS, setup included.** Prefer the simplest thing that works, for the code and for the user.
  No new dependency, service, daemon or Docker without a strong reason; extras that cost setup
  (browsers, scrapers, background suggestions) have been declined before. Ask before adding one.
- Nothing is sent to the model that the user didn't ask for: skills, `@files` and `/web` tools go
  only in the message that uses them.
- No telemetry. Network only to configured providers, the local SearXNG, pages opened by `/web`,
  and GitHub for `syn update`.

## Layout

```
src/
  main.rs      arguments, terminal setup, syn --help, --language
  app.rs       state, keyboard, mouse, slash commands (COMMANDS, /init, /undo, /export, /btw, retry),
               messages queued while the agent works (queue_message; agent.rs reads them each step),
               per-chat drafts (sync_draft), hand-off on quit, the event loop (ticks only when
               needs_tick: idle means asleep), most tests
  ui.rs        drawing and click areas (Hit); finished agent turns fold into one line; the todo
               panel on the right
  input.rs     the multi-line input box: wrapping, mouse positioning, history
  markdown.rs  markdown → styled, wrapped lines (code blocks, tables)
  agent.rs     agent loop, permissions, system prompt (with git_context: branch and short status,
               once per chat), request retries, /compact and auto-compact, file snapshots for /undo,
               the explore subagent (explore_model), chat titles
  tools.rs     agent tools (list_dir, glob, grep, read_file, edit_file, write_file, bash/powershell,
               ask_user: a question with options, shown as a dialog like approvals; todo: a checklist;
               explore: a read-only subagent, run in agent.rs, that returns only a report)
  shell.rs     !command, the shell (bash; PowerShell on Windows), sudo
  connect.rs   /connect wizard and provider presets
  config.rs    config.toml, auth.json (API keys), state.json (UI state, theme, language)
  session.rs   chats saved on disk (with each chat's draft); per-run undo history; /export markdown;
               several windows: each re-reads a chat another one wrote (disk_mtime) before using it,
               saves only what it changed, and `<id>.bg` marks (pid) a chat whose agent runs in
               another synapsis; `<id>.stop` asks that one to stop it
  background.rs agents in Auto mode that go on after quit: `syn --background <ids>`, detached,
               exits when the last one ends (marks in sessions/<id>.bg)
  lang.rs      Spanish/English: t() and tr!
  images.rs    pasted images, clipboard reading, previews
  clipboard.rs copying (wl-copy, xclip, pbcopy, OSC 52)
  mentions.rs  @file tags
  web.rs       /web: SearXNG search and page fetching
  skills.rs    skills (~/.config/synapsis/skills/<name>/SKILL.md)
  theme.rs     color themes
  update.rs    syn update
  print.rs     syn -p: one request to the agent without the screen
  llm/         openai.rs, anthropic.rs (marks prompt caching with cache_control), ollama.rs, sse.rs,
               shared types in mod.rs
install.sh     installer for Linux, macOS and WSL (downloads a release, or builds a clone)
install.ps1    installer for Windows
.github/workflows/ci.yml  tests on Linux, macOS and Windows; a vX.Y.Z tag publishes a release
```

Data lives in `~/.config/synapsis/` (config.toml, skills) and `~/.local/share/synapsis/` (auth.json,
sessions, images, state.json), on every system, Windows included.

## Build and test

```sh
cargo build
cargo test                            # must pass, with and without network
cargo test -- --ignored --nocapture   # live tests against a local Ollama (TEST_MODEL=gemma4:e4b)
cargo run --release                   # open the TUI
./install.sh                          # from a clone: builds and installs syn in ~/.local/bin
```

- Rust edition 2024, minimum Rust 1.89. Keep `cargo build` free of warnings.
- Tests must pass **without network** too (CI has no Ollama). To check locally:
  `unshare -rn sh -c "ip link set lo up; <test binary>"`.
- Windows and macOS code can be type-checked on Linux without their toolchains; a fake C compiler
  is enough for `cargo check`:
  ```sh
  rustup target add x86_64-pc-windows-gnu x86_64-apple-darwin
  CC_x86_64_pc_windows_gnu=true AR_x86_64_pc_windows_gnu=true cargo check --tests --target x86_64-pc-windows-gnu
  CC_x86_64_apple_darwin=true AR_x86_64_apple_darwin=true cargo check --tests --target x86_64-apple-darwin
  ```
- `--ignored` runs more than the Ollama tests: some need SearXNG and internet (web.rs),
  `FETCH_COMMAND`, `TEST_IMAGE` (a picture containing "42" and a red shape) or an image in the
  clipboard. To run one, filter by name.
- `macos_clipboard` and `windows_clipboard` are `#[ignore]` because they replace the system
  clipboard: CI runs them, don't run them on the user's machine.
- CI runs `cargo test --locked`, builds the release programs and tries both installers on them
  (`SYNAPSIS_RELEASES` and `SYNAPSIS_PREFIX` point them at local files and a scratch folder).
  It has no lint or format step, and the repo has no rustfmt or clippy config. Lines go well past
  rustfmt's default width, so don't run `cargo fmt` over the whole project.

## Rules for changes

- **Every user-visible text is bilingual**, written next to its translation where it is used:
  `t("Guardar", "Save")`, or `tr!("{n} chats", "{n} chats", n)` when it has data (`src/lang.rs`).
  Lists keep both (see `COMMANDS` in app.rs). The installers do the same (`t` in install.sh, `T` in
  install.ps1). What goes to the model (prompts, tool descriptions, transcripts) is in English.
- Tests run in Spanish by default; `lang::set` is per thread in tests, so a test may switch to
  English without affecting others.
- **Tests never touch the user's real files or clipboard.** `State::save` and `copy()` do nothing
  under `cfg(test)`; use temporary folders for everything else.
- Code comments are short, plain English and explain *why*. Keep the existing style.
- Platform differences go behind `cfg!(windows)` / `cfg!(target_os = "macos")`, with Unix-only
  APIs under `#[cfg(unix)]`. Commands run through `shell::command` (bash, or PowerShell on Windows).
- Don't use a version of a crate without checking it builds with Rust 1.89 and `--locked`.

- The user docs are `README.md` (Spanish) and `README.en.md` (English): update both.
- The agent only loads an `AGENTS.md` or `CLAUDE.md` under 40,000 bytes (`system_prompt` in
  agent.rs); a bigger one is skipped silently.

## Security

- API keys go in `auth.json` (mode 0600 on Unix), never in `config.toml`, never in logs or commits.
- A `sudo` password is kept only in memory for 5 minutes; it never goes to the model or to
  environment variables (it reaches sudo through a temporary SUDO_ASKPASS helper).
- `web_fetch` refuses local and private addresses; web content is marked as untrusted for the model.
- The repository is public: never commit personal data. Commits use the GitHub noreply address.

## Releases

1. Bump `version` in `Cargo.toml` and add an entry at the top of `CHANGELOG.md` (in Spanish, for
   users: what changed and why it matters).
2. Commit (messages in Spanish, e.g. `synapsis 0.14.0: …`). The maintainer pushes `main`.
3. When CI is green on all three systems, create an annotated tag `vX.Y.Z` and push it
   (`git push --follow-tags`). CI checks the tag matches `Cargo.toml` and publishes four programs:
   Linux musl, macOS arm64 and x86_64, Windows x86_64 (zip). `syn update` and the installers download
   the latest release.
4. Don't tag before CI is green: a tag publishes immediately, and its run only builds (the tests
   already passed on `main` with the same code). `rust-cache` keeps compiled dependencies between runs.

GitHub's macOS arm64 runners are often unavailable, so CI uses `macos-26-intel`, which also builds
the Apple-chip program.
