//! 台帳ごとの統計。グラフはHTMLとCSSだけで描く（値は必ず数字でも表示する）。
use crate::access::Viewer;
use crate::error::AppError;
use crate::ledger::LedgerOption;
use crate::models::{remaining_band, FlavorKind};
use crate::state::AppState;
use crate::taste_category;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use std::collections::{HashMap, HashSet};

pub fn router() -> Router<AppState> {
    Router::new().route("/stats", get(show))
}

const TOP_BRANDS: usize = 10;

struct Bar {
    label: String,
    count: usize,
    /// 棒の長さ(%)。一番多い項目が100。
    width: f64,
    /// 全体に占める割合(%)。
    share: f64,
    /// 押すと、その条件で絞り込んだ一覧を開く。
    href: Option<String>,
}

/// `total`は割合の分母。
fn bars(items: Vec<(String, usize, Option<String>)>, total: usize) -> Vec<Bar> {
    let max = items.iter().map(|i| i.1).max().unwrap_or(0).max(1) as f64;
    items
        .into_iter()
        .map(|(label, count, href)| Bar {
            label,
            count,
            width: count as f64 / max * 100.0,
            share: count as f64 / total.max(1) as f64 * 100.0,
            href,
        })
        .collect()
}

struct CrossCell {
    count: usize,
    /// 色の濃さ(0〜1)。
    level: f64,
}

struct CrossRow {
    label: String,
    cells: Vec<CrossCell>,
}

#[derive(sqlx::FromRow)]
struct Month {
    /// `YYYY-MM`
    month: String,
    added: i64,
    made: i64,
}

struct MonthColumn {
    label: String,
    month: String,
    count: i64,
    height: f64,
}

fn month_columns(months: &[Month], count: impl Fn(&Month) -> i64) -> Vec<MonthColumn> {
    let max = months.iter().map(&count).max().unwrap_or(0).max(1) as f64;
    months
        .iter()
        .map(|m| MonthColumn {
            label: format!("{}月", m.month[5..].trim_start_matches('0')),
            month: m.month.clone(),
            count: count(m),
            height: count(m) as f64 / max * 100.0,
        })
        .collect()
}

#[derive(sqlx::FromRow)]
struct Flavor {
    id: i64,
    flavor_kind: String,
    remaining_percent: f64,
    capacity_grams: Option<f64>,
    brand_id: i64,
    brand_name: String,
    region: Option<String>,
    avg_rating: Option<f64>,
}

#[derive(Template, WebTemplate)]
#[template(path = "stats.html")]
struct StatsTemplate {
    viewer: Viewer,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
    brand_count: i64,
    flavor_count: usize,
    mix_count: i64,
    make_count: i64,
    avg_remaining: i64,
    remaining_grams: i64,
    grams_flavor_count: usize,
    kind_bars: Vec<Bar>,
    taste_bars: Vec<Bar>,
    cross_labels: Vec<&'static str>,
    cross_rows: Vec<CrossRow>,
    stock_high: usize,
    stock_mid: usize,
    stock_low: usize,
    brand_bars: Vec<Bar>,
    other_brand_count: usize,
    region_bars: Vec<Bar>,
    rating_bars: Vec<Bar>,
    rated_count: usize,
    added_columns: Vec<MonthColumn>,
    made_columns: Vec<MonthColumn>,
}

