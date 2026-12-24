use serde::{Deserialize, Deserializer, Serialize};

pub fn none_if_empty(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// `<select>`の「すべて」用の空文字オプション(`value=""`)がそのままcrateクエリ文字列として
/// 送られても、`Option<i64>`等のクエリパラメータが空文字でパース失敗しないようにする。
/// `#[serde(default, deserialize_with = "empty_string_as_none")]` と組み合わせて使う。
pub fn empty_string_as_none<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: std::str::FromStr,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    match opt.as_deref() {
        None | Some("") => Ok(None),
        Some(s) => s.parse().map(Some).map_err(|_| {
            serde::de::Error::custom("invalid value for optional numeric query parameter")
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlavorKind {
    Dark,
    Cigar,
    Blonde,
    NonNicotine,
}

impl FlavorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            FlavorKind::Dark => "dark",
            FlavorKind::Cigar => "cigar",
            FlavorKind::Blonde => "blonde",
            FlavorKind::NonNicotine => "non_nicotine",
        }
    }

    pub fn label_ja(&self) -> &'static str {
        match self {
            FlavorKind::Dark => "ダーク",
            FlavorKind::Cigar => "シガー",
            FlavorKind::Blonde => "ブロンド",
            FlavorKind::NonNicotine => "ノンニコチン",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "dark" => Some(FlavorKind::Dark),
            "cigar" => Some(FlavorKind::Cigar),
            "blonde" => Some(FlavorKind::Blonde),
            "non_nicotine" => Some(FlavorKind::NonNicotine),
            _ => None,
        }
    }

    /// 画面に並べる順。どの画面でもこの順に揃える。
    pub fn all() -> [FlavorKind; 4] {
        [
            FlavorKind::Blonde,
            FlavorKind::Dark,
            FlavorKind::Cigar,
            FlavorKind::NonNicotine,
        ]
    }
}

/// 残量(%)に応じたバッテリー表示の色帯。
pub fn remaining_band(percent: f64) -> &'static str {
    if percent >= 50.0 {
        "high"
    } else if percent >= 20.0 {
        "mid"
    } else {
        "low"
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
    pub primary_kind: Option<String>,
    pub description: Option<String>,
}

impl Brand {
    /// `FlavorKind::all()`の順。種類が未設定のものは最後。
    pub fn kind_rank(&self) -> usize {
        let kinds = FlavorKind::all();
        kinds
            .iter()
            .position(|k| Some(k.as_str()) == self.primary_kind.as_deref())
            .unwrap_or(kinds.len())
    }

    pub fn primary_kind_label(&self) -> Option<&'static str> {
        self.primary_kind
            .as_deref()
            .and_then(FlavorKind::from_str_opt)
            .map(|k| k.label_ja())
    }
}
