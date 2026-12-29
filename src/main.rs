mod agent;
mod app;
mod background;
mod clipboard;
mod config;
mod connect;
mod images;
mod input;
mod lang;
mod llm;
mod markdown;
mod mentions;
mod print;
mod session;
mod shell;
mod skills;
mod theme;
mod tools;
mod ui;
mod update;
mod web;

use std::io::stdout;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use crossterm::event::{
    DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste, EnableFocusChange, EnableMouseCapture,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::execute;

use crate::app::{App, StartOptions};
use crate::config::{Config, Mode};
use crate::lang::t;

const HELP_ES: &str = "synapsis (syn) — chat y agentes de IA en la terminal

Uso: syn [opciones]
     syn update            Actualizar a la última versión de GitHub

  -r, --resume             Elegir un chat anterior para continuarlo (Enter: el último)
  -a, --agent              Empezar en modo agente
  -m, --model PROV/MODELO  Modelo inicial, p. ej. ollama/qwen3:8b o anthropic/claude-opus-5-5
  -p, --print PETICIÓN     Hacer una petición al agente sin pantalla e imprimir la respuesta
                           (para scripts; lo que se pase por stdin se añade a la petición)
      --auto               Con -p: permitir editar y ejecutar sin preguntar (sin él, se deniega)
  -C, --dir CARPETA        Carpeta de trabajo del agente
  -c, --config ARCHIVO     Archivo de configuración alternativo
      --config-path        Mostrar la ruta de la configuración y salir
      --language es|en     Idioma de synapsis (español o inglés)
  -V, --version            Mostrar la versión
  -h, --help               Mostrar esta ayuda
";

const HELP_EN: &str = "synapsis (syn) — AI chat and agents in the terminal

Usage: syn [options]
       syn update            Update to the latest version from GitHub

  -r, --resume             Choose an earlier chat to continue (Enter: the last one)
  -a, --agent              Start in agent mode
  -m, --model PROV/MODEL   Starting model, e.g. ollama/qwen3:8b or anthropic/claude-opus-5-5
  -p, --print REQUEST      Ask the agent without the screen and print the answer
                           (for scripts; what comes through stdin is added to the request)
      --auto               With -p: allow editing and running without asking (without it, denied)
  -C, --dir FOLDER         The agent's working folder
  -c, --config FILE        Another configuration file
      --config-path        Show the path of the configuration and quit
      --language es|en     synapsis's language (Spanish or English)
  -V, --version            Show the version
  -h, --help               Show this help
";

fn help() -> &'static str {
    lang::t(HELP_ES, HELP_EN)
}

struct Args {
    opts: StartOptions,
    dir: Option<PathBuf>,
    config: Option<PathBuf>,
    print: Option<String>,
    auto: bool,
    /// `--background <ids>`: chats to continue without a screen (started by synapsis on quit).
    background: Option<Vec<String>>,
}

fn parse_args() -> Result<Option<Args>> {
    let mut args = Args { opts: StartOptions { mode: None, model: None, resume: false }, dir: None, config: None, print: None, auto: false, background: None };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{}", help());
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("synapsis {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--config-path" => {
                println!("{}", config::config_path().display());
                return Ok(None);
            }
            "--language" => {
                let v = it.next().unwrap_or_default();
                let l = lang::Lang::parse(&v).with_context(|| tr!("idioma desconocido: {v} (es o en)", "unknown language: {v} (es or en)"))?;
                let mut state = config::State::load();
                state.language = l.code().into();
                state.save();
                lang::set(l);
                println!("{}", lang::t("synapsis estará en español", "synapsis will be in English"));
                return Ok(None);
            }
            "-r" | "--resume" | "--continue" => args.opts.resume = true,
            "-a" | "--agent" => args.opts.mode = Some(Mode::Agent),
            "-m" | "--model" => {
                let v = it.next().with_context(|| lang::t("falta el valor de --model", "--model needs a value"))?;
                let (p, m) = v.split_once('/').with_context(|| lang::t("--model debe ser PROVEEDOR/MODELO", "--model must be PROVIDER/MODEL"))?;
                args.opts.model = Some((p.to_string(), m.to_string()));
            }
            "-p" | "--print" => {
                args.print = Some(it.next().with_context(|| lang::t("falta la petición de -p", "-p needs a request"))?);
            }
            "--auto" => args.auto = true,
            "--background" => {
                args.background = Some(it.by_ref().collect());
            }
            "-C" | "--dir" => args.dir = Some(it.next().with_context(|| lang::t("falta la carpeta", "the folder is missing"))?.into()),
            "-c" | "--config" => args.config = Some(it.next().with_context(|| lang::t("falta el archivo", "the file is missing"))?.into()),
            other => bail!("{}\n\n{}", tr!("opción desconocida: {other}", "unknown option: {other}"), help()),
        }
    }
    Ok(Some(args))
}

