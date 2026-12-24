use crate::auth::CurrentUser;
use crate::ledger;
use crate::models::{remaining_band, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_web::WebTemplate;
use axum::extract::{Query, State};
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/requests", post(create_request))
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct RecentActivityRow {
    id: i64,
    name: String,
    updated_at: String,
    remaining_percent: f64,
}

impl RecentActivityRow {
    fn remaining_percent_rounded(&self) -> i64 {
        self.remaining_percent.round() as i64
    }

    fn remaining_band(&self) -> &'static str {
        remaining_band(self.remaining_percent)
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct UsageRow {
    id: i64,
    name: String,
    brand_name: String,
    box_image_path: Option<String>,
    mix_count: i64,
}

struct KindBar {
    label: &'static str,
    count: i64,
    width: f64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct TopFlavorRow {
    id: i64,
    name: String,
    brand_name: String,
    avg_rating: f64,
    rating_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct TopMixRow {
    id: i64,
    name: String,
    avg_rating: f64,
    rating_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct ChangelogRow {
    title: String,
    body: String,
    created_on: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "home.html")]
struct HomeTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    current_user_is_admin: bool,
    ledger_name: String,
    brand_count: i64,
    flavor_count: i64,
    mix_count: i64,
    low_stock_count: i64,
    recent_activity: Vec<RecentActivityRow>,
    mid_stock_count: i64,
    high_stock_count: i64,
    kind_bars: Vec<KindBar>,
    often_used: Vec<UsageRow>,
    unused: Vec<UsageRow>,
    top_flavors: Vec<TopFlavorRow>,
    top_mixes: Vec<TopMixRow>,
    changelog: Vec<ChangelogRow>,
    request_sent: bool,
}

#[derive(Debug, Deserialize)]
struct HomeQuery {
    #[serde(default)]
    sent: String,
}

async fn home(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<HomeQuery>,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let ledger_name = sqlx::query_as::<_, (String,)>("SELECT name FROM ledgers WHERE id = ?")
        .bind(ledger_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(n,)| n)
        .unwrap_or_default();

    let brand_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM brands WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let flavor_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM flavors WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let mix_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM mixes WHERE ledger_id = ?")
        .bind(ledger_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or((0,));
    let low_stock_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM flavors WHERE ledger_id = ? AND remaining_percent < 20",
    )
    .bind(ledger_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or((0,));

    let recent_activity = sqlx::query_as::<_, RecentActivityRow>(
        "SELECT id, name, strftime('%Y-%m-%d %H:%M', updated_at, '+9 hours') AS updated_at, remaining_percent FROM flavors
         WHERE ledger_id = ? ORDER BY updated_at DESC LIMIT 6",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    // 残量の区切りは models::remaining_band と同じ（20%未満 / 20〜50%未満 / 50%以上）。
    let mid_stock_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM flavors WHERE ledger_id = ? AND remaining_percent >= 20 AND remaining_percent < 50",
    )
    .bind(ledger_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or((0,));

    let kind_counts = sqlx::query_as::<_, (String, i64)>(
        "SELECT flavor_kind, COUNT(*) FROM flavors WHERE ledger_id = ? GROUP BY flavor_kind",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    let max_kind_count = kind_counts
        .iter()
        .map(|(_, c)| *c)
        .max()
        .unwrap_or(0)
        .max(1);
    let kind_bars = FlavorKind::all()
        .into_iter()
        .map(|k| {
            let count = kind_counts
                .iter()
                .find(|(name, _)| name == k.as_str())
                .map(|(_, c)| *c)
                .unwrap_or(0);
            KindBar {
                label: k.label_ja(),
                count,
                width: count as f64 / max_kind_count as f64 * 100.0,
            }
        })
        .collect();

    let often_used = sqlx::query_as::<_, UsageRow>(
        "SELECT f.id, f.name, b.name AS brand_name, f.box_image_path, COUNT(*) AS mix_count
         FROM flavors f JOIN brands b ON b.id = f.brand_id JOIN mix_flavors mf ON mf.flavor_id = f.id
         WHERE f.ledger_id = ?
         GROUP BY f.id ORDER BY mix_count DESC, f.name LIMIT 6",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let unused = sqlx::query_as::<_, UsageRow>(
        "SELECT f.id, f.name, b.name AS brand_name, f.box_image_path, 0 AS mix_count
         FROM flavors f JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
           AND NOT EXISTS (SELECT 1 FROM mix_flavors mf WHERE mf.flavor_id = f.id)
         ORDER BY f.created_at DESC, f.id DESC LIMIT 6",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let top_flavors = sqlx::query_as::<_, TopFlavorRow>(
        "SELECT f.id, f.name, b.name AS brand_name, AVG(fr.rating) AS avg_rating, COUNT(fr.rating) AS rating_count
         FROM flavors f
         JOIN flavor_ratings fr ON fr.flavor_id = f.id
         JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ?
         GROUP BY f.id
         ORDER BY avg_rating DESC, rating_count DESC
         LIMIT 5",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let top_mixes = sqlx::query_as::<_, TopMixRow>(
        "SELECT m.id, m.name, AVG(mr.rating) AS avg_rating, COUNT(mr.rating) AS rating_count
         FROM mixes m
         JOIN mix_ratings mr ON mr.mix_id = m.id
         WHERE m.ledger_id = ?
         GROUP BY m.id
         ORDER BY avg_rating DESC, rating_count DESC
         LIMIT 5",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let changelog = sqlx::query_as::<_, ChangelogRow>(
        "SELECT title, body, date(created_at, '+9 hours') AS created_on
         FROM changelog_entries ORDER BY id DESC LIMIT 10",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    HomeTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path,
        current_user_is_admin: current_user.is_admin,
        ledger_name,
        brand_count: brand_count.0,
        flavor_count: flavor_count.0,
        mix_count: mix_count.0,
        low_stock_count: low_stock_count.0,
        recent_activity,
        mid_stock_count: mid_stock_count.0,
        high_stock_count: flavor_count.0 - mid_stock_count.0 - low_stock_count.0,
        kind_bars,
        often_used,
        unused,
        top_flavors,
        top_mixes,
        changelog,
        request_sent: query.sent == "1",
    }
}

#[derive(Deserialize)]
struct RequestForm {
    body: String,
}

/// 要望の送信。管理者ダッシュボード(/admin)で確認できる。
async fn create_request(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Form(form): Form<RequestForm>,
) -> impl IntoResponse {
    let body = form.body.trim();
    if body.is_empty() {
        return Redirect::to("/");
    }
    let result = sqlx::query("INSERT INTO feature_requests (user_id, body) VALUES (?, ?)")
        .bind(current_user.id)
        .bind(body)
        .execute(&state.db)
        .await;
    match result {
        Ok(_) => Redirect::to("/?sent=1#requests"),
        Err(e) => {
            tracing::error!("saving feature request failed: {e}");
            Redirect::to("/")
        }
    }
}
