use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Tr,
    En,
}

impl Language {
    pub fn text<'a>(self, tr: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Tr => tr,
            Self::En => en,
        }
    }

    pub fn tracks(self, count: usize) -> String {
        let noun = match (self, count) {
            (Self::Tr, _) => "parça",
            (Self::En, 1) => "track",
            (Self::En, _) => "tracks",
        };
        format!("{count} {noun}")
    }
}
