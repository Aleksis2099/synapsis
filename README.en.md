<div align="center">

# ◆ synapsis

**AI chat and agents in your terminal, with local or cloud models.**

A TUI written in Rust that you use with the keyboard *and* the mouse. It talks to Ollama, LM Studio,
llama.cpp, OpenAI, Anthropic, OpenRouter, Gemini, Groq and any OpenAI-compatible API. It can work as
an agent that reads, edits and runs things in your project, with the level of access you choose.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.89%2B-orange.svg)
![Linux, macOS and Windows](https://img.shields.io/badge/platform-Linux%20%C2%B7%20macOS%20%C2%B7%20Windows-lightgrey.svg)

[Español](README.md) · **English**

</div>

```
 ☰  ◆ synapsis        │  Chat   Agent  │  ollama › gemma4:e4b ▾                   ? Ask ⇥   ? help
 ＋  New chat          │ ┃ You  ⧉ copy
 CHATS (3)            │ ┃ Fix the bug in main.rs please
 ▾ ● Work             │
 ◇ Fix the bug i… ✎ ✕ │ ┃ ◆ gemma4:e4b  ⧉ copy
   20:09 · agent      │ ┃ ▸ Thinking · 2 lines (click to show)
 ◇ Backup script…     │ ┃ I'll look at the file.
   19:37 · agent      │ ┃ ⚙ read_file src/main.rs
 ──────────────────── │ ┃   ↳      1    fn main() {
 ○ Article summar…    │ ┃ ▍ Done
   19:52 · chat       │ ┃ The problem was an unwrap():
                      │ ┃ ╭─ rust ⧉ copy
                      │ ┃ │ fn main() { println!("hello"); }
                      │ ┃ ╰─
                      │╭─ Agent · Ask ───────────────── Enter send · ⇧Enter new line · ! shell ─╮
                      ││ Ask the agent…                                                       │
                      │╰──────────────────────────────────────────────────────────── ➤ Send ─╯
```

## Features

- **Two modes**: *Chat* to talk and *Agent* to work in a folder with tools
  (`list_dir`, `glob`, `grep`, `read_file`, `edit_file`, `write_file` and `bash`, or `powershell` on Windows).
  When unsure, it **asks you with options** (`ask_user`) instead of guessing.
- **Four access levels for the agent**, with `Tab`: *Ask*, *Accept edits*, *Plan* (read-only) and *Auto*.
- **Local or cloud**: Ollama (its own API), any OpenAI-compatible server, and Anthropic.
  `/connect` adds providers step by step.
- **Mouse**: click chats, models, modes and buttons. Drag to **select and copy** text.
- **Images**: Ctrl+V (Alt+V on Windows) pastes a screenshot, and you can drop files too; they show in the chat. Works with vision models.
- **`@file`**: tag files or folders and their content goes with the message.
- **`/web`**: internet search through a local SearXNG, for local models too.
- **`!command`**: runs in your shell (even with `sudo`) and the model sees the output.
- **Skills**: reusable instructions (`/name request`) that are only loaded when you use them.
- **Several chats at once**, saved on disk. `Ctrl+R` or `syn -r` continues an earlier one, and you
  can sort them into **groups** with a name and a color (`F3`). The model **names** them by topic.
- **Each chat remembers its folder**, so the agent always works in the right project.
- **Context indicator** at the bottom right: how much of the model's context the chat takes.
- **Tables** drawn with borders and aligned columns.
- **`/compact`** summarizes long chats and **`/retry`** repeats the last answer.
- **Themes** with `/theme`: Tokyo Night, Catppuccin, Gruvbox, Nord and Light.
- **In Spanish or English**: the installer asks and `/language` changes it.
- **API keys** kept only on your computer, readable only by your user.
- **`syn update`** updates to the latest version.

## Installation

### Linux and macOS

```sh
curl -fsSL https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.sh | bash
```

It downloads the ready-made program, puts the **`syn`** command in `~/.local/bin` and tells you if
that folder is not in your `PATH`. It needs neither `sudo` nor Rust. There is a program for Linux
x86_64, Apple-chip Macs and Intel Macs; on other computers, like Linux ARM, the installer builds it.

The first time, it asks which language you want (Spanish or English).

On macOS it is **in testing**: if something fails, tell us in
[Issues](https://github.com/Aleksis2099/synapsis/issues). Two details:

- Old versions of the Terminal app don't show the colors well. Use iTerm2 or Ghostty.
- For `Alt+↑ / Alt+↓`, set your terminal's Option key to act as Meta (or Alt).

### Windows

Open **PowerShell** (no need to run it as administrator) and paste:

```powershell
irm https://raw.githubusercontent.com/Aleksis2099/synapsis/main/install.ps1 | iex
```

It downloads `syn.exe`, puts it in `~\.local\bin` and adds that folder to your `PATH`. Then type `syn`.
It works on 64-bit Windows 10 and 11, ARM ones included.

On Windows it is **in testing**: if something fails, tell us in
[Issues](https://github.com/Aleksis2099/synapsis/issues). Differences from Linux:

- Use **Windows Terminal** (it comes with Windows 11). The old console looks worse.
- **Alt+V** pastes images: Windows Terminal keeps Ctrl+V and doesn't paste images.
- `!command` and the agent use **PowerShell** (`pwsh` if you have it installed). `!sudo` doesn't ask
  for a password: it runs as typed.
- `/web` needs a SearXNG you install yourself; `--searxng` is only for Linux and macOS.

You can also use synapsis inside WSL, Microsoft's Linux: install Ubuntu with `wsl --install` and
paste the Linux `curl` command there.

### From the source code

```sh
git clone https://github.com/Aleksis2099/synapsis.git
cd synapsis
./install.sh
```

Inside a copy of the repository, the installer builds it. It checks for `git`, a C compiler and Rust
(1.89 or newer); if something is missing, it tells you how to install it and asks before using
`sudo`. `cargo install --path .` also works, and puts `syn` in `~/.cargo/bin`.

### Installer options

| Option | What it does |
|---|---|
| `./install.sh` | Installs synapsis |
| `./install.sh --searxng` | Also installs SearXNG in your user, for `/web` |
| `./install.sh --uninstall` | Removes the program and keeps your chats and configuration |
| `./install.sh --purge` | Removes the program and also deletes configuration, keys and chats |

Without downloading the repository: `curl -fsSL …/install.sh | bash -s -- --searxng`, with the address above.
`SYN_LANG=en` (or `es`) chooses the language without asking.

### Updating

```sh
syn update
```

If there is a new version on GitHub, it downloads it and replaces `syn` (on Windows, with
`install.ps1`). Your chats and your configuration are not touched. synapsis never updates by itself.

With a version older than 0.6.0, which has no `syn update`, run the `curl` command above again.
If you work in your own copy of the repository: `git pull && ./install.sh`.

### Optional

- **Ollama** for local models: <https://ollama.com/download>
- On Linux, **wl-clipboard** (Wayland) or **xclip** (X11) to copy and paste images.
- **SearXNG** for `/web`: `./install.sh --searxng`.

## Getting started

```sh
syn                              # opens the interface
syn --agent -C ~/my-project      # agent mode in that folder
syn -r                           # continue an earlier chat (Enter: the last one)
syn -m ollama/gemma4:e4b         # with a given model (provider/model)
syn update                       # update to the latest version
syn --help
```

1. If you have Ollama running, its models show up by themselves in `Ctrl+P`.
2. For a cloud service type `/connect`, choose the provider and paste your API key.
3. Type and press Enter. `Shift+Tab` switches between Chat and Agent, and `Tab` changes the agent's
   access. `F1` shows every shortcut.

## Providers

### `/connect` (step by step)

Type `/connect` or choose **＋ Connect a provider…** in `Ctrl+P`:

1. Choose the provider: OpenAI, Anthropic, OpenRouter, Gemini, Groq, DeepSeek, Mistral, xAI,
   Together, Fireworks, Cerebras, Moonshot, Hugging Face, Ollama (local or on another machine),
   LM Studio, llama.cpp, vLLM, or **another OpenAI/Anthropic-compatible one**.
2. Paste the API key or type the URL, depending on the case.
3. synapsis tests the connection by asking for the list of models, and saves it.

Keys are saved in `~/.local/share/synapsis/auth.json` with permissions 600, never in
`config.toml`. You can also use environment variables (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`…).

### In the configuration file

The first time, `~/.config/synapsis/config.toml` is created (path: `syn --config-path`) with Ollama,
LM Studio, Anthropic, OpenAI, OpenRouter, Gemini, Groq, DeepSeek and Mistral already set up. To add
another OpenAI-compatible server:

```toml
[[providers]]
name = "my-server"
kind = "openai"                 # openai | anthropic | ollama
base_url = "http://localhost:8080/v1"
api_key_env = "MY_SERVER_KEY"   # optional
```

In the model list (`Ctrl+P`) you can type `provider/model` to use a model that isn't listed.

## Shortcuts

| Key | Action |
|---|---|
| Enter / Shift+Enter (or Alt+Enter, Ctrl+J) | Send / new line |
| Shift+Tab · Ctrl+T | Switch between Chat and Agent |
| Tab | The agent's access: Ask → Accept edits → Plan → Auto |
| Ctrl+P | Choose model |
| Ctrl+N | New chat |
| Ctrl+R | Find an earlier chat and continue it |
| F2 | Rename the chat |
| F3 | Put the chat in a group |
| Alt+↑ / Alt+↓ | Previous / next chat |
| Esc · Ctrl+C | Stop the answer |
| Ctrl+O | Turn the agent's Auto mode on or off |
| Ctrl+Y | Copy the last answer |
| Ctrl+V · Alt+V | Paste an image (or text) from the clipboard. On Windows, Alt+V |
| Ctrl+B | Show or hide the side panel |
| PgUp / PgDn · wheel | Scroll the chat |
| F1 | Help |
| Ctrl+Q | Quit |

Typing `/` opens a menu with every command and your skills: `/new`, `/resume`, `/model`,
`/connect`, `/chat`, `/agent`, `/plan`, `/auto`, `/rename`, `/title`, `/group`, `/web`, `/retry`, `/compact`, `/theme`, `/language`, `/cd`, `/init`, `/undo`, `/export`, `/btw`, `/skills`, `/clear`, `/help`, `/quit`.

## Language

synapsis is in Spanish or English. The first time you install it, the installer asks which one you
want and suggests your system's. Afterwards:

- **`/language`** switches to the other language right away; `/language en` or `/language es`
  chooses one.
- **`syn --language en`** changes it from the terminal.

It is kept for next time. The model answers in the language you write in, whatever synapsis's is.

## Long chats and repeated answers

- At the bottom right, **`context 12k/32k · 37%`** tells how much the model read and wrote in its last
  answer, against what fits. Past 80% it turns yellow and suggests `/compact`; past 95%, red, because
  the model starts to forget the beginning of the chat.
- What fits comes from `num_ctx` in Ollama, or from the list of models in Anthropic and OpenRouter. If
  your provider doesn't say it, only the tokens show; add `context = 128000` (or whatever it is) to
  that provider in `config.toml` to see the percentage too.
- **`/compact`** asks the model for a summary and, from then on, sends it only that summary and what
  follows. What came before stays on screen. A summary loses details: if you need something exact,
  repeat it.
- Past **90%**, synapsis makes that summary by itself before sending your next message, so a long
  task doesn't break halfway.
- If the API fails for a moment (rate limit, server error, no connection) before answering, synapsis
  waits and tries again up to 3 times (2, 5 and 15 s).
- **`/retry`** deletes the last answer and asks for it again. You can switch models first with
  `Ctrl+P`. In agent mode, what already changed in your files is not undone (for that, `/undo`).

## Drafts and export

- **Each chat has its own input.** If you write something in a chat and switch to another, the text
  (and pasted images) stays in the first one: you can write messages for several chats at once. In the
  list, chats with something unsent say `✎ draft`.
- Drafts are saved on disk with the chat, so they are not lost if synapsis closes.
- **`/export`** saves the whole chat as Markdown in the working folder (`chat-chat-name.md`; it never
  overwrites an earlier one). `/export notes/chat.md` chooses the file. It includes your messages, the
  answers, the reasoning (folded), the tools the agent used and what they returned.

## Several windows

You can have synapsis open in several terminals at once: they all use the same chats.

- Before using a chat, each window checks whether another one changed it and reads the new version.
  Back in a window, chats another one created show up and the ones it deleted go away.
- On quit, a window saves only the chats that were working in it, so it never puts an old copy over
  what you wrote in another one.
- While an agent works in one window, in the others that chat says `working`, updates by itself and
  can't be written in until it finishes. **Esc** stops it from any of them.

## Chat names

- At first, the chat is named after your first sentence. When the first answer arrives, the model
  gives it a short name from the topic (for example "MXN to DOP exchange rates"). It is one more
  small request, in the background, and it doesn't change a name you chose.
- **`/title`** asks the model for a new name from the whole chat, useful if the topic changed. It
  shows in the rename box: Enter accepts it (you can edit it first) and Esc leaves the old one. It
  never changes the name without asking you.
- To turn the automatic name off, set `auto_title = false` in `config.toml`.

## Chat groups

With `F3` or `/group name` you put the chat in a group. The side panel shows each group as a section
with its color. Chats without a group go at the end, under a line.

- Click a group's title: it folds or unfolds. Folded, it takes one line, says how many chats it has
  and shows if one is waiting for permission (`⚠`), working, or has a new answer (`●`).
- Click the group's `●`: it changes the color. Click `✎` (it shows when you hover): rename it.
- With an empty name, the chat leaves the group (`F3`) or the group is undone (`✎`). Chats are not deleted.
- A group exists while it has a chat.

## Mouse and copying

- **Click** chats, the model, the modes, `⧉ copy`, and `▸` to unfold the reasoning or the output of
  the tools. Drag the side panel's border to change its width.
- **Double click** a chat in the panel (or click `✎`) to rename it. Also with `F2` or
  `/rename name`. If you leave it empty, it goes back to the chat's first sentence.
- **Drag over text** (messages or input): on release it is copied to the clipboard and to the
  primary selection (middle click). If you go past the edge, the chat scrolls.
- **Shift+drag** uses the terminal's own selection.

## Images

- **Ctrl+V** or **Alt+V** pastes the image in the clipboard. On Windows, Alt+V.
- **Drop a file** on the terminal (or paste its path). Images are attached and other files are
  tagged with `@`.
- `@photo.png` attaches the image too.

`[Image #1]` shows in the text; if you delete that mark, the image is not sent. Once sent, the chat
shows a small preview; a click opens it in your image viewer. PNG, JPEG, WebP and GIF up to 20 MB.
The model must accept images, for example `gemma4`, `qwen2.5vl` or `llava` in Ollama, Claude or GPT-4o.

## Tagging files: `@`

Type `@` and a search over the files of the current folder appears, respecting `.gitignore`:

```
explain @src/main.rs and compare it with @src/app.rs
```

The content goes **only in that message**. Binaries are not sent and very big files are cut short.

## Searching the internet: `/web`

```
/web what's new in the latest version of Rust?
```

In that message the model gets `web_search` (searches with your local SearXNG) and `web_fetch`
(opens a page as text). Without `/web` nothing extra is sent. Web content is marked as untrusted,
and `web_fetch` doesn't open addresses of your computer or your local network.

It needs SearXNG. `./install.sh --searxng` installs it in your user, without Docker or sudo, as a
systemd user service that only listens on `127.0.0.1:8888`. macOS has no systemd: the installer
gives you the `start_command` line for `config.toml`. It doesn't start with the system: synapsis
turns it on when you use `/web`. If you already have another instance, change it in `config.toml`:

```toml
[web]
searxng = "http://127.0.0.1:8888"
start_command = "systemctl --user start searxng"
```

### Pages that need JavaScript (optional)

Some pages arrive almost empty because they load their content with JavaScript. For those you can
name a program that reads them. It has been tried with [Obscura](https://github.com/h4ckf0r0day/obscura)
0.2.9, a browser without a window (44 MB download, Linux x86_64):

```sh
curl -fsSL https://github.com/h4ckf0r0day/obscura/releases/download/v0.2.9/obscura-x86_64-linux-no-render.tar.gz | tar xz -C ~/.local/bin obscura
```

And in the `[web]` section of `config.toml`:

```toml
fetch_command = "obscura fetch --dump markdown --timeout 20 --quiet {url}"
```

It is only used when the page brings very little text. Any program that prints the page's text will
do; it runs without a shell and without your API keys. It doesn't get past anti-bot blocks, and some
pages (Bluesky, for example) still can't be read. Then the model is told so it doesn't make things up.

## Shell mode: `!command`

```
!git status
!sudo pacman -Syu --noconfirm
!cd ~/another-project
```

- It runs in bash (on Windows, in PowerShell) in the current folder and the output shows live.
- The model will see it as context in your next message ("why did it fail?").
- **sudo** (Linux and macOS) asks for the password in a masked dialog. It goes neither to the model
  nor to environment variables, and it is only remembered in memory for 5 minutes.
- It is not an interactive terminal: use non-interactive options such as `-y` or `--noconfirm`.

## Agent mode

Reading tools run without asking. For the rest, `Tab` (or a click on the mode) chooses how much the
agent can do in that chat:

| Mode | Edit files | Run commands |
|---|---|---|
| **Ask** (default) | Asks for permission | Asks for permission |
| **Accept edits** | Without asking inside the working folder; outside it or in `.git`, it asks | Asks for permission |
| **Plan** | Blocked | Blocked |
| **Auto** | Without asking | Without asking |

- When it asks, it shows, in place of the input, a preview (diff or command) to **Allow**, **Always
  allow** (that tool, in that chat) or **Deny**.
- When it is done, its thinking and the tools it used are **folded** into one line
  (`▸ Thinking and 5 tools (bash ×5) · click to show`), so you can read the answer without clutter.
  A click opens them; another folds them again. While it works you see them open.
- In **Plan** the agent investigates and proposes the steps. When you're convinced, press `Tab` to
  leave Plan and ask it to do it.
- The change applies right away, even while the agent works. Then `Tab` skips *Auto*, so it isn't
  turned on by accident; use `Ctrl+O` if you want it.
- The mode is not saved: when synapsis opens again, every chat starts in *Ask*.
- **Queued messages:** while the agent works you can keep writing. Enter queues your message (you see
  it as `⏳ queued: …`) and the agent reads it at its next step, without stopping what it does: useful
  to correct it or add something halfway through a task. If it finishes first, it answers your message
  right after. Esc stops it, and queued messages stay in the chat.
- **`/btw <question>`** is a side question: the model answers in a separate box using what is in the
  chat, but neither the question nor the answer stays in the chat, and the agent goes on without
  noticing. Useful for "which file was it changing?" or "what does that error mean?". It works in chat
  mode too.
- **`/undo`** puts the files the agent edited or created in its last turn back as they were; repeat
  it to go further back. It needs no git. It covers only `edit_file` and `write_file`: what it does
  with commands (`bash`) is not undone, and it is forgotten when synapsis closes.

### Task list and git

- In tasks of 3 or more steps, the agent keeps a **task list** (`todo`). It shows in a **panel on the
  right** that updates as it works: done tasks are crossed out (`☑`), the next one highlighted (`▸`)
  and pending ones have `☐`. The `✕` closes it until the agent writes a new list. If the window is
  narrow, the list shows inside the chat.
- If the folder is a git repository, at the start of the chat the agent gets the branch and a short
  `git status`. It is taken once per chat, so the model can reuse its cache.

### Working on after closing

If you close synapsis (`Ctrl+Q`, `/quit`) while an agent in **Auto** mode is working, it doesn't
stop: synapsis gives you the terminal back with a message like this one, and the agent goes on in the
background.

```
◆ synapsis keeps working with 2 agents in the background.
  It will close completely when they finish. To see how they are doing:

    syn --resume
```

- Another synapsis without a screen (`syn --background`) continues those chats from where they were
  saved and **closes by itself** when the last one ends. While it waits for the model it uses no CPU.
- It goes on even if you close the terminal window.
- **Only chats in Auto mode go on.** Those that ask for permission or ask questions stop on quit: in
  the background nobody could answer them and they would never end. If an agent in Auto asks something
  with `ask_user`, the question stays unanswered and it decides.
- If a command was halfway when you closed, it is cut short: the agent knows and runs it again if
  needed.
- If you open synapsis again meanwhile, those chats say `working` and update by themselves; you can't
  write in them until they finish, but **Esc stops them**. To use nothing, synapsis only wakes up
  when there is something to show.
- What the agent changes in the background is not in `/undo`.

### The `explore` subagent

In large projects, searching fills the context: reading 20 files to find something can take almost
all a local model can hold. For that the agent can send an **explorer**:

- It works with its own conversation and **can only read** (`list_dir`, `glob`, `grep`, `read_file`),
  so it never asks for permission. While it searches you see what it does (`↳ grep /login/`).
- The main agent gets only its **report** (files, lines and the answer), not what it read.
- One at a time, inside synapsis: no new processes, and hardly any extra RAM.
- It uses the chat's model. In `config.toml`, `explore_model = "provider/model"` picks another (for
  example, a cheap one from an API). With Ollama the same one is best: another local model would load
  apart and use more RAM.

### The agent's questions

When there is a decision only you can make (which approach, how far, a preference), the agent asks
you with `ask_user` and a box with 2 to 4 options appears at the bottom, in place of the input:

- Press an option's **number**, or move with `↑↓` and press Enter. A click works too.
- **Type** to give your own answer and press Enter.
- **Esc** closes the question without answering; the agent decides, or asks you in its reply.

It works in every mode, *Plan* and *Auto* too, because asking changes nothing.

### `AGENTS.md`, `CLAUDE.md` and `/init`

If the folder has an `AGENTS.md` or a `CLAUDE.md` (or both), they are added to the agent's
instructions. It is the place to tell it what it can't see in the code: how to test, which
conventions there are.

`/init` gives the agent the project's context before you ask for anything:

- If there is an `AGENTS.md` or `CLAUDE.md`, it reads it, looks through the project **without
  changing anything** and sums up what it understood (and what looks out of date).
- If there is none, it explores the project and writes its `AGENTS.md`.

You can add notes: `/init look mostly at the api folder`. It switches the chat to agent mode if it was
in chat.

## Without the screen: `syn -p`

For scripts and automated tasks: one request to the agent, and the answer comes out in the terminal.

```sh
syn -p "what does src/main.rs do?"
cat error.log | syn -p "why does it fail?"       # what comes through stdin goes with the request
syn -p "fix the failing test" --auto             # allows editing and running without asking
```

The answer goes to standard output; the tools it uses (`⚙ bash ls`), to standard error. Without
`--auto`, what would need permission is denied. It uses the last model, or another with `-m`. It
exits with code 1 if something fails.

## Skills

A skill is a folder with a `SKILL.md` inside `~/.config/synapsis/skills/`:

```markdown
---
name: summarize
description: Summarizes long texts in key points
---
Summarize the user's text in 3–5 points, in their language.
```

Use it with `/summarize <your text>`. It is only sent when you call it; `/skills` lists them.

## Privacy and data

| What | Where |
|---|---|
| Configuration | `~/.config/synapsis/config.toml` |
| Keys from `/connect` | `~/.local/share/synapsis/auth.json` (permissions 600 on Linux and macOS) |
| Chats | `~/.local/share/synapsis/sessions/` |
| Pasted images | `~/.local/share/synapsis/images/` (deleted with their chat) |

On Windows they are the same folders inside your user: `C:\Users\<you>\.config\synapsis`, etc.

synapsis has no telemetry. It only connects to the providers you set up, to your local SearXNG, to
the pages the model opens with `/web`, and to GitHub when you run `syn update`.

## Development

```sh
cargo run --release
cargo test                           # interface, mouse, each API's formats
cargo test -- --ignored --nocapture  # tests with a local Ollama (TEST_MODEL=gemma4:e4b)
```

```
src/
  main.rs      arguments and terminal     app.rs       state, keyboard, mouse
  ui.rs        drawing and click areas    markdown.rs  markdown → styled lines
  agent.rs     agent loop                 tools.rs     agent tools
  connect.rs   /connect wizard            shell.rs     !command and sudo
  images.rs    images and clipboard       mentions.rs  @file
  web.rs       /web                       skills.rs    skills
  session.rs   chats                      config.rs    configuration
  lang.rs      Spanish and English
  llm/         openai.rs, anthropic.rs, ollama.rs, sse.rs
```

Each text of the interface is written next to its translation where it is used:
`t("Guardar", "Save")`, or `tr!("{n} chats", "{n} chats", n)` when it has data.

When a `vX.Y.Z` tag is pushed, GitHub tests the code on Linux, macOS and Windows, builds it and
publishes the programs the installers download (`.github/workflows/ci.yml`).

The changes in each version are in [CHANGELOG.md](CHANGELOG.md) (in Spanish).

## License

[MIT](LICENSE) © 2026 Aleksis2099
