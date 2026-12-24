//! 1gあたりの単価と、ミックスの原価の計算。
use crate::brand_templates;
use crate::state::AppState;
use std::collections::HashMap;

/// 割合(%)だけのミックスで、目安を出すときの1回分の量。
pub const BOWL_GRAMS: f64 = 15.0;

/// 「何gでいくら」という価格の1件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub grams: f64,
    pub yen: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitPrice {
    /// 計算のもとにした価格。
    pub base: Price,
    /// 自分で入力した値段ではなく、ブランドの標準価格から求めた。
    pub is_default: bool,
}

impl UnitPrice {
    pub fn per_gram(&self) -> f64 {
        self.base.yen / self.base.grams
    }

    pub fn per_gram_text(&self) -> String {
        format!("{:.1}円", self.per_gram())
    }

    pub fn base_text(&self) -> String {
        price_text(&self.base)
    }
}

/// `1,750円`のような表記。
pub fn yen(value: f64) -> String {
    let digits = format!("{:.0}", value);
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            text.push(',');
        }
        text.push(c);
    }
    text + "円"
}

pub fn price_text(price: &Price) -> String {
    format!("{}g {}", price.grams, yen(price.yen))
}

/// 有名ブランドの既定の標準価格。該当するブランドがなければ空。
pub fn template_prices(brand_name: &str) -> Vec<Price> {
    brand_templates::find_by_name(brand_name)
        .map(|t| t.prices)
        .unwrap_or_default()
        .iter()
        .map(|&(grams, yen)| Price { grams, yen })
        .collect()
}

/// 台帳の全ブランドの標準価格。
pub struct PriceBook(HashMap<i64, Vec<Price>>);

impl PriceBook {
    pub async fn load(state: &AppState, ledger_id: i64) -> Result<Self, sqlx::Error> {
        let mut book: HashMap<i64, Vec<Price>> = HashMap::new();
        let custom: Vec<(i64, f64, f64)> = sqlx::query_as(
            "SELECT p.brand_id, p.grams, p.yen FROM brand_prices p
             JOIN brands b ON b.id = p.brand_id WHERE b.ledger_id = ? ORDER BY p.grams",
        )
        .bind(ledger_id)
        .fetch_all(&state.db)
        .await?;
        for (brand_id, grams, yen) in custom {
            book.entry(brand_id).or_default().push(Price { grams, yen });
        }
        let brands: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, name FROM brands WHERE ledger_id = ?")
                .bind(ledger_id)
                .fetch_all(&state.db)
                .await?;
        for (id, name) in brands {
            book.entry(id).or_insert_with(|| template_prices(&name));
        }
        Ok(Self(book))
    }

    pub fn prices(&self, brand_id: i64) -> &[Price] {
        self.0.get(&brand_id).map_or(&[], Vec::as_slice)
    }

    /// 自分で入力した値段があればそれを、なければブランドの標準価格を使う。
    /// 標準価格は内容量に一番近いサイズのもの。内容量が未入力なら、一番小さいサイズとみなす。
    pub fn unit_price(
        &self,
        brand_id: i64,
        price_yen: Option<f64>,
        capacity_grams: Option<f64>,
    ) -> Option<UnitPrice> {
        let capacity = capacity_grams.filter(|g| *g > 0.0);
        if let (Some(yen), Some(grams)) = (price_yen, capacity) {
            return Some(UnitPrice {
                base: Price { grams, yen },
                is_default: false,
            });
        }
        let distance = |p: &Price| (p.grams - capacity.unwrap_or(0.0)).abs();
        self.prices(brand_id)
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .map(|&base| UnitPrice {
                base,
                is_default: true,
            })
    }
}

/// ミックスに使うフレーバー1つ分の量と単価。
#[derive(Clone, Copy)]
pub struct Portion {
    pub ratio_percent: Option<f64>,
    pub grams: Option<f64>,
    pub unit: Option<UnitPrice>,
}

/// ミックスの原価。`costs`は`Portion`と同じ順で、計算できないものは`None`。
#[derive(Debug, PartialEq)]
pub struct MixCost {
    pub total: f64,
    /// 使用量(g)がなく、割合(%)と`BOWL_GRAMS`から出した目安。
    pub estimated: bool,
    pub costs: Vec<Option<f64>>,
}

impl MixCost {
    pub fn total_text(&self) -> String {
        yen(self.total)
    }

    pub fn missing_count(&self) -> usize {
        self.costs.iter().filter(|c| c.is_none()).count()
    }
}

