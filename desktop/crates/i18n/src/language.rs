use unic_langid::{LanguageIdentifier, langid};

pub const AUTO: &str = "auto";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Language {
    English,
    German,
    Spanish,
    Japanese,
    Russian,
    Polish,
    ChineseSimplified,
    Korean,
}

impl Language {
    pub const ALL: [Self; 8] = [
        Self::English,
        Self::German,
        Self::Spanish,
        Self::Japanese,
        Self::Russian,
        Self::Polish,
        Self::ChineseSimplified,
        Self::Korean,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::German => "de",
            Self::Spanish => "es",
            Self::Japanese => "ja",
            Self::Russian => "ru",
            Self::Polish => "pl",
            Self::ChineseSimplified => "zh-CN",
            Self::Korean => "ko",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::Japanese => "日本語",
            Self::Russian => "Русский",
            Self::Polish => "Polski",
            Self::ChineseSimplified => "简体中文",
            Self::Korean => "한국어",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.id() == id)
    }

    pub fn detect() -> Self {
        let Some(locale) = sys_locale::get_locale() else {
            return Self::English;
        };
        let primary = base(&locale);

        Self::ALL
            .into_iter()
            .find(|language| base(language.id()) == primary)
            .unwrap_or(Self::English)
    }

    pub(crate) fn tag(self) -> LanguageIdentifier {
        match self {
            Self::English => langid!("en-US"),
            Self::German => langid!("de"),
            Self::Spanish => langid!("es"),
            Self::Japanese => langid!("ja"),
            Self::Russian => langid!("ru"),
            Self::Polish => langid!("pl"),
            Self::ChineseSimplified => langid!("zh-CN"),
            Self::Korean => langid!("ko"),
        }
    }

    pub(crate) fn source(self) -> &'static str {
        match self {
            Self::English => include_str!("../../../assets/i18n/en-US/main.ftl"),
            Self::German => include_str!("../../../assets/i18n/de/main.ftl"),
            Self::Spanish => include_str!("../../../assets/i18n/es/main.ftl"),
            Self::Japanese => include_str!("../../../assets/i18n/ja/main.ftl"),
            Self::Russian => include_str!("../../../assets/i18n/ru/main.ftl"),
            Self::Polish => include_str!("../../../assets/i18n/pl/main.ftl"),
            Self::ChineseSimplified => include_str!("../../../assets/i18n/zh-CN/main.ftl"),
            Self::Korean => include_str!("../../../assets/i18n/ko/main.ftl"),
        }
    }
}

pub fn resolve(id: &str) -> Language {
    Language::from_id(id).unwrap_or_else(Language::detect)
}

fn base(tag: &str) -> String {
    tag.split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}
