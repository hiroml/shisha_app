use crate::access::Viewer;
use crate::error::AppError;
use crate::ledger::LedgerOption;
use crate::models::{empty_string_as_none, remaining_band, FlavorKind};
use crate::pricing::{price_row, PriceBook, PriceRow};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use sqlx::AssertSqlSafe;

pub fn router() -> Router<AppState> {
    Router::new().route("/inventory", get(show))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct InventoryRow {
    id: i64,
    name: String,
    brand_name: String,
    flavor_kind: String,
    remaining_percent: f64,
    avg_rating: Option<f64>,
    brand_id: i64,
    price_yen: Option<f64>,
    capacity_grams: Option<f64>,
    /// 1gあたりの単価。共有画面では出さない。
    #[sqlx(skip)]
    unit_price: Option<String>,
}

impl InventoryRow {
    fn kind_label(&self) -> &'static str {
        FlavorKind::from_str_opt(&self.flavor_kind)
            .map(|k| k.label_ja())
            .unwrap_or("-")
    }

    fn remaining_percent_rounded(&self) -> i64 {
        self.remaining_percent.round() as i64
    }

    fn remaining_band(&self) -> &'static str {
        remaining_band(self.remaining_percent)
    }
}

#[derive(Debug, Deserialize)]
pub struct InventoryQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    kind: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default = "default_sort")]
    sort: String,
    #[serde(default = "default_dir")]
    dir: String,
}

fn default_sort() -> String {
    "name".to_string()
}

fn default_dir() -> String {
    "asc".to_string()
}

struct SortLink {
    label: &'static str,
    href: String,
    active: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct BrandRow {
    id: i64,
    name: String,
}

struct BrandFilterOption {
    id: i64,
    name: String,
    selected: bool,
}

struct KindOption {
    value: &'static str,
    label: &'static str,
    selected: bool,
}

#[derive(Template, WebTemplate)]
#[template(path = "inventory.html")]
struct InventoryTemplate {
    viewer: Viewer,
    rows: Vec<InventoryRow>,
    price_rows: Vec<PriceRow>,
    q: String,
    kind_options: Vec<KindOption>,
    brand_options: Vec<BrandFilterOption>,
    sort_links: Vec<SortLink>,
    ledgers: Vec<LedgerOption>,
    ledger_switch_redirect: &'static str,
}

fn sort_column(sort: &str) -> &'static str {
    match sort {
        "brand" => "brand_name",
        "kind" => {
            "CASE flavor_kind WHEN 'blonde' THEN 1 WHEN 'dark' THEN 2 WHEN 'cigar' THEN 3 ELSE 4 END"
        }
        "remaining" => "remaining_percent",
        "rating" => "avg_rating",
        _ => "f.name",
    }
}

pub(super) async fn show(
    viewer: Viewer,
    State(state): State<AppState>,
    Query(query): Query<InventoryQuery>,
) -> Result<Response, AppError> {
    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let kind_filter = query.kind.trim().to_string();

    let dir = if query.dir == "desc" { "DESC" } else { "ASC" };
    let column = sort_column(&query.sort);
    let order_by = format!("{column} {dir}, f.name ASC");

    // 埋め込むのは`sort_column`と`dir`の固定文字列だけ。入力値はすべてbindで渡す。
    let sql = format!(
        "SELECT f.id, f.name, b.name AS brand_name, f.flavor_kind, f.remaining_percent,
                f.brand_id, f.price_yen, f.capacity_grams,
                (SELECT AVG(rating) FROM flavor_ratings WHERE flavor_id = f.id) AS avg_rating
         FROM flavors f
         JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
           AND (? = '' OR f.name LIKE ? OR b.name LIKE ? OR (? AND f.notes LIKE ?))
           AND (? = '' OR f.flavor_kind = ?)
           AND (? IS NULL OR f.brand_id = ?)
         ORDER BY {order_by}"
    );

    let mut rows = sqlx::query_as::<_, InventoryRow>(AssertSqlSafe(sql))
        .bind(viewer.ledger.id)
        .bind(&q_trim)
        .bind(&like)
        .bind(&like)
        .bind(viewer.logged_in())
        .bind(&like)
        .bind(&kind_filter)
        .bind(&kind_filter)
        .bind(query.brand_id)
        .bind(query.brand_id)
        .fetch_all(&state.db)
        .await?;

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: kind_filter == k.as_str(),
        })
        .collect();

    let brands = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(viewer.ledger.id)
    .fetch_all(&state.db)
    .await?;

    let mut price_rows = Vec::new();
    if viewer.can_edit() {
        let book = PriceBook::load(&state, viewer.ledger.id).await?;
        for row in &mut rows {
            row.unit_price = book
                .unit_price(row.brand_id, row.price_yen, row.capacity_grams)
                .map(|u| {
                    format!(
                        "{}{}",
                        if u.is_default { "約" } else { "" },
                        u.per_gram_text()
                    )
                });
        }
        price_rows = brands
            .iter()
            .filter_map(|b| price_row(&b.name, book.prices(b.id)))
            .collect();
    }

    let brand_options = brands
        .into_iter()
        .map(|b| BrandFilterOption {
            selected: Some(b.id) == query.brand_id,
            id: b.id,
            name: b.name,
        })
        .collect();

    let base_url = format!(
        "{}&brand_id={}",
        viewer.filter_url("/inventory", "q", &query.q),
        query.brand_id.map(|v| v.to_string()).unwrap_or_default()
    );

    let make_sort_link = |label: &'static str, key: &'static str| {
        let next_dir = if query.sort == key && dir == "ASC" {
            "desc"
        } else {
            "asc"
        };
        SortLink {
            label,
            href: format!(
                "{base_url}&kind={}&sort={key}&dir={next_dir}",
                urlencoding::encode(&kind_filter)
            ),
            active: query.sort == key,
        }
    };

    let sort_links = vec![
        make_sort_link("フレーバー名", "name"),
        make_sort_link("ブランド", "brand"),
        make_sort_link("種類", "kind"),
        make_sort_link("残量", "remaining"),
        make_sort_link("評価", "rating"),
    ];

    Ok(InventoryTemplate {
        ledgers: viewer.ledgers(&state).await?,
        viewer,
        rows,
        price_rows,
        q: query.q,
        kind_options,
        brand_options,
        sort_links,
        ledger_switch_redirect: "/inventory",
    }
    .into_response())
}
