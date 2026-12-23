use serde::{Deserialize, Serialize};

pub fn none_if_empty(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlavorKind {
    Dark,
    Cigar,
    Blonde,
}

impl FlavorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlavorKind::Dark => "dark",
            FlavorKind::Cigar => "cigar",
            FlavorKind::Blonde => "blonde",
        }
    }

    pub fn label_ja(&self) -> &'static str {
        match self {
            FlavorKind::Dark => "ダーク",
            FlavorKind::Cigar => "シガー",
            FlavorKind::Blonde => "ブロンド",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "dark" => Some(FlavorKind::Dark),
            "cigar" => Some(FlavorKind::Cigar),
            "blonde" => Some(FlavorKind::Blonde),
            _ => None,
        }
    }

    pub fn all() -> [FlavorKind; 3] {
        [FlavorKind::Dark, FlavorKind::Cigar, FlavorKind::Blonde]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemainingLevel {
    Low,
    Half,
    Full,
}

impl RemainingLevel {
    pub fn from_i64(v: i64) -> Self {
        match v {
            0 => RemainingLevel::Low,
            1 => RemainingLevel::Half,
            _ => RemainingLevel::Full,
        }
    }

    pub fn as_i64(&self) -> i64 {
        match self {
            RemainingLevel::Low => 0,
            RemainingLevel::Half => 1,
            RemainingLevel::Full => 2,
        }
    }

    pub fn label_ja(&self) -> &'static str {
        match self {
            RemainingLevel::Low => "残りわずか",
            RemainingLevel::Half => "半分程度",
            RemainingLevel::Full => "十分",
        }
    }

    pub fn all() -> [RemainingLevel; 3] {
        [
            RemainingLevel::Low,
            RemainingLevel::Half,
            RemainingLevel::Full,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TasteTag {
    Citrus,
    Fruit,
    Tropical,
    Perfume,
    Floral,
    Minty,
    Sweet,
}

impl TasteTag {
    pub fn as_str(&self) -> &'static str {
        match self {
            TasteTag::Citrus => "citrus",
            TasteTag::Fruit => "fruit",
            TasteTag::Tropical => "tropical",
            TasteTag::Perfume => "perfume",
            TasteTag::Floral => "floral",
            TasteTag::Minty => "minty",
            TasteTag::Sweet => "sweet",
        }
    }

    pub fn label_ja(&self) -> &'static str {
        match self {
            TasteTag::Citrus => "柑橘",
            TasteTag::Fruit => "果物",
            TasteTag::Tropical => "トロピカル",
            TasteTag::Perfume => "香水",
            TasteTag::Floral => "お花",
            TasteTag::Minty => "清涼感",
            TasteTag::Sweet => "お菓子",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "citrus" => Some(TasteTag::Citrus),
            "fruit" => Some(TasteTag::Fruit),
            "tropical" => Some(TasteTag::Tropical),
            "perfume" => Some(TasteTag::Perfume),
            "floral" => Some(TasteTag::Floral),
            "minty" => Some(TasteTag::Minty),
            "sweet" => Some(TasteTag::Sweet),
            _ => None,
        }
    }

    pub fn all() -> [TasteTag; 7] {
        [
            TasteTag::Citrus,
            TasteTag::Fruit,
            TasteTag::Tropical,
            TasteTag::Perfume,
            TasteTag::Floral,
            TasteTag::Minty,
            TasteTag::Sweet,
        ]
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Brand {
    pub id: i64,
    pub owner_user_id: i64,
    pub name: String,
    pub logo_image_path: Option<String>,
    pub region: Option<String>,
    pub reading: Option<String>,
}
