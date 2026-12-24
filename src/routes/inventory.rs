use crate::access;
use crate::auth::CurrentUser;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, remaining_band, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use sqlx::AssertSqlSafe;
use tower_sessions::Session;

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
    #[serde(default, deserialize_with = "empty_string_as_none")]
    user_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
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
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    rows: Vec<InventoryRow>,
    q: String,
    kind_options: Vec<KindOption>,
    brand_options: Vec<BrandFilterOption>,
    sort_links: Vec<SortLink>,
    owner_display_name: Option<String>,
    target_user_id: i64,
    target_ledger_id: i64,
    ledgers: Vec<LedgerOption>,
    is_own: bool,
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

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<InventoryQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;
    if !access::can_view(&session, &state, current_user.id, target_user_id).await {
        return Redirect::to("/").into_response();
    }
    let target_ledger_id =
        ledger::resolve_target_ledger_id(&session, &state, target_user_id, is_own, query.ledger_id)
            .await;
    let ledgers = ledger::ledger_options(&state, target_user_id, target_ledger_id).await;

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let kind_filter = query.kind.trim().to_string();

    let dir = if query.dir == "desc" { "DESC" } else { "ASC" };
    let column = sort_column(&query.sort);
    let order_by = format!("{column} {dir}, f.name ASC");

    // 埋め込むのは`sort_column`と`dir`の固定文字列だけ。入力値はすべてbindで渡す。
    let sql = format!(
        "SELECT f.id, f.name, b.name AS brand_name, f.flavor_kind, f.remaining_percent,
                (SELECT AVG(rating) FROM flavor_ratings WHERE flavor_id = f.id) AS avg_rating
         FROM flavors f
         JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
           AND (? = '' OR f.name LIKE ? OR b.name LIKE ? OR f.notes LIKE ?)
           AND (? = '' OR f.flavor_kind = ?)
           AND (? IS NULL OR f.brand_id = ?)
         ORDER BY {order_by}"
    );

    let rows = sqlx::query_as::<_, InventoryRow>(AssertSqlSafe(sql))
        .bind(target_ledger_id)
        .bind(&q_trim)
        .bind(&like)
        .bind(&like)
        .bind(&like)
        .bind(&kind_filter)
        .bind(&kind_filter)
        .bind(query.brand_id)
        .bind(query.brand_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: kind_filter == k.as_str(),
        })
        .collect();

    let brand_options = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(target_ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|b| BrandFilterOption {
        selected: Some(b.id) == query.brand_id,
        id: b.id,
        name: b.name,
    })
    .collect();

    let base_qs = format!(
        "q={}&kind={}&brand_id={}",
        urlencoding::encode(&query.q),
        urlencoding::encode(&kind_filter),
        query.brand_id.map(|v| v.to_string()).unwrap_or_default()
    );
    let user_qs = if is_own {
        String::new()
    } else {
        format!("&user_id={target_user_id}&ledger_id={target_ledger_id}")
    };

    let make_sort_link = |label: &'static str, key: &'static str| {
        let next_dir = if query.sort == key && dir == "ASC" {
            "desc"
        } else {
            "asc"
        };
        SortLink {
            label,
            href: format!("/inventory?{base_qs}&sort={key}&dir={next_dir}{user_qs}"),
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

    let owner_display_name = if is_own {
        None
    } else {
        sqlx::query_as::<_, (String,)>("SELECT display_name FROM users WHERE id = ?")
            .bind(target_user_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .map(|(n,)| n)
    };

    InventoryTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        rows,
        q: query.q,
        kind_options,
        brand_options,
        sort_links,
        owner_display_name,
        target_user_id,
        target_ledger_id,
        ledgers,
        is_own,
        ledger_switch_redirect: "/inventory",
    }
    .into_response()
}
