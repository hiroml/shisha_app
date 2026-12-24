use crate::models::FlavorKind;

/// ブランド一覧に表示する有名ブランド。クリックするとこの内容でブランドを登録する。
/// 概要は販売店・公式サイト等の公開情報を要約したもの（出典は docs/brand-templates.md）。
pub struct BrandTemplate {
    pub slug: &'static str,
    pub name: &'static str,
    pub reading: &'static str,
    pub region: &'static str,
    pub kind: FlavorKind,
    pub description: &'static str,
}

const LOGO_DIR: &str = "static/images/brand-logos";

impl BrandTemplate {
    /// ロゴが無いときに代わりに表示する頭文字。
    pub fn initial(&self) -> String {
        self.name.chars().take(1).collect::<String>().to_uppercase()
    }

    /// `static/images/brand-logos/<slug>.<拡張子>` に置かれたロゴのファイル名。無ければNone。
    pub fn logo_file_name(&self) -> Option<String> {
        ["png", "jpg", "webp"]
            .iter()
            .map(|ext| format!("{}.{ext}", self.slug))
            .find(|name| std::path::Path::new(LOGO_DIR).join(name).is_file())
    }

    /// 同梱ロゴをアップロード領域へコピーし、`logo_image_path`に保存する相対パスを返す。
    pub fn copy_logo(&self, upload_dir: &str) -> Option<String> {
        let file_name = self.logo_file_name()?;
        let ext = file_name.rsplit('.').next()?;
        let relative = format!("brands/{}.{ext}", uuid::Uuid::new_v4());
        let dest = std::path::Path::new(upload_dir).join(&relative);
        std::fs::create_dir_all(dest.parent()?).ok()?;
        std::fs::copy(std::path::Path::new(LOGO_DIR).join(&file_name), dest).ok()?;
        Some(relative)
    }
}

pub fn find(slug: &str) -> Option<&'static BrandTemplate> {
    BRAND_TEMPLATES.iter().find(|t| t.slug == slug)
}