fn restore_terminal(kb: bool) {
    let mut out = stdout();
    if kb {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(out, DisableMouseCapture, DisableBracketedPaste, DisableFocusChange, crossterm::style::Print(theme::RESET_CURSOR));
    ratatui::restore();
}

#[tokio::main]
async fn main() -> Result<()> {
    let chosen = lang::Lang::parse(&config::State::load().language);
    lang::set(chosen.unwrap_or_else(lang::Lang::detect));
    if std::env::args().nth(1).as_deref() == Some("update") {
        return update::run().await;
    }
    config::migrate_from_aitui();
    let Some(args) = parse_args()? else { return Ok(()) };
    if let Some(dir) = &args.dir {
        std::env::set_current_dir(dir).with_context(|| tr!("no se pudo entrar en {}", "could not enter {}", dir.display()))?;
    }
    let cfg = Config::load(args.config)?;
    let cwd = std::env::current_dir()?;
    if let Some(ids) = args.background {
        return background::run(cfg, ids).await;
    }
    if let Some(prompt) = args.print {
        let ok = print::run(cfg, cwd, args.opts.model, prompt, args.auto).await?;
        std::process::exit(if ok { 0 } else { 1 });
    }

    let mut terminal = ratatui::init();
    let kb = crossterm::terminal::supports_keyboard_enhancement().unwrap_or(false);
    // Focus events: coming back to this window reads what other windows wrote.
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste, EnableFocusChange)?;
    if kb {
        execute!(
            stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal(kb);
        default_hook(info);
    }));

    let app = App::new(cfg, cwd, args.opts);
    let res = app::run(&mut terminal, app).await;
    restore_terminal(kb);
    let (left, stopped) = res?;
    if let Some(text) = goodbye(left, stopped) {
        println!("{text}");
    }
    Ok(())
}

