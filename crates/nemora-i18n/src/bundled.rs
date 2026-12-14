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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Options;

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