pub const BRAND_TEMPLATES: [BrandTemplate; 27] = [
    BrandTemplate {
        slug: "korodo",
        name: "korodo",
        reading: "コロド",
        region: "トルコ",
        kind: FlavorKind::NonNicotine,
        description: "茶葉をベースにした、タバコ葉・ニコチン不使用のブランド。フレーバーは約30種類。",
    },
    BrandTemplate {
        slug: "chabacco",
        name: "Chabacco",
        reading: "チャバッコ",
        region: "ロシア",
        kind: FlavorKind::NonNicotine,
        description: "中国茶をベースにしたタバコ葉不使用のブランド。ノンニコチンのMediumと、ニコチンを添加したStrongがあるため、パッケージの表記を確認してください。",
    },
    BrandTemplate {
        slug: "starline",
        name: "starline",
        reading: "スターライン",
        region: "ロシア",
        kind: FlavorKind::NonNicotine,
        description: "Daily Hookahを前身とする、DARKSIDE系列のライトなブランド。販売店ではバージニア葉を使ったタバコ製品として紹介されているため、ニコチンの有無はパッケージの表記を確認してください。",
    },
    BrandTemplate {
        slug: "tombacco",
        name: "tombacco",
        reading: "トンバッコ",
        region: "インドネシア",
        kind: FlavorKind::NonNicotine,
        description: "茶葉ベースでノンニコチンのHerbalラインを持つブランド。ほかにタバコ葉を使うWhiteline（ブロンド）とBlackline（ダーク）がある。",
    },
    BrandTemplate {
        slug: "al-fakher",
        name: "Al Fakher",
        reading: "アルファーヘル",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "1999年創業、世界100か国以上で販売される定番ブランド。ダブルアップルやグレープミントなど、伝統的なフレーバーが豊富。",
    },
    BrandTemplate {
        slug: "mazaya",
        name: "Mazaya",
        reading: "マザヤ",
        region: "ヨルダン",
        kind: FlavorKind::Blonde,
        description: "2010年に登場したヨルダンのブランド。レモンミントなど、フルーツとミント系のフレーバーを展開する。",
    },
    BrandTemplate {
        slug: "al-waha",
        name: "Al Waha",
        reading: "アルワハ",
        region: "中東",
        kind: FlavorKind::Blonde,
        description: "中東の老舗ブランド。創業地と創業年は、ヨルダン（1993年）とエジプト（1972年）で資料が分かれている。",
    },
    BrandTemplate {
        slug: "afzal",
        name: "Afzal",
        reading: "アフザル",
        region: "インド",
        kind: FlavorKind::Blonde,
        description: "インドのブランド。パンラスやボンベイナイトなど、スパイスやパン（キンマ）系の個性的なフレーバーで知られる。",
    },
    BrandTemplate {
        slug: "starbuzz",
        name: "Starbuzz",
        reading: "スターバズ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "2005年にカリフォルニアで創業。ブルーミストが代表作で、BoldやVintageなど複数のラインを持つ。",
    },
    BrandTemplate {
        slug: "fumari",
        name: "Fumari",
        reading: "フマリ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "1997年にサンディエゴで創業。ホワイトグミベアなど、ジューシーで甘めのフレーバーが人気。",
    },
    BrandTemplate {
        slug: "social-smoke",
        name: "Social Smoke",
        reading: "ソーシャルスモーク",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "2003年にテキサス州アーリントンで創業。2010年に自社製フレーバーを発売した。",
    },
    BrandTemplate {
        slug: "dozaj",
        name: "dozaj",
        reading: "ドザジ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "トルコのブランド。ClassicsやSpecialsなど、バージニア葉をベースにしたラインを展開する。",
    },
    BrandTemplate {
        slug: "debaj",
        name: "debaj",
        reading: "デバジ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのブランド。グレープやミントなど中東の定番から、モダンなフレーバーまで幅広く展開する。",
    },
    BrandTemplate {
        slug: "oduman",
        name: "oduman",
        reading: "オドゥマン",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "トルコのブランド。手吹きガラスのシーシャボトルでも知られる。",
    },
    BrandTemplate {
        slug: "golden-layalina",
        name: "Golden Layalina",
        reading: "ゴールデンラヤリナ",
        region: "中東",
        kind: FlavorKind::Blonde,
        description: "2003年からシーシャ用フレーバーを製造するLayalinaのライン。バージニア葉をベースにしている。",
    },
    BrandTemplate {
        slug: "khaleej",
        name: "khaleej",
        reading: "カリージ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのブランド。ダブルアップル、グレープ、ガムミントなど、中東の定番フレーバーが中心。",
    },
    BrandTemplate {
        slug: "royal-smokin",
        name: "royal smokin",
        reading: "ロイヤルスモーキン",
        region: "インド",
        kind: FlavorKind::Blonde,
        description: "インドのブランド。バージニア葉を使用し、キウイブラストやスプリングウォーターなど30種類以上を展開する。",
    },
    BrandTemplate {
        slug: "alfakhama",
        name: "alfakhama",
        reading: "アルファカマ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのブランド（英字表記はAl Fakhamah）。煙の量と熱への強さが特徴とされ、20か国以上で販売されている。",
    },
    BrandTemplate {
        slug: "lirra",
        name: "LIRRA",
        reading: "リラ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "2020年に登場したトルコのブランド。ゴールデンバージニア葉を使った軽めの吸い心地で、フレーバー数が多い。",
    },
    BrandTemplate {
        slug: "maraki",
        name: "MARAKI",
        reading: "マラキ",
        region: "",
        kind: FlavorKind::Blonde,
        description: "",
    },
    BrandTemplate {
        slug: "darkside",
        name: "DARKSIDE",
        reading: "ダークサイド",
        region: "ロシア",
        kind: FlavorKind::Dark,
        description: "ロシアを代表するダークリーフブランド。中程度の強さのCoreと、より強いBaseが中心。熱に強く、濃厚な味わい。",
    },
    BrandTemplate {
        slug: "dozaj-black",
        name: "DOZAJ BLACK",
        reading: "ドザジブラック",
        region: "トルコ",
        kind: FlavorKind::Dark,
        description: "dozajのダークリーフライン。バーレー葉を使用し、強い清涼感のSUBZEROなどがある。",
    },
    BrandTemplate {
        slug: "kismet",
        name: "KISMET",
        reading: "キスメット",
        region: "ドイツ",
        kind: FlavorKind::Dark,
        description: "ダークタバコを使ったNoirラインを展開。ブラックハニーやブラックグレープなど、濃厚なフレーバーが揃う。",
    },
    BrandTemplate {
        slug: "mezza",
        name: "MEZZA",
        reading: "メッザ",
        region: "インドネシア",
        kind: FlavorKind::Dark,
        description: "インドネシアのブランド。バーレー葉をベースに、キュウリ風味やトロピカル系など個性的なフレーバーを展開する。",
    },
    BrandTemplate {
        slug: "deus",
        name: "DEUS",
        reading: "デウス",
        region: "ロシア",
        kind: FlavorKind::Dark,
        description: "ロシアのブランド。コーラ、メロン、パインなど単体の味から、ベリー系のブレンドまで幅広い。",
    },
    BrandTemplate {
        slug: "kraken",
        name: "KRAKEN",
        reading: "クラーケン",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        description: "シガーリーフ系のブランド。葉の強さで分かれたMedium SecoやStrong Ligeroなどのラインがある。",
    },
    BrandTemplate {
        slug: "bonche",
        name: "Bonche",
        reading: "ボンチェ",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        description: "シガーリーフを使ったブランド。土や木を思わせる重厚な味わいで、コーヒー、ラム、コニャックなどのフレーバーがある。",
    },
];
