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

/// 大文字小文字・空白・記号の違いを無視して比べるための形にする。
fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || *c == 'ー')
        .flat_map(char::to_lowercase)
        .collect()
}

/// ブランド名（またはよみがな）が一致する有名ブランドを探す。以前の誤った綴りでも見つける。
fn find_by_name(name: &str) -> Option<&'static BrandTemplate> {
    let name = match normalize(name).as_str() {
        "alfakhama" => "alfakhamah".to_string(),
        "maraki" => "malaki".to_string(),
        other => other.to_string(),
    };
    BRAND_TEMPLATES
        .iter()
        .find(|t| normalize(t.name) == name || normalize(t.reading) == name)
}

/// ロゴのない登録済みブランドに、同梱ロゴを補う。ロゴは登録時にコピーするため、
/// 登録より後に追加したロゴはこれを通さないと表示されない。
pub async fn fill_missing_logos(db: &sqlx::SqlitePool, upload_dir: &str) {
    let brands = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, name FROM brands WHERE logo_image_path IS NULL AND logo_removed = 0",
    )
    .fetch_all(db)
    .await
    .unwrap_or_default();
    for (id, name) in brands {
        let Some(path) = find_by_name(&name).and_then(|t| t.copy_logo(upload_dir)) else {
            continue;
        };
        if let Err(e) = sqlx::query("UPDATE brands SET logo_image_path = ? WHERE id = ?")
            .bind(path)
            .bind(id)
            .execute(db)
            .await
        {
            tracing::warn!("failed to fill brand logo: {e}");
        }
    }
}