/// 1つも計算できなければ`None`。
pub fn mix_cost(portions: &[Portion]) -> Option<MixCost> {
    let estimated = portions.iter().all(|p| p.grams.is_none());
    let ratio_sum: f64 = portions.iter().filter_map(|p| p.ratio_percent).sum();
    let costs: Vec<Option<f64>> = portions
        .iter()
        .map(|p| {
            let grams = if estimated {
                p.ratio_percent.map(|r| r / ratio_sum * BOWL_GRAMS)
            } else {
                p.grams
            };
            Some(grams? * p.unit?.per_gram())
        })
        .collect();
    if costs.iter().all(Option::is_none) {
        return None;
    }
    Some(MixCost {
        total: costs.iter().flatten().sum(),
        estimated,
        costs,
    })
}

/// 価格表の1行。
pub struct PriceRow {
    pub name: String,
    pub per_gram: String,
    /// 30g・50g・100g・200gの値段。
    pub cells: [String; 4],
}

/// 販売されているサイズはその価格、ほかは一番近いサイズの単価から出した目安にする。
pub fn price_row(name: &str, prices: &[Price]) -> Option<PriceRow> {
    let first = prices.first()?;
    let nearest = |grams: f64| {
        prices
            .iter()
            .min_by(|a, b| (a.grams - grams).abs().total_cmp(&(b.grams - grams).abs()))
            .unwrap_or(first)
    };
    Some(PriceRow {
        name: name.to_string(),
        per_gram: format!("{:.1}円", first.yen / first.grams),
        cells: [30.0, 50.0, 100.0, 200.0].map(|grams| {
            let price = nearest(grams);
            if price.grams == grams {
                yen(price.yen)
            } else {
                format!("約{}", yen(price.yen / price.grams * grams))
            }
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(prices: &[(f64, f64)]) -> PriceBook {
        let prices = prices
            .iter()
            .map(|&(grams, yen)| Price { grams, yen })
            .collect();
        PriceBook(HashMap::from([(1, prices)]))
    }

    #[test]
    fn unit_price_prefers_own_price_then_the_nearest_size() {
        let book = book(&[(100.0, 4000.0), (250.0, 9000.0)]);
        let per_gram = |price, capacity| book.unit_price(1, price, capacity).unwrap().per_gram();
        assert_eq!(per_gram(Some(3000.0), Some(100.0)), 30.0);
        assert_eq!(per_gram(None, Some(250.0)), 36.0);
        assert_eq!(per_gram(None, Some(120.0)), 40.0);
        assert_eq!(per_gram(None, None), 40.0);
        // 内容量がないと、入力した値段からは単価が出せない。
        assert_eq!(per_gram(Some(3000.0), None), 40.0);
        assert_eq!(book.unit_price(2, None, Some(50.0)), None);
    }

    #[test]
    fn mix_cost_uses_grams_or_falls_back_to_ratios() {
        let unit = book(&[(50.0, 1500.0)]).unit_price(1, None, None);
        let portion = |ratio_percent, grams, unit| Portion {
            ratio_percent,
            grams,
            unit,
        };
        let cost = mix_cost(&[
            portion(Some(50.0), Some(5.0), unit),
            portion(Some(50.0), None, unit),
        ]);
        let cost = cost.unwrap();
        assert_eq!((cost.total, cost.estimated), (150.0, false));
        assert_eq!(cost.missing_count(), 1);

        let cost = mix_cost(&[
            portion(Some(60.0), None, unit),
            portion(Some(20.0), None, unit),
        ]);
        let cost = cost.unwrap();
        assert!(cost.estimated && (cost.total - 450.0).abs() < 1e-6);
        assert_eq!(mix_cost(&[portion(None, None, unit)]), None);
        assert_eq!(mix_cost(&[portion(None, Some(5.0), None)]), None);
        assert_eq!(mix_cost(&[]), None);
    }

    #[test]
    fn price_table_marks_converted_sizes() {
        let prices = [(100.0, 4000.0), (250.0, 9000.0)].map(|(grams, yen)| Price { grams, yen });
        let row = price_row("Azure", &prices).unwrap();
        assert_eq!(row.per_gram, "40.0円");
        assert_eq!(
            row.cells,
            ["約1,200円", "約2,000円", "4,000円", "約7,200円"]
        );
        assert!(price_row("X", &[]).is_none());
    }

    #[test]
    fn yen_has_thousands_separators() {
        assert_eq!(yen(1750.0), "1,750円");
        assert_eq!(yen(999.6), "1,000円");
        assert_eq!(yen(12.3), "12円");
    }
}
