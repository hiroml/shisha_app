use crate::models::FlavorKind;

/// ブランド一覧に表示する有名ブランド。クリックするとこの内容でブランドを登録する。
/// 概要は販売店・公式サイト等の公開情報を要約したもの（出典は docs/brand-templates.md）。
pub struct BrandTemplate {
    pub slug: &'static str,
    pub name: &'static str,
    pub reading: &'static str,
    pub region: &'static str,
    pub kind: FlavorKind,
    /// 日本での販売価格（g, 税込の円）。小さい順。出典は`docs/brand-templates.md`。確認できなければ空。
    pub prices: &'static [(f64, f64)],
    /// 変更するときは、前の文を`old_brand_descriptions.tsv`に足す（登録済みのブランドも更新するため）。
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
pub fn find_by_name(name: &str) -> Option<&'static BrandTemplate> {
    let name = match normalize(name).as_str() {
        "alfakhama" => "alfakhamah".to_string(),
        "maraki" => "malaki".to_string(),
        other => other.to_string(),
    };
    BRAND_TEMPLATES
        .iter()
        .find(|t| normalize(t.name) == name || normalize(t.reading) == name)
}

/// これまでに使った説明文（slugと本文のタブ区切り）。
const OLD_DESCRIPTIONS: &str = include_str!("old_brand_descriptions.tsv");

