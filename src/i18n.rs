//! The saved preference and the language resolved for this launch are distinct.
use serde::{Deserialize, Serialize};
use std::{cell::Cell, thread};

include!(concat!(env!("OUT_DIR"), "/translations.rs"));

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Zh,
    En,
    #[default]
    #[serde(other)]
    System,
}

impl Language {
    pub const OPTIONS: [Self; 3] = [Self::System, Self::Zh, Self::En];

    fn from_locales(locales: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        for locale in locales {
            let base = locale
                .as_ref()
                .split(['-', '_', '.', '@'])
                .next()
                .unwrap_or_default();
            if base.eq_ignore_ascii_case("zh") {
                return Self::Zh;
            }
            if base.eq_ignore_ascii_case("en") {
                return Self::En;
            }
        }
        Self::En
    }

    pub fn activate(self) {
        CURRENT.set(match self {
            Self::System => Self::from_locales(sys_locale::get_locales()),
            fixed => fixed,
        });
    }
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::System) };
}

fn current() -> Language {
    if CURRENT.get() == Language::System {
        Language::System.activate();
    }
    CURRENT.get()
}

pub fn chinese() -> bool {
    current() == Language::Zh
}

pub fn code() -> &'static str {
    if chinese() { "zh" } else { "en" }
}

/// Translate only the display label. Keep the engine's original effort identifier in agent
/// settings and protocol requests.
pub fn effort_label(raw: &str) -> &str {
    match raw {
        "" | "default" => tr!("Default"),
        "off" => tr!("Off"),
        "none" => tr!("None"),
        "minimal" => tr!("Minimal"),
        "low" => tr!("Low"),
        "medium" => tr!("Medium"),
        "high" => tr!("High"),
        "xhigh" => tr!("Extra high"),
        "max" => tr!("Maximum"),
        "auto" => tr!("Auto"),
        "adaptive" => tr!("Adaptive"),
        _ => raw,
    }
}

// A running turn keeps the language it started with, even if the UI switches.
pub fn spawn<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> thread::JoinHandle<T> {
    let current = current();
    thread::spawn(move || {
        CURRENT.set(current);
        job()
    })
}

#[cfg(test)]
mod tests {
    use super::{Language::*, *};

    #[test]
    fn effort_labels_change_without_translating_unknown_engine_ids() {
        for (locale, expected) in [
            (
                Zh,
                ["默认", "关闭", "最低", "低", "中", "高", "极高", "最高"],
            ),
            (
                En,
                [
                    "Default",
                    "Off",
                    "Minimal",
                    "Low",
                    "Medium",
                    "High",
                    "Extra high",
                    "Maximum",
                ],
            ),
        ] {
            locale.activate();
            let raw = [
                "", "off", "minimal", "low", "medium", "high", "xhigh", "max",
            ];
            assert_eq!(raw.map(effort_label), expected);
            assert_eq!(effort_label("vendor/low"), "vendor/low");
        }
    }

    #[test]
    fn preferred_supported_language_and_fallback() {
        for tag in ["zh", "zh-Hans-CN", "zh-Hant-TW", "ZH_hk.UTF-8", "zh_CN@foo"] {
            assert_eq!(Language::from_locales([tag, "en-US"]), Zh);
        }
        assert_eq!(Language::from_locales(["en-GB", "zh-CN"]), En);
        assert_eq!(Language::from_locales(["de", "zh-TW", "en"]), Zh);
        assert_eq!(Language::from_locales(["zhx", "ja-JP"]), En);
        assert_eq!(Language::from_locales(std::iter::empty::<&str>()), En);
    }

    #[test]
    fn redaction_preserves_labels_and_masks_values_in_both_languages() {
        for (language, marker) in [(Zh, "[已隐藏]"), (En, "[redacted]")] {
            language.activate();
            assert_eq!(
                crate::engine::redact("api_key=VALUE sk-0123456789abcdef"),
                format!("api_key={marker} {marker}")
            );
        }
    }

    #[test]
    fn old_and_unknown_preferences_follow_the_system() {
        use crate::store::Profile;
        let mut old = serde_json::to_value(Profile::default()).unwrap();
        old.as_object_mut().unwrap().remove("language");
        assert_eq!(
            serde_json::from_value::<Profile>(old.clone())
                .unwrap()
                .language,
            System
        );
        old["language"] = "unknown".into();
        assert_eq!(
            serde_json::from_value::<Profile>(old).unwrap().language,
            System
        );
    }

    #[test]
    fn workers_inherit_the_language_of_their_turn() {
        En.activate();
        let worker = spawn(|| tr!("{} (copy)", "示例"));
        Zh.activate();
        assert_eq!(worker.join().unwrap(), "示例 (copy)");
        assert_eq!(tr!("{} (copy)", "Demo"), "Demo（副本）");
        assert_eq!(tr!("Message IDs: {:?}", [1, 2]), "消息编号 [1, 2]");
    }
}
