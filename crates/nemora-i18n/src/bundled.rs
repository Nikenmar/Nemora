//! The view's strings, built into the binary: `assets/locales/<language>/<language>.json` of the
//! renderer, the same files i18next loads.

use crate::catalog::Catalog;

macro_rules! locales {
    ($($code:literal),* $(,)?) => {
        /// The languages the view ships, with their strings.
        pub const LOCALES: &[(&str, &str)] = &[$(
            ($code, include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/desktop/src/renderer/src/assets/locales/", $code, "/", $code, ".json"
            ))),
        )*];
    };
}

locales!["en", "ru", "uk", "de", "es", "pt", "it", "fr", "ja", "zh-CN", "ko", "ar", "hi"];

impl Catalog {
    /// The catalogue of `language` with English under it, as the view's i18n.ts sets i18next up.
    /// A language the view does not ship gets English alone.
    pub fn bundled(language: &str) -> Catalog {
        let mut catalog = Catalog::new(language);
        for (code, json) in LOCALES {
            if *code == "en" || *code == language {
                catalog.add_bundle(code, json).expect("the view's locale files are valid JSON");
            }
        }
        catalog
    }
}

/// The language to show (`other/appLanguage.ts`). A saved one the view ships is used as it is;
/// anything else (`system`, nothing saved, or a language no longer offered) follows the languages of
/// the system, in their order, and English is the last resort.
pub fn pick_language(saved: Option<&str>, system: &[String]) -> &'static str {
    fn base(code: &str) -> String {
        code.split('-').next().unwrap_or_default().to_lowercase()
    }
    let shipped = |is_it: &dyn Fn(&str) -> bool| LOCALES.iter().map(|(code, _)| *code).find(|code| is_it(code));
    let from_system = || {
        system.iter().find_map(|wanted| {
            shipped(&|code| code.to_lowercase() == wanted.to_lowercase())
                .or_else(|| shipped(&|code| base(code) == base(wanted)))
        })
    };
    saved.and_then(|saved| shipped(&|code| code == saved)).or_else(from_system).unwrap_or("en")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Options;

    /// The cases of the view's `appLanguage.test.ts`.
    #[test]
    fn the_language_is_the_saved_one_or_the_systems() {
        let pick = |saved, system: &[&str]| {
            pick_language(saved, &system.iter().map(|code| (*code).to_owned()).collect::<Vec<_>>())
        };
        assert_eq!(pick(Some("pt"), &["ru-RU"]), "pt");
        assert_eq!(pick(Some("system"), &["ru-RU", "en-US"]), "ru");
        assert_eq!(pick(None, &["ru-RU"]), "ru");
        assert_eq!(pick(Some("tr"), &["ru-RU"]), "ru");
        assert_eq!(pick(Some("system"), &["pt-PT"]), "pt");
        assert_eq!(pick(Some("system"), &["zh-TW"]), "zh-CN");
        assert_eq!(pick(Some("system"), &["zh-Hans-CN"]), "zh-CN");
        assert_eq!(pick(Some("system"), &["tr-TR", "ru-RU", "en-US"]), "ru");
        assert_eq!(pick(Some("system"), &["tr-TR"]), "en");
        assert_eq!(pick(Some("system"), &[]), "en");
    }

    #[test]
    fn every_locale_loads() {
        for (code, _) in LOCALES {
            let catalog = Catalog::bundled(code);
            assert!(catalog.exists("common.cancel"), "{code}");
        }
        assert_eq!(
            Catalog::bundled("xx").t("common.cancel", &Options::new()),
            Catalog::bundled("en").t("common.cancel", &Options::new())
        );
    }
}
