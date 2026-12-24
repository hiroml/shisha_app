# 有名ブランドのテンプレート

定義は`src/brand_templates.rs`。概要は販売店・公式サイト等の公開情報を2026-12-24に要約したもので、メーカーへの確認はしていない。よみがなのうち、日本語の表記を確認できたのはアルファーヘル等の一部だけで、残りは英字からの推定。

## ロゴ画像の追加方法

1. 下の表のファイル名で`static/images/brand-logos/`に保存する（`.png`のほか`.jpg` `.webp`も可）。
2. コミットしてデプロイすると、ブランド一覧に表示され、以後の登録時にも使われる。
3. ロゴのない登録済みブランドには、名前かよみがなが一致すれば起動時に自動で補われる（自分でロゴを削除したブランドは除く）。すでに別の画像があるブランドは変わらない。

**登録済み**の33件は正方形（600×600px）に整えてある（debajは元画像が約100px、Al Fakhamahは200pxと小さく粗い）。新しく追加する画像も、背景つきの正方形にすると一覧できれいに揃う。

「未確認」はサイトを開いて確かめていないURL、「販売店」「紹介サイト」は公式サイトが見つからなかったもの。空欄は候補も見つかっていない。

| ブランド | 保存先のファイル名 | 入手先の候補 |
|---|---|---|
| korodo | `korodo.png` | **登録済み** https://korodo.tr/en/ |
| Chabacco | `chabacco.png` | **登録済み** https://chabacco.us/ |
| starline | `starline.png` | **登録済み** https://www.hookahvault.com/collections/starline-hookah-tobacco （販売店） |
| tombacco | `tombacco.png` | **登録済み** https://tombacco.co.id/ |
| Al Fakher | `al-fakher.png` | **登録済み** https://www.alfakher.com |
| Mazaya | `mazaya.png` | **登録済み** https://hookahbattle.com/en/brand/mazaya/ （紹介サイト。https://officialmazayafamily.com/ と同じ図柄） |
| Al Waha | `al-waha.png` | **登録済み**  |
| Afzal | `afzal.png` | **登録済み**  |
| Starbuzz | `starbuzz.png` | **登録済み** https://starbuzztobacco.com |
| Fumari | `fumari.png` | **登録済み** https://cdn11.bigcommerce.com/s-jpzrvmsc69/images/stencil/original/fumari-logo_1656113565__75920.original.png |
| Social Smoke | `social-smoke.png` | **登録済み** https://socialsmoke.com/ |
| Azure | `azure.png` | **登録済み** https://www.azuretobacco.com/ |
| Bang Bang | `bang-bang.png` | **登録済み** https://htreviews.org/tobaccos/bang-bang （紹介サイト。公式サイトは見つからなかった） |
| Jibiar | `jibiar.png` | **登録済み** https://www.jibiartobacco.com/ |
| FRU+TAS | `frutas.png` | **登録済み** https://fru-tas.com/ |
| Trifecta | `trifecta.png` | **登録済み** https://trifectatobacco.com/ |
| dozaj | `dozaj.png` | **登録済み** https://smokedex.info/en/shisha/brand/dozaj/dozaj-classics/apricot （販売店） |
| debaj | `debaj.png` | **登録済み** https://debajtobacco.com/ |
| oduman | `oduman.png` | **登録済み** https://www.el-badia.com/en/125-oduman （販売店） |
| Golden Layalina | `golden-layalina.png` | **登録済み** https://layalinatobacco.com （未確認） |
| khaleej | `khaleej.png` | **登録済み** https://www.khaleejtobacco.com/ |
| royal smokin | `royal-smokin.png` | **登録済み** https://royalsmokin.com/ |
| Al Fakhamah | `alfakhamah.png` | **登録済み** https://www.alfakhamahtobacco.com/ |
| LIRRA | `lirra.png` | **登録済み** https://hookaton.com/en/tobacco/lirra （販売店） |
| MALAKI | `malaki.png` | **登録済み** |
| DARKSIDE | `darkside.png` | **登録済み** https://smokedex.info/en/shisha/brand/darkside （販売店。darkside.ruは無関係のサイト） |
| tombacco Black Line | `tombacco-black-line.png` | **登録済み** https://tombacco.co.id/blackline-new/ |
| DOZAJ BLACK | `dozaj-black.png` | **登録済み** https://hookain.de/en/hookah-tobacco/dozaj/dozaj-black-kash-chic-25-g （販売店） |
| KISMET | `kismet.png` | **登録済み** https://smokedex.info/en/kismet-noir-black-honey （販売店） |
| MEZZA | `mezza.png` | **登録済み** https://hookahbattle.com/en/brand/mezza-tobacco/ （紹介サイト） |
| DEUS | `deus.png` | **登録済み**  |
| KRAKEN | `kraken.png` | **登録済み** https://htreviews.org/tobaccos/kraken （紹介サイト） |
| Bonche | `bonche.png` | **登録済み** https://thehookahlab.com/products/bonche-coffee-hookah-shisha-flavor （販売店） |

## 概要の主な出典

- 2026-12-24の再詳細化（250〜450文字）: 各ブランドの https://smokedex.info/en/shisha/brand/ のページ , https://korodo.tr/en/ , https://chabacco.us/ , https://debajtobacco.com/ , https://www.khaleejtobacco.com/ , https://hookahbattle.com/en/brand/mezza-tobacco/ , https://hookahbattle.com/en/brand/oduman/
- Jibiar: https://www.jibiartobacco.com/ , https://smokedex.info/en/shisha/brand/jibiar , https://htreviews.org/tobaccos/jibiar
- FRU+TAS: https://fru-tas.com/ , https://foods-ch.infomart.co.jp/news/229809 , https://nexia-kichijoji.com/blog/2026-10-26-frutas-shisha-flavor-kaisetsu/
- Trifecta: https://trifectatobacco.com/ , https://www.hookahvault.com/blogs/the-flavor-lab/the-best-trifecta-flavors , https://www.texashookah.com/trifecta-shisha-250g.html , https://smokedex.info/en/shisha/brand/trifecta
- Bang Bang: https://htreviews.org/tobaccos/bang-bang , https://smokedex.info/en/shisha/brand/bang-bang （葉の種類は記載がなく、強さが中〜軽めのためブロンドとした）
- Azure: https://www.azuretobacco.com/ , https://help.hookah-shisha.com/portal/en/kb/articles/what-is-the-difference-between-azure-gold-and-azure-black
- tombacco Black Line: https://tombacco.co.id/blackline-new/
- 2026-12-24の詳細化: https://korodo.tr/en/ , https://www.khaleejtobacco.com/ , https://debajtobacco.com/ , https://www.shishavirus.com/product-category/shisha-flavours/malaki-tobacco/ （MALAKIをレバノンのブランドと紹介） , https://www.thehookah.com/collections/malaiki （UAE風と紹介） , https://smokedex.info/en/shisha/brand/mazaya （ほか/darkside /kismet-noir /bonche /dozaj） , https://www.el-badia.com/en/125-oduman , https://hookahbattle.com/en/brand/mezza-tobacco/ , https://iconhookah.com/products/kraken-cigar-for-hookah-strong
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
