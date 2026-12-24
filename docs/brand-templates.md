# 有名ブランドのテンプレート

定義は`src/brand_templates.rs`。概要は販売店・公式サイト等の公開情報を2026-12-24に要約したもので、メーカーへの確認はしていない。よみがなのうち、日本語の表記を確認できたのはアルファーヘル等の一部だけで、残りは英字からの推定。

## ロゴ画像の追加方法

1. 下の表のファイル名で`static/images/brand-logos/`に保存する（`.png`のほか`.jpg` `.webp`も可）。
2. コミットしてデプロイすると、ブランド一覧に表示され、以後の登録時にも使われる。
3. 登録済みのブランドには反映されないので、ブランド編集画面から画像を設定する。

**登録済み**の7件は公式サイトのロゴを正方形（600×600px）に整えたもの（debajは元画像が約100pxと小さく粗い）。Chabacco・royal smokin・alfakhamaは公式サイトが自動アクセスを拒否するため、ブラウザで開いて保存する必要がある。

「未確認」はサイトを開いて確かめていないURL、「販売店」「紹介サイト」は公式サイトが見つからなかったもの。空欄は候補も見つかっていない。

| ブランド | 保存先のファイル名 | 入手先の候補 |
|---|---|---|
| korodo | `korodo.png` | **登録済み** https://korodo.tr/en/ |
| Chabacco | `chabacco.png` | https://chabacco.us/ |
| starline | `starline.png` | https://www.hookahvault.com/collections/starline-hookah-tobacco （販売店） |
| tombacco | `tombacco.png` | **登録済み** https://tombacco.co.id/ |
| Al Fakher | `al-fakher.png` | **登録済み** https://www.alfakher.com |
| Mazaya | `mazaya.png` | https://smokedex.info/en/shisha/brand/mazaya （販売店） |
| Al Waha | `al-waha.png` |  |
| Afzal | `afzal.png` |  |
| Starbuzz | `starbuzz.png` | **登録済み** https://starbuzztobacco.com |
| Fumari | `fumari.png` | https://cdn11.bigcommerce.com/s-jpzrvmsc69/images/stencil/original/fumari-logo_1656113565__75920.original.png |
| Social Smoke | `social-smoke.png` | **登録済み** https://socialsmoke.com/ |
| dozaj | `dozaj.png` | https://smokedex.info/en/shisha/brand/dozaj/dozaj-classics/apricot （販売店） |
| debaj | `debaj.png` | **登録済み** https://debajtobacco.com/ |
| oduman | `oduman.png` | https://www.el-badia.com/en/125-oduman （販売店） |
| Golden Layalina | `golden-layalina.png` | https://layalinatobacco.com （未確認） |
| khaleej | `khaleej.png` | **登録済み** https://www.khaleejtobacco.com/ |
| royal smokin | `royal-smokin.png` | https://royalsmokin.com/ |
| alfakhama | `alfakhama.png` | https://www.alfakhamahtobacco.com/ |
| LIRRA | `lirra.png` | https://hookaton.com/en/tobacco/lirra （販売店） |
| MARAKI | `maraki.png` |  |
| DARKSIDE | `darkside.png` | https://smokedex.info/en/shisha/brand/darkside （販売店。darkside.ruは無関係のサイト） |
| DOZAJ BLACK | `dozaj-black.png` | https://hookain.de/en/hookah-tobacco/dozaj/dozaj-black-kash-chic-25-g （販売店） |
| KISMET | `kismet.png` | https://smokedex.info/en/kismet-noir-black-honey （販売店） |
| MEZZA | `mezza.png` | https://hookahbattle.com/en/brand/mezza-tobacco/ （紹介サイト） |
| DEUS | `deus.png` |  |
| KRAKEN | `kraken.png` | https://hookahjunkie.com/collections/kraken-hookah-tobacco （販売店） |
| Bonche | `bonche.png` | https://thehookahlab.com/products/bonche-coffee-hookah-shisha-flavor （販売店） |

## 概要の主な出典

- 複数ブランド: https://app.vivace.studio/shisha-timer/en/article-1007.html , https://shishapack.com/shisha-tobacco-brands/
- Al Fakher: https://thehookahlab.com/collections/al-fakher-hookah-tobacco , https://item.rakuten.co.jp/maniazoo/crownbar10000/ （日本語表記）
- Chabacco: https://worldhookahmarket.com/product-category/tobacco/chabacco/ , https://tabakmd.com/en/chabacco-en-2/
- Starline: https://www.hookahvault.com/collections/starline-hookah-tobacco , https://thehookahlab.com/collections/darkside-starline-hookah-shisha-tobacco
- Tombacco: https://tombacco.co.id/category/hookah-guide/
- Al Waha（創業地の相違）: https://shishapack.com/shisha-tobacco-brands/ , https://hookah.com/c/shisha-tobacco/shop-by-brand
- Layalina: https://www.mistersmoke.com/en/conseils-mistersmoke/tabac-chicha-marques-parfums/tabac-layalina/
- Social Smoke: https://socialsmoke.com/our-story , https://socialsmoke.com/faq
- Lirra: https://www.shisharium.com/brand/lirra/
- DARKSIDE: https://smokedex.info/en/shisha/brand/darkside
- DOZAJ BLACK SUBZERO: https://scrapbox.io/zatto/%E3%82%B5%E3%83%96%E3%82%BC%E3%83%AD
- DEUS: https://www.mof.go.jp/policy/tab_salt/topics/20260904_kouriteika.pdf
- KRAKEN / Bonche: https://worldhookahmarket.com/strongest-russian-hookah-tobacco-brands/
- そのほかは上の表の入手先と同じ。