pub const BRAND_TEMPLATES: [BrandTemplate; 31] = [
    BrandTemplate {
        slug: "korodo",
        name: "korodo",
        reading: "コロド",
        region: "トルコ",
        kind: FlavorKind::NonNicotine,
        description: "茶葉とハイビスカスをベースにした、タバコ葉不使用のハーバルシーシャ。茶葉系の製品にはニコチンを添加したものもあるが、korodoは全フレーバーがニコチンフリーと公式に案内されている。赤りんごと青りんごにアニスを合わせたダブルアップルなど、フレーバーは約30種類。タバコの重さがなく、ニコチンを避けたい日や軽く楽しみたいときに選びやすい。",
    },
    BrandTemplate {
        slug: "chabacco",
        name: "Chabacco",
        reading: "チャバッコ",
        region: "ロシア",
        kind: FlavorKind::NonNicotine,
        description: "ロシアのブランドで、中国茶をベースにしたタバコ葉不使用のシーシャ。茶葉を使うため、タバコ特有のクセが少なく、フレーバーの味が出やすい。ニコチンを含まないMediumと、ニコチンを添加したStrongがあるので、購入時や登録時はパッケージの表記を確認してください。ミックスのベースや味付けにも使いやすい。",
    },
    BrandTemplate {
        slug: "starline",
        name: "starline",
        reading: "スターライン",
        region: "ロシア",
        kind: FlavorKind::NonNicotine,
        description: "DARKSIDE系列の、ライトな吸い心地を狙ったロシアのブランドで、Daily Hookahを前身とする。DARKSIDE本体よりかなり軽く、はっきりした味を気軽に楽しめる。販売店ではバージニア葉を使ったタバコ製品として紹介されているため、ニコチンの有無はパッケージの表記を確認してください。",
    },
    BrandTemplate {
        slug: "tombacco",
        name: "tombacco",
        reading: "トンバッコ",
        region: "インドネシア",
        kind: FlavorKind::NonNicotine,
        description: "インドネシアのブランド。茶葉をベースにしたノンニコチンのHerbalラインのほか、タバコ葉を使うWhiteline（ブロンド）とBlackline（ダーク）があり、同じブランドの中で強さを選べる。ラインによってニコチンの有無と重さが大きく変わるので、登録するときはパッケージのライン名を確認し、フレーバーの種類を合わせてください。",
    },
    BrandTemplate {
        slug: "al-fakher",
        name: "Al Fakher",
        reading: "アルファーヘル",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "1999年創業、UAEに拠点を置く世界最大級のシーシャブランド。100か国以上で販売され、フレーバーは100種類を超える。ダブルアップル、グレープミント、ミントなど中東の伝統的な味が充実していて、クセが少なく煙も出しやすい。単体でもミックスのベースでも使いやすく、初めての1つにも向いた定番。",
    },
    BrandTemplate {
        slug: "mazaya",
        name: "Mazaya",
        reading: "マザヤ",
        region: "ヨルダン",
        kind: FlavorKind::Blonde,
        description: "ヨルダンのAlzawrae社が2010年に立ち上げたブランド。フランス産の葉と自社製のハニーシロップを使い、葉のクセやニコチンは控えめで、フレーバーが前に出る。50種類以上の中でも、ダブルアップルは複数の種類を揃え、レモンミントやガムミント、グレープミントなどのミント系も人気。中東のラウンジらしい味を楽しめる。",
    },
    BrandTemplate {
        slug: "al-waha",
        name: "Al Waha",
        reading: "アルワハ",
        region: "中東",
        kind: FlavorKind::Blonde,
        description: "「オアシス」を意味する名前を持つ、中東の老舗ブランド。販売店ではヨルダン製と紹介され、フランス産の葉に糖蜜やはちみつを合わせている。ダブルアップル、グレープミント、スイカ、ピーチなどの定番のほか、トロピカル系のブレンドも展開する。吸い心地は軽めで、手頃な価格からミックス用としてもよく使われる。",
    },
    BrandTemplate {
        slug: "afzal",
        name: "Afzal",
        reading: "アフザル",
        region: "インド",
        kind: FlavorKind::Blonde,
        description: "老舗タバコ企業のSopariwala Exports系列が手がける、インドのブランド。インド産のタバコ葉に糖蜜と香料を合わせている。看板フレーバーは、キンマの葉とスパイスを使った「パンラス」。ボンベイパンマサラなど、ほかの国のブランドにはないインドらしい香りが揃う。少量を混ぜて、ミックスのアクセントに使うのも面白い。",
    },
    BrandTemplate {
        slug: "starbuzz",
        name: "Starbuzz",
        reading: "スターバズ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "2005年にカリフォルニアで創業した、アメリカを代表するブランドの一つ。はっきりした甘さと強い香りが特徴で、ブルーベリー系に清涼感を合わせたブルーミストが代表作。定番ラインのほかに、味の濃いBoldや、熟成感のあるVintageなど複数のラインがある。香りが強いので、ミックスでは少なめから試すと調整しやすい。",
    },
    BrandTemplate {
        slug: "fumari",
        name: "Fumari",
        reading: "フマリ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "1997年にサンディエゴで創業したアメリカのブランド。バージニア葉を使い、しっとりとしてジューシーな質感と、わかりやすい甘さが特徴。果汁感のあるホワイトグミベアやアンブロシアが人気で、スパイスチャイやミントチョコレートチルなどデザート系も揃う。軽めで煙も出しやすく、甘いフレーバーが好きな人に向いている。",
    },
    BrandTemplate {
        slug: "azure",
        name: "Azure",
        reading: "アジュール",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "アメリカの南カリフォルニアで少量ずつ製造しているブランド。ブロンドリーフで軽めのGold Lineと、ダークリーフで吸いごたえの強いBlack Lineがあり、同じ味を両方のラインで出しているものも多い。レモンマフィンなどの焼き菓子系や、バミューダミントのような強いミント系が知られている。Black Lineを登録するときは、フレーバーの種類をダークに変えてください。",
    },
    BrandTemplate {
        slug: "bang-bang",
        name: "Bang Bang",
        reading: "バンバン",
        region: "ヨルダン",
        kind: FlavorKind::Blonde,
        description: "ヨルダンのブランドで、強さは中くらいから軽め。ブルーベリーとミントのBlue Blinkや、いちごとラズベリーのBerry Shakeのほか、カクテル、コーヒー、お菓子を思わせる味まで、フレーバーの種類が幅広い。海外のレビューサイトでは製造終了と案内されているため、手に入るのは在庫品が中心とみられる。購入するときは状態や製造時期も確認してください。",
    },
    BrandTemplate {
        slug: "jibiar",
        name: "Jibiar",
        reading: "ジビアル",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "トルコのアンタルヤで作られているブランドで、ロゴではJiBiARと表記される。軽めのバージニア葉がベースで、葉のクセより香りが前に出る。メロンとバニラに清涼感を合わせたDejavuや、多くの果物を重ねたMaster Mixなど、1つで完成したミックス系の味が多い。香辛料の効いたPan Raasやダブルアップルのような伝統的な味も揃う。",
    },
    BrandTemplate {
        slug: "social-smoke",
        name: "Social Smoke",
        reading: "ソーシャルスモーク",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        description: "2003年にテキサス州アーリントンで創業した、家族経営のアメリカのブランド。当初は他社製品の販売が中心だったが、約5年の開発を経て2010年に自社製のシーシャを発売した。フレーバーはすべて一から自社で開発し、着色料は使っていない。2012年からはヨーロッパにも展開し、2016年にはドイツに現地法人を設立している。",
    },
    BrandTemplate {
        slug: "dozaj",
        name: "dozaj",
        reading: "ドザジ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "トルコのブランド。バージニア葉をベースにしたClassicsやSpecialsなどのラインがあり、フルーツやミントの定番から個性的なブレンドまで展開する。葉の風味としっかりした吸いごたえを持つダークリーフのDOZAJ BLACKも、このブランドのライン。種類によって強さが大きく違うため、登録するときはライン名を確認してください。",
    },
    BrandTemplate {
        slug: "debaj",
        name: "debaj",
        reading: "デバジ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのシーシャブランド。伝統的な味わいと新しい製法の両立を掲げ、バランスのよい味と長く続く香りを特徴としている。グレープやミントなどの中東の定番から、モダンなブレンドまで幅広く展開する。軽めのブロンドリーフなので、ダークリーフの強さが苦手な人でも試しやすく、日常使いにも向いている。",
    },
    BrandTemplate {
        slug: "oduman",
        name: "oduman",
        reading: "オドゥマン",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "2014年にイスタンブールで生まれたトルコのブランド。運営会社は1979年から続く製造業の会社で、手吹きガラスとステンレスを組み合わせたシーシャボトルで世界的に知られる。携帯しやすい小型のMicroやN2など、器具のラインが豊富。シーシャ用のフレーバーも展開していて、同じブランドの器具と合わせて楽しめる。",
    },
    BrandTemplate {
        slug: "golden-layalina",
        name: "Golden Layalina",
        reading: "ゴールデンラヤリナ",
        region: "中東",
        kind: FlavorKind::Blonde,
        description: "2003年からシーシャ用フレーバーを製造するLayalinaのライン。ブランド名はアラビア語で「私たちの夜」を意味する。バージニア葉に糖蜜を合わせた軽めの吸い心地で、Golden Layalinaにはチェリーアマレットなど、香りの豊かなブレンドがある。通常ラインにはダブルアップルやグレープミント、ピーチなどの定番が揃う。",
    },
    BrandTemplate {
        slug: "khaleej",
        name: "khaleej",
        reading: "カリージ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのブランドで、名前はアラビア語で「湾岸」を意味する。シーシャ好きが作るブランドとして、量産の効率よりも本格的な味と品質を重視すると公式に案内している。ダブルアップル、グレープ、ガムミントなど、中東で親しまれてきた定番フレーバーが中心。伝統的な味を落ち着いて楽しみたいときに向いている。",
    },
    BrandTemplate {
        slug: "royal-smokin",
        name: "royal smokin",
        reading: "ロイヤルスモーキン",
        region: "インド",
        kind: FlavorKind::Blonde,
        description: "インドのブランド。バージニア葉を使った軽めのブロンドタイプで、キウイブラストやスプリングウォーターなど30種類以上のフレーバーを展開する。フルーツ系と清涼感のある味が揃っていて、単体でもミックスでも使いやすい。インドのブランドの中では、スパイスを前面に出すAfzalとは方向性の違う味を楽しめる。",
    },
    BrandTemplate {
        slug: "alfakhamah",
        name: "Al Fakhamah",
        reading: "アルファハマ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        description: "UAEのブランド。名前はアラビア語で「豪華さ」「壮麗さ」を意味する。煙の量が多く、熱に強いことが特徴とされ、20か国以上で販売されている。中東の定番から、Fire Bluzeのような清涼感やベリーを思わせるモダンな名前のブレンドまで展開している。名前の似たAl Fakherとは別の会社の製品なので、登録するときは間違えないよう注意。",
    },
    BrandTemplate {
        slug: "lirra",
        name: "LIRRA",
        reading: "リラ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        description: "2020年に登場したトルコのブランド。ゴールデンバージニア葉を使った、なめらかで軽い吸い心地が特徴。フレーバーは150種類以上と豊富で、30か国以上で販売されている。フルーツ、デザート、清涼感のある味まで選択肢が広く、単体でもミックスでも使いやすい。新しいブランドながら、生産規模を大きく伸ばしている。",
    },
    BrandTemplate {
        slug: "malaki",
        name: "MALAKI",
        reading: "マラキ",
        region: "中東",
        kind: FlavorKind::Blonde,
        description: "中東の伝統的なシーシャを、現代風にアレンジした比較的新しいブランド。販売店ではレバノンのブランドと紹介されているが、UAE風とする店もあり、製造国ははっきりしない。バージニア葉を使ったブロンドタイプで、ミント、レモンミント、グレープミント、パッションフルーツ、ザクロなどのフレーバーが人気。",
    },
    BrandTemplate {
        slug: "darkside",
        name: "DARKSIDE",
        reading: "ダークサイド",
        region: "ロシア",
        kind: FlavorKind::Dark,
        description: "2010年代半ばにロシアで生まれ、ダークリーフを世界に広めた代表的なブランド。葉を洗わずに使うため、ニコチンと葉の風味がしっかり残り、熱にも強い。基準となるCoreは、ブロンドに慣れた人にはかなり強く感じられる。清涼感のSupernova、松を思わせるNeedls、バナナのBananapapaなど、ミックスで役割のはっきりした味が揃う。",
    },
    BrandTemplate {
        slug: "tombacco-black-line",
        name: "tombacco Black Line",
        reading: "トンバッコブラックライン",
        region: "インドネシア",
        kind: FlavorKind::Dark,
        description: "インドネシアのtombaccoが展開する、強い吸いごたえを求める人向けのダークリーフのライン。フレーバーは、桃とアールグレイに清涼感を加えたピーチアイスティー、ライムと桃のスパイシーライム、柑橘とクローブのコーラキャンディ、シナモンの香るモロッカンティーなど、お茶やスパイスを生かしたものが多い。軽めのWhitelineより強いので、少なめの量から試すのがおすすめ。",
    },
    BrandTemplate {
        slug: "dozaj-black",
        name: "DOZAJ BLACK",
        reading: "ドザジブラック",
        region: "トルコ",
        kind: FlavorKind::Dark,
        description: "トルコのDozajが展開するダークリーフのライン。バーレー葉を使い、葉巻を思わせる濃い葉の風味と、熱に強い安定した吸い心地が特徴。強い清涼感のSUBZEROなど、輪郭のはっきりしたフレーバーが揃う。軽いブロンドに比べてニコチンも葉の存在感も強いので、初心者よりも、強めの一服を求める人に向いている。",
    },
    BrandTemplate {
        slug: "kismet",
        name: "KISMET",
        reading: "キスメット",
        region: "ドイツ",
        kind: FlavorKind::Dark,
        description: "2015年にフランクフルトの見本市で、4種類の限定品として登場したドイツのブランド。主力のKismet Noirは、バーレーやオリエントなど4種の葉にはちみつを合わせ、スパイシーで奥行きのある味に仕上げている。ブラックハニーやブラックグレープのほか、お香、紅茶、白檀のような香りもある。強さはダークリーフの中では中〜強程度。",
    },
    BrandTemplate {
        slug: "mezza",
        name: "MEZZA",
        reading: "メッザ",
        region: "インドネシア",
        kind: FlavorKind::Dark,
        description: "インドネシアのブランド。強さがあり、香りをよく吸う上質なバーレー葉をベースにしている。葉の持つしっかりしたコクと、高い温度でも崩れにくい安定した吸い心地を特徴として掲げる。キュウリ風味やトロピカル系など、個性的なフレーバーも展開する。ダークリーフの強さと、はっきりした香りを両方楽しみたいときに向いている。",
    },
    BrandTemplate {
        slug: "deus",
        name: "DEUS",
        reading: "デウス",
        region: "ロシア",
        kind: FlavorKind::Dark,
        description: "ロシアのダークリーフ系ブランド。コーラ、メロン、パインのような単体の味から、ベリー系のブレンドまで幅広いフレーバーを展開する。日本でも小売価格の認可を受けた銘柄がある。味の役割がわかりやすい単体フレーバーが多いので、ミックスの材料にも使いやすい。ブロンドより強く感じやすいため、最初は少なめがおすすめ。",
    },
    BrandTemplate {
        slug: "kraken",
        name: "KRAKEN",
        reading: "クラーケン",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        description: "シガーリーフを使ったブランド。ロシア、アメリカ、キューバの専門家が開発に関わったと紹介されている。葉の部位で強さが分かれ、Medium Secoはナッツやドライフルーツを思わせる中程度の味、Strong Ligeroは濃く重い吸いごたえが特徴。クッキー、アールグレイ、クレームブリュレのほか、チェダーチーズなど珍しい味もある。",
    },
    BrandTemplate {
        slug: "bonche",
        name: "Bonche",
        reading: "ボンチェ",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        description: "シガーリーフを使ったロシアのブランド。名前は、葉巻の外側の葉を巻く前の「芯」を指す言葉に由来する。甘さや清涼感よりも葉の味わいを主役にしていて、乾いた重厚な風味が時間とともに変化する。ウイスキー、ラム、コニャック、ベルガモット、プルーンなど大人向けの香りが中心。軽く詰めて、熱を上げすぎないのがコツ。",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_100_to_300_characters() {
        for t in &BRAND_TEMPLATES {
            let length = t.description.chars().count();
            assert!((100..=300).contains(&length), "{}: {length}", t.slug);
        }
    }
}
