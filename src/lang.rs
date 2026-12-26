//! Spanish or English. Each text is written next to its translation where it is
//! used: `t("Guardar", "Save")`, or `tr!("{n} chats", "{n} chats")` with data.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
        }
    }

    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim().to_lowercase().as_str() {
            "es" | "español" | "espanol" | "spanish" => Some(Lang::Es),
            "en" | "english" | "inglés" | "ingles" => Some(Lang::En),
            _ => None,
        }
    }

    /// The system's language: `LC_ALL`, `LC_MESSAGES` or `LANG` starting with
    /// `es` is Spanish, anything else English.
    pub fn detect() -> Lang {
        let var = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty() && v != "C" && v != "POSIX");
        match var {
            Some(v) if v.starts_with("es") => Lang::Es,
            Some(_) => Lang::En,
            // Nothing set (Windows): the installer chose; if not, Spanish as always.
            None => Lang::Es,
        }
    }
}

#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// One per test thread, so a test in English doesn't change the others.
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set(lang: Lang) {
    #[cfg(not(test))]
    CURRENT.store(lang == Lang::En, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.with(|c| c.set(lang == Lang::En));
}

pub fn en() -> bool {
    #[cfg(not(test))]
    return CURRENT.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    return CURRENT.with(|c| c.get());
}

/// The text in the current language.
pub fn t(es: &'static str, en: &'static str) -> &'static str {
    if self::en() { en } else { es }
}

/// `format!` in the current language: `tr!("Hola {name}", "Hello {name}")`.
#[macro_export]
macro_rules! tr {
    ($es:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::lang::en() { format!($en $(, $arg)*) } else { format!($es $(, $arg)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        assert_eq!(Lang::parse(" EN "), Some(Lang::En));
        assert_eq!(Lang::parse("español"), Some(Lang::Es));
        assert_eq!(Lang::parse("fr"), None);
        // Tests start in Spanish, and a change stays in its own test.
        assert!(!en());
        set(Lang::En);
        assert_eq!(t("Hola", "Hello"), "Hello");
        let n = 3;
        assert_eq!(crate::tr!("{n} chats en español", "{n} chats in English"), "3 chats in English");
        std::thread::spawn(|| assert!(!en(), "another thread keeps Spanish")).join().unwrap();
        set(Lang::Es);
        assert_eq!(t("Hola", "Hello"), "Hola");
    }

    #[test]
    fn config_in_both_languages() {
        // Only the comments change.
        let es: toml::Value = toml::from_str(crate::config::DEFAULT_CONFIG).unwrap();
        let en: toml::Value = toml::from_str(crate::config::DEFAULT_CONFIG_EN).unwrap();
        assert_eq!(es, en);
        assert!(crate::config::DEFAULT_CONFIG_EN.starts_with("# synapsis configuration"));
        assert!(!crate::config::DEFAULT_CONFIG_EN.contains(['á', 'é', 'í', 'ó', 'ú', 'ñ']));
    }
}
