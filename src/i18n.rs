//! Multilingue. Les textes sources sont en francais ; `t("texte francais")` renvoie la traduction
//! dans la langue active. 6 langues : francais, anglais, espagnol, allemand, italien, portugais.
//! Toute langue non prevue retombe sur l'anglais.

use std::sync::RwLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Fr,
    En,
    Es,
    De,
    It,
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::Fr, Lang::En, Lang::Es, Lang::De, Lang::It, Lang::Pt];

    /// Code court stocke dans la configuration.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::Es => "es",
            Lang::De => "de",
            Lang::It => "it",
            Lang::Pt => "pt",
        }
    }

    /// Nom de la langue, ecrit dans cette langue.
    pub fn name(self) -> &'static str {
        match self {
            Lang::Fr => "Français",
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::De => "Deutsch",
            Lang::It => "Italiano",
            Lang::Pt => "Português",
        }
    }

    pub fn from_code(c: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code() == c)
    }

    /// Indice dans les tableaux de traduction (anglais = 0...).
    fn idx(self) -> Option<usize> {
        match self {
            Lang::Fr => None,
            Lang::En => Some(0),
            Lang::Es => Some(1),
            Lang::De => Some(2),
            Lang::It => Some(3),
            Lang::Pt => Some(4),
        }
    }
}

static ACTIVE: RwLock<Lang> = RwLock::new(Lang::Fr);

pub fn set(lang: Lang) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = lang;
}

pub fn active() -> Lang {
    *ACTIVE.read().unwrap_or_else(|e| e.into_inner())
}

/// Langue de Windows (ex. "fr-FR" -> Fr). Anglais par defaut.
pub fn system_lang() -> Lang {
    detect().and_then(|c| Lang::from_code(&c[..2.min(c.len())].to_lowercase())).unwrap_or(Lang::En)
}

#[cfg(windows)]
fn detect() -> Option<String> {
    extern "system" {
        fn GetUserDefaultLocaleName(lp: *mut u16, cch: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n > 1 {
        Some(String::from_utf16_lossy(&buf[..(n as usize - 1)]))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn detect() -> Option<String> {
    std::env::var("LANG").ok()
}

/// Traduit un texte source francais. Si absent de la table, renvoie le francais.
pub fn t(fr: &str) -> String {
    match active().idx() {
        None => fr.to_string(),
        Some(i) => tbl(fr).map(|row| row[i].to_string()).unwrap_or_else(|| fr.to_string()),
    }
}

/// Traduit puis remplace `{}` par la valeur (pour les textes avec une variable).
pub fn t1(fr: &str, arg: impl std::fmt::Display) -> String {
    t(fr).replacen("{}", &arg.to_string(), 1)
}

include!("i18n_table.rs");