pub(super) async fn show(
    viewer: Viewer,
    State(state): State<AppState>,
) -> Result<Response, AppError> {
    let ledger_id = viewer.ledger.id;
    let flavors: Vec<Flavor> = sqlx::query_as(
        "SELECT f.id, f.flavor_kind, f.remaining_percent, f.capacity_grams,
                b.id AS brand_id, b.name AS brand_name, b.region,
                (SELECT AVG(rating) FROM flavor_ratings WHERE flavor_id = f.id) AS avg_rating
         FROM flavors f JOIN brands b ON b.id = f.brand_id WHERE f.ledger_id = ?",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await?;
    // 共有画面では、非公開のミックスを数にも含めない。
    let (brand_count, mix_count, make_count): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM brands WHERE ledger_id = ?1),
                (SELECT COUNT(*) FROM mixes WHERE ledger_id = ?1 AND (?2 OR is_public = 1)),
                (SELECT COUNT(*) FROM mix_make_logs l JOIN mixes m ON m.id = l.mix_id
                 WHERE m.ledger_id = ?1 AND (?2 OR m.is_public = 1))",
    )
    .bind(ledger_id)
    .bind(viewer.can_edit())
    .fetch_one(&state.db)
    .await?;
    let months: Vec<Month> = sqlx::query_as(
        "WITH RECURSIVE n(i) AS (SELECT 11 UNION ALL SELECT i - 1 FROM n WHERE i > 0),
         months(month) AS (
           SELECT strftime('%Y-%m', 'now', '+9 hours', 'start of month', '-' || i || ' months') FROM n)
         SELECT month,
                (SELECT COUNT(*) FROM flavors
                 WHERE ledger_id = ?1 AND strftime('%Y-%m', created_at, '+9 hours') = month) AS added,
                (SELECT COUNT(*) FROM mix_make_logs l JOIN mixes m ON m.id = l.mix_id
                 WHERE m.ledger_id = ?1 AND (?2 OR m.is_public = 1)
                   AND strftime('%Y-%m', l.made_on) = month) AS made
         FROM months ORDER BY month",
    )
    .bind(ledger_id)
    .bind(viewer.can_edit())
    .fetch_all(&state.db)
    .await?;
    let tags: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT ft.flavor_id, ft.taste_category_id FROM flavor_taste_categories ft
         JOIN flavors f ON f.id = ft.flavor_id WHERE f.ledger_id = ?",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await?;
    let tastes = taste_category::list_for_ledger(&state, ledger_id).await?;

    let total = flavors.len();
    let kinds = FlavorKind::all();
    let kind_bars = bars(
        kinds
            .iter()
            .map(|k| {
                let count = flavors
                    .iter()
                    .filter(|f| f.flavor_kind == k.as_str())
                    .count();
                let href = viewer.filter_url("/flavors", "kind", k.as_str());
                (k.label_ja().to_string(), count, Some(href))
            })
            .collect(),
        total,
    );

    let kind_of: HashMap<i64, &str> = flavors
        .iter()
        .map(|f| (f.id, f.flavor_kind.as_str()))
        .collect();
    let mut taste_items: Vec<_> = tastes
        .iter()
        .map(|t| {
            let count = tags.iter().filter(|(_, tag)| *tag == t.id).count();
            let href = viewer.filter_url("/flavors", "taste_category_id", t.id);
            (t.name.clone(), count, Some(href))
        })
        .collect();
    taste_items.sort_by_key(|(_, count, _)| std::cmp::Reverse(*count));
    let tagged: HashSet<i64> = tags.iter().map(|(flavor, _)| *flavor).collect();
    if tagged.len() < total {
        taste_items.push(("未設定".to_string(), total - tagged.len(), None));
    }

    let counts: Vec<(String, Vec<usize>)> = tastes
        .iter()
        .map(|t| {
            let row = kinds
                .iter()
                .map(|k| {
                    tags.iter()
                        .filter(|(flavor, tag)| {
                            *tag == t.id && kind_of.get(flavor) == Some(&k.as_str())
                        })
                        .count()
                })
                .collect();
            (t.name.clone(), row)
        })
        .collect();
    let cross_max = counts
        .iter()
        .flat_map(|(_, row)| row)
        .max()
        .copied()
        .unwrap_or(0)
        .max(1);
    let cross_rows = if tags.is_empty() {
        Vec::new()
    } else {
        counts
            .into_iter()
            .map(|(label, row)| CrossRow {
                label,
                cells: row
                    .into_iter()
                    .map(|count| CrossCell {
                        count,
                        level: count as f64 / cross_max as f64,
                    })
                    .collect(),
            })
            .collect()
    };

    let mut brand_counts: HashMap<i64, (String, usize)> = HashMap::new();
    let mut region_counts: HashMap<String, usize> = HashMap::new();
    for f in &flavors {
        brand_counts
            .entry(f.brand_id)
            .or_insert_with(|| (f.brand_name.clone(), 0))
            .1 += 1;
        let region = f.region.clone().unwrap_or_else(|| "未設定".to_string());
        *region_counts.entry(region).or_default() += 1;
    }
    let mut brand_items: Vec<_> = brand_counts
        .into_iter()
        .map(|(id, (name, count))| {
            let href = viewer.filter_url("/flavors", "brand_id", id);
            (name, count, Some(href))
        })
        .collect();
    brand_items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let other_brand_count = brand_items.len().saturating_sub(TOP_BRANDS);
    brand_items.truncate(TOP_BRANDS);
    let mut region_items: Vec<_> = region_counts
        .into_iter()
        .map(|(region, count)| (region, count, None))
        .collect();
    region_items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let ratings: Vec<i64> = flavors
        .iter()
        .filter_map(|f| f.avg_rating)
        .map(|r| r.round() as i64)
        .collect();
    let rating_bars = bars(
        (1..=5)
            .rev()
            .map(|star| {
                let count = ratings.iter().filter(|r| **r == star).count();
                ("★".repeat(star as usize), count, None)
            })
            .collect(),
        ratings.len(),
    );

    let band_count = |band: &str| {
        flavors
            .iter()
            .filter(|f| remaining_band(f.remaining_percent) == band)
            .count()
    };
    let sum: f64 = flavors.iter().map(|f| f.remaining_percent).sum();
    let grams: Vec<f64> = flavors
        .iter()
        .filter_map(|f| Some(f.capacity_grams? * f.remaining_percent / 100.0))
        .collect();

    Ok(StatsTemplate {
        ledgers: viewer.ledgers(&state).await?,
        ledger_switch_redirect: "/stats",
        brand_count,
        flavor_count: total,
        mix_count,
        make_count,
        avg_remaining: (sum / total.max(1) as f64).round() as i64,
        remaining_grams: grams.iter().sum::<f64>().round() as i64,
        grams_flavor_count: grams.len(),
        kind_bars,
        taste_bars: bars(taste_items, total),
        cross_labels: kinds.iter().map(|k| k.label_ja()).collect(),
        cross_rows,
        stock_high: band_count("high"),
        stock_mid: band_count("mid"),
        stock_low: band_count("low"),
        brand_bars: bars(brand_items, total),
        other_brand_count,
        region_bars: bars(region_items, total),
        rated_count: ratings.len(),
        rating_bars,
        added_columns: month_columns(&months, |m| m.added),
        made_columns: month_columns(&months, |m| m.made),
        viewer,
    }
    .into_response())
}