/// What synapsis says on quit when agents were working.
fn goodbye(left: usize, stopped: usize) -> Option<String> {
    let mut lines = Vec::new();
    if left > 0 {
        lines.push(if left == 1 {
            t("◆ synapsis sigue trabajando con 1 agente en segundo plano.", "◆ synapsis keeps working with 1 agent in the background.").to_string()
        } else {
            tr!("◆ synapsis sigue trabajando con {left} agentes en segundo plano.", "◆ synapsis keeps working with {left} agents in the background.")
        });
        lines.push(t(
            "  Se cerrará por completo cuando terminen. Para ver cómo van:",
            "  It will close completely when they finish. To see how they are doing:",
        ).into());
        lines.push(String::new());
        lines.push("    syn --resume".into());
        lines.push(String::new());
    }
    if stopped > 0 {
        lines.push(tr!(
            "  {stopped} agente(s) se detuvieron: solo siguen en segundo plano los que están en modo Auto.",
            "  {stopped} agent(s) were stopped: only those in Auto mode go on in the background."
        ));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod goodbye_tests {
    #[test]
    fn goodbye() {
        assert_eq!(super::goodbye(0, 0), None);
        let text = super::goodbye(2, 1).unwrap();
        assert!(text.contains("2 agentes en segundo plano") && text.contains("syn --resume") && text.contains("modo Auto"), "{text}");
    }
}

#[cfg(test)]
mod live_tests {
    //! Run with: cargo test -- --ignored --nocapture
    use crate::config::{Config, Mode};
    use crate::llm::{ChatRequest, Client, Message, StreamEvent};

    fn client(name: &str) -> Client {
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        Client::new(cfg.provider(name).unwrap().clone())
    }

    #[tokio::test]
    #[ignore]
    async fn ollama_chat_and_tool_call() {
        let model = std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into());
        let c = client("ollama");
        let models = c.list_models().await.unwrap();
        println!("models: {models:?}");

        let on = |e: StreamEvent| if let StreamEvent::Text(t) = e { print!("{t}") };
        let req = ChatRequest {
            model: model.clone(),
            system: None,
            messages: vec![Message::user("Di hola en 3 palabras.")],
            tools: vec![],
        };
        let done = c.stream(&req, &on).await.unwrap();
        println!("\n-- chat: {:?} usage={:?}", done.message.content, done.usage);
        assert!(!done.message.content.is_empty());

        let req = ChatRequest {
            model,
            system: crate::agent::system_prompt(Mode::Agent, &toml::from_str(crate::config::DEFAULT_CONFIG).unwrap(), std::path::Path::new(".")),
            messages: vec![Message::user("List the files in the current directory using the list_dir tool.")],
            tools: crate::tools::specs(),
        };
        let done = c.stream(&req, &on).await.unwrap();
        println!("\n-- agent: calls={:?} stop={:?}", done.message.tool_calls, done.stop_reason);
        assert!(!done.message.tool_calls.is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn agent_loop_creates_file() {
        use crate::agent::{AppEvent, RunCtx, RunEvent};
        use std::sync::{Arc, Mutex};
        let model = std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into());
        let dir = std::env::temp_dir().join(format!("synapsis-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let perms = Arc::new(Mutex::new(crate::agent::Perms { mode: crate::agent::AgentMode::Auto, ..Default::default() }));
        let ctx = RunCtx {
            session: "t".into(), run: 1, client: client("ollama"), model, mode: Mode::Agent,
            system: crate::agent::system_prompt(Mode::Agent, &cfg, &dir),
            messages: vec![Message::user("Create a file named hello.txt containing exactly the text: hola mundo. Then confirm with bash `cat hello.txt`.")],
            cwd: dir.clone(), max_steps: 8, perms, web: None, explore: None, queue: Default::default(), tx,
        };
        tokio::spawn(crate::agent::run(ctx));
        while let Some(AppEvent::Run { ev, .. }) = rx.recv().await {
            match ev {
                RunEvent::AssistantDone { message, .. } => println!("[assistant] {:?} calls={:?}", message.content, message.tool_calls),
                RunEvent::ToolResult(m) => println!("[tool {:?}] err={} {:?}", m.tool_name, m.is_error, m.content),
                RunEvent::Notice(t, e) => println!("[notice err={e}] {t}"),
                RunEvent::Finished => break,
                _ => {}
            }
        }
        let got = std::fs::read_to_string(dir.join("hello.txt")).unwrap_or_default();
        println!("file: {got:?}");
        assert!(got.contains("hola mundo"));
    }

    #[tokio::test]
    #[ignore]
    async fn plan_mode_changes_nothing() {
        use crate::agent::{AgentMode, AppEvent, Perms, RunCtx, RunEvent};
        use std::sync::{Arc, Mutex};
        let model = std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into());
        let dir = std::env::temp_dir().join(format!("synapsis-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("suma.py"), "def suma(a, b):\n    return a - b\n").unwrap();
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut msg = Message::user("Corrige el error de suma.py");
        msg.plan = Some(true);
        let ctx = RunCtx {
            session: "p".into(), run: 1, client: client("ollama"), model, mode: Mode::Agent,
            system: crate::agent::system_prompt(Mode::Agent, &cfg, &dir),
            messages: vec![msg], cwd: dir.clone(), max_steps: 8,
            perms: Arc::new(Mutex::new(Perms { mode: AgentMode::Plan, ..Default::default() })), web: None, explore: None, queue: Default::default(), tx,
        };
        tokio::spawn(crate::agent::run(ctx));
        let mut answer = String::new();
        while let Some(AppEvent::Run { ev, .. }) = rx.recv().await {
            match ev {
                RunEvent::AssistantDone { message, .. } => {
                    println!("[assistant] {} calls={:?}", message.content, message.tool_calls);
                    answer = message.content;
                }
                RunEvent::NeedApproval { .. } => panic!("plan mode must not ask"),
                RunEvent::Finished => break,
                _ => {}
            }
        }
        assert!(!answer.trim().is_empty());
        assert!(std::fs::read_to_string(dir.join("suma.py")).unwrap().contains("a - b"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn render_snapshot() {
        use crate::app::{App, StartOptions};
        use crate::llm::{Role, ToolCall};
        use ratatui::{Terminal, backend::TestBackend};
        let cfg: Config = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let mut app = App::new(cfg, std::env::temp_dir(), StartOptions { mode: Some(Mode::Agent), model: Some(("ollama".into(), "gemma4:e4b".into())), resume: false });
        app.current = 0;
        let s = app.cur_mut();
        s.push(Message::user("Arregla el bug en **main.rs** por favor"));
        let mut a = Message::new(Role::Assistant, "Voy a revisar el archivo.");
        a.model = Some("gemma4:e4b".into());
        a.reasoning = "El usuario quiere...\nprimero leo".into();
        a.tool_calls = vec![ToolCall { id: "1".into(), name: "read_file".into(), arguments: r#"{"path":"src/main.rs"}"#.into() }];
        s.push(a.clone());
        s.push(Message::tool_result(&a.tool_calls[0], "     1\tfn main() {\n     2\t    println!(\"hi\");\n     3\t}\n     4\t\n     5\t// fin", false));
        let mut b = Message::new(Role::Assistant, "## Listo\n\nEl problema era un `unwrap()`:\n\n```rust\nfn main() {\n    println!(\"hola\");\n}\n```\n\n- Punto uno con texto largo que debería envolverse correctamente en varias líneas sin romper palabras\n- Punto *dos*\n\n> nota final");
        b.model = Some("gemma4:e4b".into());
        s.push(b);
        s.push(Message::notice("Detenido por el usuario", false));
        let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
        term.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        for y in 0..buf.area.height {
            let line: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol().to_string()).collect();
            println!("{line}");
        }
        app.modal = crate::app::Modal::Help;
        term.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
    }

    #[tokio::test]
    #[ignore]
    async fn openai_compatible_via_ollama_v1() {
        use crate::config::{ProviderConfig, ProviderKind};
        let mut p: ProviderConfig = toml::from_str("name='o'\nkind='openai'\nbase_url='http://localhost:11434/v1'").unwrap();
        p.kind = ProviderKind::Openai;
        let c = Client::new(p);
        println!("models: {:?}", c.list_models().await.unwrap());
        let on = |_e: StreamEvent| {};
        let req = ChatRequest {
            model: std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into()),
            system: None,
            messages: vec![Message::user("Read the file Cargo.toml using the read_file tool.")],
            tools: crate::tools::specs(),
        };
        let done = c.stream(&req, &on).await.unwrap();
        println!("calls={:?} stop={:?} usage={:?}", done.message.tool_calls, done.stop_reason, done.usage);
        assert_eq!(done.message.tool_calls.first().map(|c| c.name.as_str()), Some("read_file"));
        let args: serde_json::Value = serde_json::from_str(&done.message.tool_calls[0].arguments).unwrap();
        assert!(args["path"].as_str().unwrap().contains("Cargo.toml"));
    }

    /// TEST_IMAGE=/ruta.png cargo test image_to_ollama -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn image_to_ollama() {
        use crate::config::{ProviderConfig, ProviderKind};
        let path = std::env::var("TEST_IMAGE").expect("TEST_IMAGE");
        let stored = crate::images::store_file(std::path::Path::new(&path)).unwrap();
        for (kind, url) in [(ProviderKind::Ollama, "http://localhost:11434"), (ProviderKind::Openai, "http://localhost:11434/v1")] {
            let mut p: ProviderConfig = toml::from_str("name='o'\nkind='ollama'").unwrap();
            p.kind = kind;
            p.base_url = url.into();
            let c = Client::new(p);
            let mut m = Message::user("[Imagen #1] ¿Qué texto y qué figura de color hay en la imagen? Responde en una línea.");
            m.images = vec![stored.to_string_lossy().to_string()];
            let req = ChatRequest {
                model: std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into()),
                system: None,
                messages: vec![m],
                tools: vec![],
            };
            let on = |_e: StreamEvent| {};
            let done = c.stream(&req, &on).await.unwrap();
            println!("{url}: {}", done.message.content.trim());
            let t = done.message.content.to_lowercase();
            assert!(t.contains("42") && (t.contains("roj") || t.contains("red")), "{t}");
        }
        let _ = std::fs::remove_file(stored);
    }

    #[test]
    fn auth_store_is_private() {
        let dir = std::env::temp_dir().join(format!("synapsis-auth-{}", std::process::id()));
        // Only this test reads XDG_DATA_HOME's effect on the auth file.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        crate::config::Auth::set("prueba", Some("sk-123")).unwrap();
        let path = crate::config::Auth::path();
        assert!(path.starts_with(&dir));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let cfg_path = dir.join("config.toml");
        std::fs::write(&cfg_path, "[[providers]]\nname = \"prueba\"\nkind = \"openai\"\nbase_url = \"http://x/v1\"\n").unwrap();
        let cfg = Config::load(Some(cfg_path)).unwrap();
        let p = cfg.provider("prueba").unwrap();
        assert_eq!(p.resolved_key().as_deref(), Some("sk-123"));
        assert!(p.needs_key() && p.is_ready());
        crate::config::Auth::set("prueba", None).unwrap();
        assert!(crate::config::Auth::load().is_empty());
        unsafe { std::env::remove_var("XDG_DATA_HOME") };
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    #[ignore]
    async fn web_question_in_chat_mode() {
        use crate::agent::{AppEvent, RunCtx, RunEvent};
        let model = std::env::var("TEST_MODEL").unwrap_or("gemma4:e4b".into());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut msg = Message::user("¿Cuál es la versión estable más reciente de Rust según rust-lang.org? Responde en una frase con la fuente.");
        msg.web = true;
        let ctx = RunCtx {
            session: "w".into(), run: 1, client: client("ollama"), model, mode: Mode::Chat,
            system: None, messages: vec![msg], cwd: std::env::temp_dir(), max_steps: 8,
            perms: Default::default(), web: Some(Default::default()), explore: None, queue: Default::default(), tx,
        };
        tokio::spawn(crate::agent::run(ctx));
        let mut answer = String::new();
        let mut used = vec![];
        while let Some(AppEvent::Run { ev, .. }) = rx.recv().await {
            match ev {
                RunEvent::AssistantDone { message, .. } => {
                    for c in &message.tool_calls { println!("[tool] {} {}", c.name, c.arguments); used.push(c.name.clone()); }
                    if !message.content.is_empty() { answer = message.content.clone(); }
                }
                RunEvent::ToolResult(m) => println!("[result err={}] {} bytes", m.is_error, m.content.len()),
                RunEvent::Notice(t, _) => println!("[notice] {t}"),
                RunEvent::Finished => break,
                _ => {}
            }
        }
        println!("ANSWER: {answer}");
        assert!(used.iter().any(|n| n.starts_with("web_")));
        assert!(!answer.is_empty());
    }
}