/// 登録済みブランドの説明を最新のものにする。説明は登録時にコピーされるため。
/// 以前の説明文と完全に一致するものだけが対象で、ユーザーが書き換えた説明は変えない。
pub async fn refresh_descriptions(db: &sqlx::SqlitePool) {
    for (slug, old) in OLD_DESCRIPTIONS.lines().filter_map(|l| l.split_once('\t')) {
        let Some(template) = find(slug) else { continue };
        if let Err(e) = sqlx::query("UPDATE brands SET description = ? WHERE description = ?")
            .bind(template.description)
            .bind(old)
            .execute(db)
            .await
        {
            tracing::warn!("failed to refresh brand description: {e}");
        }
    }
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

pub const BRAND_TEMPLATES: [BrandTemplate; 34] = [
    BrandTemplate {
        slug: "korodo",
        name: "korodo",
        reading: "コロド",
        region: "トルコ",
        kind: FlavorKind::NonNicotine,
        prices: &[(50.0, 900.0)],
        description: "トルコのVerdora Aromaが手がける、タバコ葉を使わないハーバルシーシャ。茶葉とハイビスカスをベースにしている。茶葉系の製品にはニコチンを添加したものもあるが、korodoは全フレーバーがニコチンフリーと公式に案内されている。\nフレーバーは約30種類で、フルーツ系が中心。清涼感のある味や飲み物を思わせる味も揃う。ダブルアップルは、赤りんごと青りんごにアニスを合わせた伝統的な組み合わせ。\nやわらかく湿り気のある質感で、量を取り分けやすく、ボウルに均一に詰めやすい。タバコの重さがないので、ニコチンを避けたい日や、軽く楽しみたいときに選びやすい。箱に入ったパズルのピースを集める企画も行っている。",
    },
    BrandTemplate {
        slug: "chabacco",
        name: "Chabacco",
        reading: "チャバッコ",
        region: "ロシア",
        kind: FlavorKind::NonNicotine,
        prices: &[(50.0, 900.0)],
        description: "ロシア発の、タバコ葉を使わないシーシャ。ベースは中国の緑茶「鉄観音」の茶葉で、保存料や着色料は使っていないと案内されている。ニコチンを含まないMediumと、ニコチンを添加したStrongの2種類があるので、購入時や登録時はパッケージの表記を確認してください。\n茶葉はタバコ特有のクセが少なく、フレーバーの味がそのまま出やすい。Mediumは45種類以上、Strongは30種類以上あり、フルーツ、酸味のある味、クリーム系まで幅広い。最初から味を組み合わせたChabacco Mixというラインもある。\n熱に強く、味が長持ちすることが特徴とされる。切ったり押し込んだりせず、そのまま詰められる。単体でも、ミックスのベースとしても使いやすい。",
    },
    BrandTemplate {
        slug: "starline",
        name: "starline",
        reading: "スターライン",
        region: "ロシア",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1850.0)],
        description: "DARKSIDE系列の、軽い吸い心地を狙ったロシアのブランドで、Daily Hookahを前身とする。販売店ではバージニア葉を使ったタバコ製品として紹介されている。ニコチンの有無は、パッケージの表記を確認してください。\n強さは5段階で2程度と、DARKSIDE本体よりかなり軽い。フルーツ系の甘い味が中心で、クリームやケーキのようなデザート系も多い。ブルーベリーマフィン、マンゴータンゴ、グレープミントなどが知られている。\n細かめのカットでほどよく湿っているため、準備がしやすく、煙もよく出る。素焼きのボウルでもファンネルボウルでも使いやすい。25gの小さなパックもあるので、いろいろな味を少しずつ試したいときや、強いタバコが苦手な人にも向いている。",
    },
    BrandTemplate {
        slug: "tombacco",
        name: "tombacco",
        reading: "トンバッコ",
        region: "インドネシア",
        kind: FlavorKind::NonNicotine,
        prices: &[(50.0, 1630.0)],
        description: "インドネシアのブランド。茶葉をベースにしたノンニコチンのHerbalラインのほか、タバコ葉を使うWhiteline（ブロンド）とBlackline（ダーク）があり、同じブランドの中で強さを選べる。\n味はフルーツ系と清涼感のある夏らしいものが中心。公式サイトには、アロエベラ、ベルガモット、レモンパイ、サワーライチ、トロピカルジュースなどが並ぶ。Whitelineには、単体の味と、最初から組み合わせたミックスの両方がある。\nラインによって、ニコチンの有無と重さが大きく変わる。登録するときはパッケージのライン名を確認し、フレーバーの種類を合わせてください。ダークのBlacklineは、別のブランド「tombacco Black Line」としても登録できる。",
    },
    BrandTemplate {
        slug: "frutas",
        name: "FRU+TAS",
        reading: "フルタス",
        region: "日本",
        kind: FlavorKind::NonNicotine,
        prices: &[(50.0, 1800.0)],
        description: "日本の株式会社BuzzHeroが展開する、タバコ葉を使わないノンニコチンのブランド。天然の果実を原料としている。2022年に店舗向けの先行販売から始まり、その後一般にも発売された。中国の大手フレーバーメーカーDekangと組んで開発している。\n公式サイトでは63種類を案内している。黒ぶどう、グァバ、マンゴー、桃など、名前から味がわかる果物系が中心。コーヒー、ミルクティー、ジャスミン、黒烏龍茶のような飲み物やお茶の味もある。日本限定のJAPONAIS（ジャポネ）シリーズには、小豆、焼き芋、金木犀、桜など和の味が揃う。\n煙はやわらかく、みずみずしい果実感と味の長持ちが特徴とされる。ほかのフレーバーとも混ぜやすく、単体を組み合わせて好みの味を作るのに向いている。50g入りで試しやすく、国内から発送されるため買い足しやすい。ニコチンを避けたい日の選択肢にもなる。",
    },
    BrandTemplate {
        slug: "al-fakher",
        name: "Al Fakher",
        reading: "アルファーヘル",
        region: "UAE",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1550.0)],
        description: "1999年創業、UAEに拠点を置く世界最大級のシーシャブランド。100か国以上で販売され、フレーバーは100種類を超える。バージニア葉がベースの軽めのタバコで、多くの人にとって味の基準になっている定番。\nダブルアップル、ミント、グレープミント、スイカミントなど、中東のラウンジで長く親しまれてきた味が代表的。名前どおりのわかりやすい味が多く、奇抜さよりも安定感を大切にしている。甘さのあるフルーツ系が全体の半分以上を占める。\nクセが少なく煙も出しやすいので、初めての1つにも、大勢で楽しむときにも選びやすい。ミントやバニラ、ダブルアップルなどは、ほかの味と合わせるミックスの材料としても役立つ。",
    },
    BrandTemplate {
        slug: "mazaya",
        name: "Mazaya",
        reading: "マザヤ",
        region: "ヨルダン",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1350.0)],
        description: "ヨルダンのAlzawrae社が2010年に立ち上げたブランド。「Better Together」を掲げ、みんなで囲む中東のラウンジ文化を大切にしている。フランス産の黄金色の葉に、自社製のハニーシロップを合わせている。\n50種類以上のフレーバーがあり、特にダブルアップルの種類が豊富。アニスの香る定番のほか、甘めのバーレーン風、スパイスの効いたエジプト風、ミント入りなどを吸い比べられる。レモンミント、ガムミント、グレープミントなどのミント系も人気。\n葉のクセやニコチンは控えめで、煙は濃く、フレーバーが前に出る。土っぽいダークリーフとは対照的なので、初めての人や、中東らしい味を軽く楽しみたいときに向いている。",
    },
    BrandTemplate {
        slug: "al-waha",
        name: "Al Waha",
        reading: "アルワハ",
        region: "中東",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1800.0)],
        description: "「オアシス」を意味する名前を持つ、ヨルダンの老舗ブランド。フランス産の葉に糖蜜やはちみつを合わせている。流行や限定品で目を引くよりも、昔ながらのシーシャカフェの味を守っている。\nダブルアップル、レモンミント、グレープミント、ガムミントのほか、スパイスの香るパンラスナも知られる。香り豊かで少しスパイシーな、伝統的な雰囲気がある。フレーバーは約200種類あり、スイカやピーチなどのフルーツ系、トロピカル系のブレンドも選べる。\n吸い心地は軽めで、ニコチンの強さを売りにしたブランドではない。手頃な価格なので、普段使いにもミックス用にも取り入れやすい。まずはレモンミントやダブルアップルなどの定番から試すのがおすすめ。",
    },
    BrandTemplate {
        slug: "afzal",
        name: "Afzal",
        reading: "アフザル",
        region: "インド",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1750.0)],
        description: "老舗タバコ企業のSopariwala Exports系列が手がける、インドのブランド。インド産のタバコ葉に、糖蜜と香料を合わせている。欧米のお菓子のような甘さとは違う、スパイスの市場を思わせる香りが持ち味。\n看板はキンマの葉とスパイスを使った「パンラス」で、その系統のBombay Nightsも有名。メロンやスイカに清涼感を合わせた1001 Nights、冷たい柑橘のParadicyなど、フルーツ系にも独特のひねりがある。\nパンの香りは好みがはっきり分かれるので、最初は少量から試すと安心。定番の味をひととおり楽しんで、違う方向を探している人に向いている。ミントやフルーツに少し混ぜて、ミックスのアクセントにするのも面白い。",
    },
    BrandTemplate {
        slug: "starbuzz",
        name: "Starbuzz",
        reading: "スターバズ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        prices: &[(100.0, 3410.0), (250.0, 8250.0)],
        description: "2005年にカリフォルニアで創業した、アメリカを代表するブランドの一つ。カラフルな缶、覚えやすい名前、フルーツやカクテル、お菓子を組み合わせた味で、現代的なアメリカンシーシャの形を広めた。\n代表作は、甘いブルーベリーにひんやりとした後味を合わせたブルーミスト。その後の「ブルー系」と呼ばれる味の手本になった。定番のExoticはバージニア葉の軽めのライン。ほかに味の濃いBold、熟成感のあるVintage、ダークリーフのSerpentなどがある。\n定番ラインは水分が多く、葉のクセよりも香りがすぐに出てくる。香りが強いので、ミックスでは少なめから試すと調整しやすい。ラインによって強さが違うため、登録するときは缶のライン名も確認してください。",
    },
    BrandTemplate {
        slug: "fumari",
        name: "Fumari",
        reading: "フマリ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1900.0), (100.0, 3400.0)],
        description: "1997年にサンディエゴで創業したアメリカのブランド。袋を開けた瞬間に広がる強い香りと、しっとりしてジューシーな質感が特徴。主力はバージニア葉のブロンドだが、ダークリーフのラインもある。\n単なる果物の味ではなく、飲み物やお菓子をそのまま再現したような味が得意。ホワイトグミベアやアンブロシアが人気で、レモンミント、スパイスチャイ、ミントチョコレートチル、柑橘のきいたマンダリンなども知られている。\n水分が多いので、きつく詰めると重くなり、熱を上げすぎると味が尖りやすい。シロップがこぼれにくいボウルに、ふんわり詰めるのがコツ。うまく作れば、濃い煙と甘さを長く楽しめる。甘いフレーバーが好きな人に向いている。",
    },
    BrandTemplate {
        slug: "azure",
        name: "Azure",
        reading: "アジュール",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        prices: &[(100.0, 4000.0), (250.0, 9000.0)],
        description: "アメリカの南カリフォルニアで、少量ずつ製造しているブランド。ブロンドリーフのGold Lineと、ダークリーフのBlack Lineという、性格の違う2つのラインを持つ。タバコもニコチンも含まない、茶葉のHerbal Lineも案内されている。\nGold Lineは軽く、味がすぐに出る。レモンマフィンやシナモンクッキーなどの焼き菓子系、紅茶系、バミューダミントのような強いミントが知られている。Black LineはCosmosやマンゴーチーズケーキなど、同じ発想の味をより深く、葉の存在感を加えて仕上げている。\n詰め方は、Gold Lineはふんわり、Black Lineはやや密にするのがよいとされる。Black Lineを登録するときは、フレーバーの種類をダークに変えてください。",
    },
    BrandTemplate {
        slug: "trifecta",
        name: "Trifecta",
        reading: "トライフェクタ",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        prices: &[(100.0, 3420.0), (250.0, 8250.0)],
        description: "2014年にワシントン州スポケーンで創業したアメリカのブランド。品質をそろえるため、少量ずつ製造している。60種類以上のフレーバーがあり、軽めのブロンドと、経験者向けのダークブレンドの2つのラインから選べる。\n冷たく澄んだミント系と、独創的な組み合わせに定評がある。代表作は、バニラクリームとペパーミントを合わせたPeppermint Shake。シナモンとミントのCool Cinnamon Gum、カルダモンやピスタチオの香るIndian Kheer、アマレットチェリーのSpumoni、アールグレイなど、お菓子やお茶、スパイスを生かした味も多い。\nブロンドはニコチンが控えめで詰めやすく、長い時間や大勢で楽しむときに向いている。ダークは土っぽい深みと吸いごたえがあり、ダークリーフの入門としても紹介されている。ダークを登録するときは、フレーバーの種類をダークに変えてください。",
    },
    BrandTemplate {
        slug: "bang-bang",
        name: "Bang Bang",
        reading: "バンバン",
        region: "ヨルダン",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1780.0)],
        description: "ヨルダンのブランド。バージニア葉を使い、強さは中くらいから軽めとされる。海外では一時期よく知られていたが、レビューサイトでは製造終了と案内されている。\nフレーバーは約70種類と幅広い。ブルーベリーとミントのBlue Blink、いちごとラズベリーのBerry Shakeが好評で、ブラックグレープ、アイスグリーンアップルなどのフルーツ系も揃う。モヒートやピニャコラーダなどのカクテル、カプチーノやラテなどのコーヒー、ドゥルセ・デ・レチェのようなお菓子系まである。\n手に入るのは在庫品が中心とみられるため、購入するときは製造時期や保存状態を確認してください。乾いている場合は、味や煙の出方が本来と変わることがある。手持ちがあれば、残量を記録しながら大切に楽しみたいブランド。",
    },
    BrandTemplate {
        slug: "jibiar",
        name: "Jibiar",
        reading: "ジビアル",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1750.0)],
        description: "トルコのアンタルヤで、Meyfar社が製造しているブランド。ロゴではJiBiARと表記されるが、同じもの。ヨーロッパ、アジア、北米など、世界の広い地域で販売されている。\n軽めのバージニア葉がベースで、葉のクセより香りが前に出る。メロンとバニラに清涼感を合わせたDejavu、パイナップルとバナナにアイスミントのAmor Mio、21種類の風味を重ねたというMaster Mixなど、1つで完成したミックス系が多い。トルコのガムを思わせるTurkish Masticや、香辛料の効いたPan Raasもある。\n水分が多めなので、よく混ぜてから、ふちの少し下までふんわり詰めるのがよい。熱はゆっくり上げると味が整いやすい。自分でミックスを考えなくても、複雑な味を楽しみたい人に向いている。",
    },
    BrandTemplate {
        slug: "social-smoke",
        name: "Social Smoke",
        reading: "ソーシャルスモーク",
        region: "アメリカ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1800.0), (100.0, 3600.0), (250.0, 8750.0)],
        description: "2003年にテキサス州アーリントンで、学生の企画から始まったアメリカのブランド。約5年の開発を経て、2010年に自社製のシーシャを発売した。レシピは今もすべて自社で開発していて、2016年にはドイツに現地法人を設立している。\nニコチンの少ないバージニア葉を選び、本物のクローバーのはちみつで甘さを整えている。着色料や保存料は使わず、葉は自然な黄褐色のまま。強さは5段階で1程度とかなり軽い。フルーツ、飲み物、デザート系が揃い、強い清涼感のAbsolute ZeroやBaja Blueが有名。\n葉の風味をほんのり残しながら、味は早い段階からはっきり出る。強いタバコが苦手な人や、原材料が気になる人にも選びやすい。Absolute Zeroは、ミックスに清涼感を足したいときにも便利。",
    },
    BrandTemplate {
        slug: "dozaj",
        name: "dozaj",
        reading: "ドザジ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1750.0)],
        description: "トルコのブランドで、軽めのバージニア葉から力強いダークリーフまで、幅広い強さを揃えている。フレーバーは170種類を超え、Classics、Specials、Icy、Minty、Creamy、Yogurtなど、味の方向ごとにラインが分かれている。\nフルーツ系を中心に、清涼感、ミント、クリーム、ヨーグルトと選択肢が広い。ライン名から味の傾向がわかるので、好みの系統を探しやすい。\n注目されることが多いのは、葉の風味としっかりした吸いごたえを持つダークリーフのDOZAJ BLACK。ふだん軽いタバコを吸う人には、まったく別のブランドのように感じられる。登録するときはライン名を確認し、DOZAJ BLACKの場合は、このアプリの別ブランド「DOZAJ BLACK」を選んでください。",
    },
    BrandTemplate {
        slug: "debaj",
        name: "debaj",
        reading: "デバジ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1650.0)],
        description: "UAEのウンム・アル＝カイワインで作られているシーシャブランド。伝統と新しい技術の両立を掲げ、品質と安全性の基準を大切にしていると案内している。\n公式には、バランスの取れた味と、最後まで長く続く香りが特徴とされる。グレープやミントなど中東で親しまれてきた定番から、現代的なブレンドまで展開している。\n軽めのブロンドリーフなので、ダークリーフの強さが苦手な人でも試しやすい。まずは単体でグレープやミントの味を確かめ、気に入ったらミックスのベースに使うのがおすすめ。海外でもまだ詳しい情報が少ないブランドなので、吸った感想や合う組み合わせを、評価やメモに残しておくと次に役立つ。",
    },
    BrandTemplate {
        slug: "oduman",
        name: "oduman",
        reading: "オドゥマン",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1750.0)],
        description: "2014年にイスタンブールで生まれたトルコのブランド。運営会社は1979年創業の製造業の会社で、技術者の知識と経験を生かした器具づくりで世界的に知られている。\n看板は、手吹きのガラスとステンレスを組み合わせたシーシャボトル。小型のMicroやN2など、デザインと持ち運びやすさを両立した製品が多い。ホースには、洗いやすい食品用のシリコンを使っている。\nシーシャ用のフレーバーはバージニア葉のタバコで、約40種類が知られている。フルーツ系と清涼感のある味が中心で、甘さやベリー系、クリーム系も揃う。強さより香りを楽しむ軽めのタイプなので、同じブランドの器具と合わせて、普段の一服に取り入れやすい。",
    },
    BrandTemplate {
        slug: "golden-layalina",
        name: "Golden Layalina",
        reading: "ゴールデンラヤリナ",
        region: "中東",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1700.0)],
        description: "2003年からシーシャ用フレーバーを製造する、Layalinaのライン。ブランド名はアラビア語で「私たちの夜」を意味し、中東の夜の団らんを思わせる。海外の販売サイトでは、UAEのブランドとして紹介されている。\nバージニア葉に糖蜜を合わせた、軽めの吸い心地。Golden Layalinaには、チェリーアマレットのような香り豊かなブレンドがある。通常のLayalinaには、ダブルアップル、グレープミント、ピーチなどの定番が揃い、両方を合わせると100種類を超える。\n葉のクセが控えめなので、香りの違いを楽しみやすい。伝統的な味が好きなら通常ライン、少し華やかな味を試したいならGolden Layalinaという選び方ができる。登録するときは、どちらのラインかメモしておくと便利。",
    },
    BrandTemplate {
        slug: "khaleej",
        name: "khaleej",
        reading: "カリージ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1700.0)],
        description: "UAEのブランドで、名前はアラビア語で「湾岸」を意味する。シーシャを愛する人たちが作り、効率や規模よりも、本格的な味と品質を大切にしていると公式に案内している。\n中東で親しまれてきた味が中心で、ダブルアップル、グレープ、ガムミントなどが代表的。フレーバー数は20種類ほどと絞られていて、フルーツ系の甘い味が多く、お菓子やスパイスを思わせる味も少しある。\n公式サイトでは、シーシャを「家族や友人と、人生のよい出来事を祝う時間」と表現している。奇抜な味を探すよりも、昔ながらの味を落ち着いて楽しみたいときに向いている。種類が多すぎないので、最初の1つも選びやすい。",
    },
    BrandTemplate {
        slug: "royal-smokin",
        name: "royal smokin",
        reading: "ロイヤルスモーキン",
        region: "インド",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1750.0)],
        description: "インドのブランド。バージニア葉を使った軽めのブロンドタイプで、30種類以上のフレーバーを展開している。同じインドでも、スパイスを前面に出すAfzalとは方向性が違う。\nキウイブラストやスプリングウォーターなど、フルーツ系と清涼感のある味が揃っている。香辛料の強い香りが苦手な人でも選びやすい、さわやかな味が中心。\n単体で軽く楽しめるほか、ミックスにも使いやすい。清涼感のあるスプリングウォーターは、甘いフルーツ系の後味をすっきりさせたいときに合わせやすい。海外でも詳しい情報が少ないブランドなので、吸った感想やよかった組み合わせを、評価やメモに残しておくのがおすすめ。同じインドのAfzalと吸い比べて、違いを楽しむのも面白い。",
    },
    BrandTemplate {
        slug: "alfakhamah",
        name: "Al Fakhamah",
        reading: "アルファハマ",
        region: "UAE",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1800.0)],
        description: "UAEのブランド。名前はアラビア語で「豪華さ」「壮麗さ」を意味する。煙の量が多く熱に強いことが特徴とされ、20か国以上で販売されている。\nフレーバーは70種類以上が知られ、フルーツ系と清涼感のある味が中心。中東の定番のほか、Fire Bluzeのようなベリーと清涼感を思わせる現代的なブレンドや、スパイス、飲み物を思わせる味もある。通常のStandard Lineに加えて、Dark Lineも展開している。\n熱に強いとされるので、火力の調整に慣れていない人でも扱いやすい。Dark Lineを登録するときは、フレーバーの種類をダークに変えてください。名前の似たAl Fakherとは別の会社の製品なので、購入や登録のときは間違えないよう注意。",
    },
    BrandTemplate {
        slug: "lirra",
        name: "LIRRA",
        reading: "リラ",
        region: "トルコ",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1650.0)],
        description: "2020年に登場したトルコのブランド。短い期間で大きく成長し、公式の案内では5,000平方メートルの工場で生産し、30か国以上で販売している。\nドイツ産のゴールデンバージニア葉を使った、なめらかで軽い吸い心地。着色料や余分な添加物は使っていないと案内されている。フレーバーは150種類以上で、Special、One、Ice、Duo、Mix、Colorの6つに分かれている。フルーツ系を中心に、清涼感やクリーム系も多い。\n種類が多いので、まずは分類から選ぶのがわかりやすい。すっきりした味ならIce、完成されたブレンドならMixが目安になる。葉のクセが少ないため、初めての人にも、ミックスの材料を探している人にも使いやすい。",
    },
    BrandTemplate {
        slug: "malaki",
        name: "MALAKI",
        reading: "マラキ",
        region: "中東",
        kind: FlavorKind::Blonde,
        prices: &[(50.0, 1850.0)],
        description: "中東の伝統的なシーシャを、現代風にアレンジしたブランド。レバノンの伝統的な製法と、上質なバージニア葉を使うと紹介されている。販売店によってはUAE風とする説明もあり、製造国の情報は一致していない。\nなめらかで刺激の少ない煙と、上品なパッケージが特徴。ミント、レモンミント、グレープミント、パッションフルーツ、ザクロが人気で、フルーツ系と清涼感のある味が中心。定番のClassicsと、個性的なCreatorsの2つのラインが知られている。\n吸いごたえは穏やかで、ゆっくりくつろぎたいときに向いている。中東らしい味を試したいならミント系、少し華やかな味ならザクロやパッションフルーツから始めるのがおすすめ。",
    },
    BrandTemplate {
        slug: "darkside",
        name: "DARKSIDE",
        reading: "ダークサイド",
        region: "ロシア",
        kind: FlavorKind::Dark,
        prices: &[(100.0, 4400.0)],
        description: "2010年代半ばにロシアで生まれ、ダークリーフを世界に広めた代表的なブランド。バーレー葉とバージニア葉を合わせ、洗わずに加熱して仕上げる。そのため、ニコチンと葉の風味がしっかり残る。\n土やスパイス、ほのかな酸味を思わせる葉の味が、フルーツやコーラなどの味にも深みを加える。清涼感のSupernova、松を思わせるNeedls、バナナのBananapapaなど、200種類以上がある。基準となるCoreは5段階で3〜4程度の強さだが、ブロンドに慣れた人にはかなり強く感じられる。\n熱に強く、煙も濃い。味の役割がはっきりしているので、ミックスの材料としても人気がある。初めてなら少なめの量で、食後など空腹でないときに試すと安心。",
    },
    BrandTemplate {
        slug: "blackburn",
        name: "BlackBurn",
        reading: "ブラックバーン",
        region: "ロシア",
        kind: FlavorKind::Dark,
        prices: &[],
        description: "モスクワのBurn Tobaccoが手がける、ロシアのダークリーフブランド。2019年に登場し、ロシアのシーシャの賞で評価されて広まった。ローストしたバーレー葉が中心で、葉を専用の液に48時間浸してやわらかくし、約2週間かけて発酵させると紹介されている。\n味は濃く、輪郭がはっきりしている。緑茶のGreen Tea、ピーチヨーグルト、コーラグミのようなHaribon、ぶどうキャンディー風のChupa Graperなど、お菓子や飲み物を思わせるものが多い。酸味を強めたShockのシリーズもある。\n熱に強く、煙も濃い。葉の強さは平均より上なので、慣れないうちは少なめの量や、軽いブランドとのミックスから試すとよい。",
    },
    BrandTemplate {
        slug: "tombacco-black-line",
        name: "tombacco Black Line",
        reading: "トンバッコブラックライン",
        region: "インドネシア",
        kind: FlavorKind::Dark,
        prices: &[(50.0, 2000.0)],
        description: "インドネシアのtombaccoが展開する、ダークリーフのライン。公式サイトでは「強いタバコが好きな人への答え」と紹介されている。軽めのWhitelineとは、吸いごたえがはっきり違う。\nお茶やスパイスを生かした、個性のある味が多い。桃とアールグレイ、紅茶に清涼感を加えたピーチアイスティー、ライムと桃にスパイスを効かせたスパイシーライム、柑橘とクローブ、アーモンドのコーラキャンディ、オレンジとシナモンのモロッカンティーなどがある。イタリア産の柑橘を思わせるベルガモットもある。\n強めなので、最初は少なめの量から試すのがおすすめ。お茶系の味は、甘すぎないものを探している人にも合う。100gと250gのパックが販売されている。",
    },
    BrandTemplate {
        slug: "dozaj-black",
        name: "DOZAJ BLACK",
        reading: "ドザジブラック",
        region: "トルコ",
        kind: FlavorKind::Dark,
        prices: &[(100.0, 4000.0)],
        description: "トルコのDozajが展開するダークリーフのライン。トルコのバーレー葉を使い、葉巻を思わせる濃い風味を持つ。通常のDozajとは、別のブランドのように印象が違う。\n熱に強く、味の輪郭がはっきりしている。強い清涼感のSUBZEROが有名で、熟したさくらんぼに桜の花の香りを合わせたKash Chicのように、甘さだけに頼らない繊細な味もある。\n開けたばかりは水分が多いことがあるので、2〜3分ほど置いてから詰めると香りが出やすい。ファンネルボウルにふんわり詰めて、弱めの熱から始めるのがコツ。軽いブロンドに比べてニコチンも葉の存在感も強いため、初心者よりも、強めの一服を求める人に向いている。",
    },
    BrandTemplate {
        slug: "kismet",
        name: "KISMET",
        reading: "キスメット",
        region: "ドイツ",
        kind: FlavorKind::Dark,
        prices: &[(200.0, 9500.0)],
        description: "2015年にフランクフルトの見本市で、4種類の限定品として登場したドイツのブランド。その後独立したブランドに成長し、現在はVandenberg社が製造している。主力はKismet Noirで、Honey Blendとも呼ばれる。\nバーレー、ダークエアキュアード、オリエント、バージニアの4種の葉を合わせ、はちみつで角を丸めている。はちみつ味という意味ではなく、葉と香りをつなぐ役割。土やスパイス、ほのかな酸味を感じる深い味わいで、花やお香、紅茶、白檀のような珍しい香りも揃う。\n強さは5段階で3程度、葉の風味は4程度。熱を上げると、葉巻のような香りがのぞくこともある。主流の味に飽きた人や、葉の味も楽しみたい人に向いている。",
    },
    BrandTemplate {
        slug: "mezza",
        name: "MEZZA",
        reading: "メッザ",
        region: "インドネシア",
        kind: FlavorKind::Dark,
        prices: &[(100.0, 3900.0)],
        description: "インドネシアで作られているブランド。香りをよく吸い、力強いコクを持つ上質なバーレー葉をベースにしている。経験と伝統への敬意に、新しい発想を加えることを掲げる。\n目指しているのは、驚きがあって記憶に残る味。キュウリのピクルスを思わせるTickle Picklesをはじめ、何層にも重ねたトロピカル系や、スモーキーな甘さの組み合わせなど、ほかでは見つけにくい味を揃えている。\n葉のカットは、安定した吸い心地と長持ち、熱への強さを考えて作られている。現地で生産して費用を抑えていることも特徴。定番の味に物足りなさを感じている人や、ダークリーフの強さと個性的な香りを両方楽しみたい人に向いている。強めなので、最初は少なめがおすすめ。",
    },
    BrandTemplate {
        slug: "deus",
        name: "DEUS",
        reading: "デウス",
        region: "ロシア",
        kind: FlavorKind::Dark,
        prices: &[(100.0, 4400.0)],
        description: "ロシアのダークリーフ系ブランド。日本でも小売価格の認可を受けた銘柄があり、国内で名前を見かけることもある。\nフレーバーは、コーラ、メロン、パインのような単体の味から、ベリー系のブレンドまで幅広い。海外の販売サイトでは、フルーツ系と甘い味を中心に、飲み物、酸味、花、スパイスを思わせる味も紹介されている。\n味の役割がわかりやすい単体フレーバーが多いので、ミックスの材料にも使いやすい。コーラに柑橘系、メロンに清涼感のある味を足すなど、組み合わせを考えやすい。ブロンドより強く感じやすいため、慣れないうちは少なめの量で、熱を上げすぎないように試すのがおすすめ。軽いブロンドに少量を混ぜて、コクを足す使い方もできる。",
    },
    BrandTemplate {
        slug: "kraken",
        name: "KRAKEN",
        reading: "クラーケン",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        prices: &[(100.0, 8800.0)],
        description: "シガーリーフを使ったロシアのブランド。ロシア、アメリカ、キューバの専門家が開発に関わったと紹介されている。王冠とタコの紋章をあしらった、重厚なパッケージが目印。\n葉の部位によって強さが分かれている。Medium Secoは、ナッツやドライフルーツを思わせる中程度の味。Strong Ligeroは、濃く重い吸いごたえが特徴。クッキー、アールグレイ、クレームブリュレのほか、チェダーチーズなどの珍しい味もある。\n葉巻の葉ならではの、乾いた深い香りを楽しむタイプ。初めてならMedium Secoから試し、強さに慣れてからStrong Ligeroに進むのがおすすめ。甘さや清涼感よりも、葉そのものの味をじっくり味わいたいときに向いている。登録するときは、どちらの強さかも記録しておくと便利。",
    },
    BrandTemplate {
        slug: "bonche",
        name: "Bonche",
        reading: "ボンチェ",
        region: "ロシア",
        kind: FlavorKind::Cigar,
        prices: &[(120.0, 8800.0)],
        description: "シガーリーフを使ったロシアのブランド。名前は、葉巻の外側の葉を巻く前の「芯」を指す言葉に由来する。甘くて冷たい味とは反対の、落ち着いた大人向けのシーシャを目指している。\n暗く乾いた、少し重みのある味わい。香りが葉を覆い隠すのではなく、葉と一緒に変化していく。ウイスキー、ラム、コニャック、ベルガモット、プルーンなどが代表的で、果物の味も甘さは控えめ。Select、Mix、Bartenderなどのラインもある。\n始めは香りがはっきりしていて、時間とともに葉の味が前に出てくる。軽く均一に詰めて、熱を上げすぎないのがコツ。にぎやかな場よりも、変化を味わいながらゆっくり過ごしたいときに向いている。",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_250_to_450_characters() {
        for t in &BRAND_TEMPLATES {
            let length = t.description.chars().count();
            assert!((250..=450).contains(&length), "{}: {length}", t.slug);
        }
    }
}
