use crate::auth::CurrentUser;
use crate::ledger::{self, LedgerOption};
use crate::models::{empty_string_as_none, FlavorKind};
use crate::state::AppState;
use askama::Template;
use askama_axum::IntoResponse;
use axum::extract::{Multipart, Path, Query, State};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use tower_sessions::Session;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/mixes", get(list).post(create))
        .route("/mixes/new", get(new_form))
        .route("/mixes/:id", get(show))
        .route("/mixes/:id/rating", post(update_rating))
        .route("/mixes/:id/notes", post(update_notes))
        .route("/mixes/:id/visibility", post(update_visibility))
        .route("/mixes/:id/consume", post(consume))
        .route("/mixes/:id/comments", post(create_comment))
        .route(
            "/mixes/:id/comments/:comment_id/delete",
            post(delete_comment),
        )
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixListItem {
    id: i64,
    name: String,
    avg_rating: Option<f64>,
}

struct MixCard {
    id: i64,
    name: String,
    avg_rating: Option<f64>,
    thumbnails: Vec<Option<String>>,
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

#[derive(Debug, Deserialize)]
pub struct MixSearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    brand_id: Option<i64>,
    #[serde(default)]
    kind: String,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    user_id: Option<i64>,
    #[serde(default, deserialize_with = "empty_string_as_none")]
    ledger_id: Option<i64>,
}

#[derive(Template)]
#[template(path = "mixes_list.html")]
struct MixesListTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    mixes: Vec<MixCard>,
    q: String,
    brand_options: Vec<BrandFilterOption>,
    kind_options: Vec<KindOption>,
    owner_display_name: Option<String>,
    target_user_id: i64,
    target_ledger_id: i64,
    ledgers: Vec<LedgerOption>,
    is_own: bool,
    ledger_switch_redirect: &'static str,
}

async fn list(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    Query(query): Query<MixSearchQuery>,
) -> impl IntoResponse {
    let target_user_id = query.user_id.unwrap_or(current_user.id);
    let is_own = target_user_id == current_user.id;
    let target_ledger_id =
        ledger::resolve_target_ledger_id(&session, &state, target_user_id, is_own, query.ledger_id)
            .await;
    let ledgers = ledger::ledger_options(&state, target_user_id, target_ledger_id).await;

    let q_trim = query.q.trim().to_string();
    let like = format!("%{q_trim}%");
    let kind_filter = query.kind.trim().to_string();

    let mixes = sqlx::query_as::<_, MixListItem>(
        "SELECT DISTINCT m.id, m.name,
                (SELECT AVG(rating) FROM mix_ratings WHERE mix_id = m.id) AS avg_rating
         FROM mixes m
         WHERE m.ledger_id = ?
           AND (? = 1 OR m.is_public = 1)
           AND (? = '' OR m.name LIKE ? OR m.notes LIKE ? OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id JOIN brands b ON b.id = f.brand_id
                 WHERE mf.mix_id = m.id AND (f.name LIKE ? OR b.name LIKE ?)))
           AND (? IS NULL OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.brand_id = ?))
           AND (? = '' OR EXISTS (
                 SELECT 1 FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
                 WHERE mf.mix_id = m.id AND f.flavor_kind = ?))
         ORDER BY m.name",
    )
    .bind(target_ledger_id)
    .bind(is_own)
    .bind(&q_trim)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .bind(query.brand_id)
    .bind(query.brand_id)
    .bind(&kind_filter)
    .bind(&kind_filter)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut mix_cards = Vec::with_capacity(mixes.len());
    for mix in mixes {
        let thumbnails = sqlx::query_as::<_, (Option<String>,)>(
            "SELECT f.box_image_path FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
             WHERE mf.mix_id = ? ORDER BY f.name LIMIT 4",
        )
        .bind(mix.id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|(p,)| p)
        .collect();

        mix_cards.push(MixCard {
            id: mix.id,
            name: mix.name,
            avg_rating: mix.avg_rating,
            thumbnails,
        });
    }

    let brands = sqlx::query_as::<_, BrandRow>(
        "SELECT id, name FROM brands WHERE ledger_id = ? ORDER BY name",
    )
    .bind(target_ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let brand_options = brands
        .into_iter()
        .map(|b| BrandFilterOption {
            selected: Some(b.id) == query.brand_id,
            id: b.id,
            name: b.name,
        })
        .collect();

    let kind_options = FlavorKind::all()
        .into_iter()
        .map(|k| KindOption {
            value: k.as_str(),
            label: k.label_ja(),
            selected: kind_filter == k.as_str(),
        })
        .collect();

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

    MixesListTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        mixes: mix_cards,
        q: query.q,
        brand_options,
        kind_options,
        owner_display_name,
        target_user_id,
        target_ledger_id,
        ledgers,
        is_own,
        ledger_switch_redirect: "/mixes",
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct FlavorRow {
    id: i64,
    name: String,
    brand_name: String,
}

struct FlavorCheckOption {
    id: i64,
    name: String,
    brand_name: String,
}

#[derive(Template)]
#[template(path = "mix_new.html")]
struct MixNewTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    error: Option<String>,
    flavor_options: Vec<FlavorCheckOption>,
}

async fn load_flavor_options(state: &AppState, ledger_id: i64) -> Vec<FlavorCheckOption> {
    sqlx::query_as::<_, FlavorRow>(
        "SELECT f.id, f.name, b.name AS brand_name FROM flavors f JOIN brands b ON b.id = f.brand_id
         WHERE f.ledger_id = ? ORDER BY b.name, f.name",
    )
    .bind(ledger_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .map(|f| FlavorCheckOption {
        id: f.id,
        name: f.name,
        brand_name: f.brand_name,
    })
    .collect()
}

async fn new_form(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
) -> impl IntoResponse {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    MixNewTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        error: None,
        flavor_options: load_flavor_options(&state, ledger_id).await,
    }
}

async fn create(
    current_user: CurrentUser,
    State(state): State<AppState>,
    session: Session,
    mut multipart: Multipart,
) -> askama_axum::Response {
    let ledger_id = ledger::active_ledger_id(&session, &state, current_user.id).await;
    let mut name = String::new();
    let mut notes = String::new();
    let mut is_public = false;
    let mut flavor_ids: Vec<i64> = Vec::new();
    let mut ratios: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
    let mut grams: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(_) => break,
        };
        let field_name = field.name().map(|s| s.to_string());
        match field_name.as_deref() {
            Some("name") => name = field.text().await.unwrap_or_default(),
            Some("notes") => notes = field.text().await.unwrap_or_default(),
            Some("is_public") => is_public = true,
            Some("flavor_ids") => {
                if let Ok(text) = field.text().await {
                    if let Ok(id) = text.parse() {
                        flavor_ids.push(id);
                    }
                }
            }
            Some(other) if other.starts_with("ratio_") => {
                if let Some(id_str) = other.strip_prefix("ratio_") {
                    if let Ok(id) = id_str.parse::<i64>() {
                        if let Ok(text) = field.text().await {
                            if let Ok(ratio) = text.trim().parse::<f64>() {
                                ratios.insert(id, ratio);
                            }
                        }
                    }
                }
            }
            Some(other) if other.starts_with("grams_") => {
                if let Some(id_str) = other.strip_prefix("grams_") {
                    if let Ok(id) = id_str.parse::<i64>() {
                        if let Ok(text) = field.text().await {
                            if let Ok(g) = text.trim().parse::<f64>() {
                                grams.insert(id, g);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let name = name.trim().to_string();
    if name.is_empty() {
        return MixNewTemplate {
            display_name: current_user.display_name,
            current_user_id: current_user.id,
            current_user_avatar: current_user.avatar_image_path.clone(),
            error: Some("ミックス名を入力してください。".to_string()),
            flavor_options: load_flavor_options(&state, ledger_id).await,
        }
        .into_response();
    }
    if flavor_ids.is_empty() {
        return MixNewTemplate {
            display_name: current_user.display_name,
            current_user_id: current_user.id,
            current_user_avatar: current_user.avatar_image_path.clone(),
            error: Some("使用するフレーバーを1つ以上選択してください。".to_string()),
            flavor_options: load_flavor_options(&state, ledger_id).await,
        }
        .into_response();
    }

    let notes_opt = if notes.trim().is_empty() {
        None
    } else {
        Some(notes.trim().to_string())
    };

    let result = sqlx::query(
        "INSERT INTO mixes (owner_user_id, ledger_id, name, notes, is_public) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(current_user.id)
    .bind(ledger_id)
    .bind(&name)
    .bind(&notes_opt)
    .bind(is_public)
    .execute(&state.db)
    .await;

    let mix_id = match result {
        Ok(res) => res.last_insert_rowid(),
        Err(_) => {
            return MixNewTemplate {
                display_name: current_user.display_name,
                current_user_id: current_user.id,
                current_user_avatar: current_user.avatar_image_path.clone(),
                error: Some("同名のミックスが既に登録されています。".to_string()),
                flavor_options: load_flavor_options(&state, ledger_id).await,
            }
            .into_response()
        }
    };

    for flavor_id in flavor_ids {
        let ratio = ratios.get(&flavor_id).copied();
        let gram_amount = grams.get(&flavor_id).copied();
        let _ = sqlx::query(
            "INSERT OR IGNORE INTO mix_flavors (mix_id, flavor_id, ratio_percent, grams) VALUES (?, ?, ?, ?)",
        )
        .bind(mix_id)
        .bind(flavor_id)
        .bind(ratio)
        .bind(gram_amount)
        .execute(&state.db)
        .await;
    }

    Redirect::to(&format!("/mixes/{mix_id}")).into_response()
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixDetailRow {
    id: i64,
    owner_user_id: i64,
    name: String,
    notes: Option<String>,
    is_public: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct MixFlavorRow {
    id: i64,
    name: String,
    box_image_path: Option<String>,
    ratio_percent: Option<f64>,
    grams: Option<f64>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct CommentRow {
    id: i64,
    user_id: i64,
    display_name: String,
    body: String,
    visible_to_others: i64,
}

struct CommentView {
    id: i64,
    display_name: String,
    body: String,
    is_mine: bool,
    hidden_from_others: bool,
}

#[derive(Template)]
#[template(path = "mix_show.html")]
struct MixShowTemplate {
    display_name: String,
    current_user_id: i64,
    current_user_avatar: Option<String>,
    id: i64,
    name: String,
    owner_user_id: i64,
    notes: String,
    avg_rating: Option<f64>,
    rating_count: i64,
    avg_star_filled: [bool; 5],
    your_star_filled: [bool; 5],
    flavors: Vec<MixFlavorRow>,
    comments: Vec<CommentView>,
    is_owner: bool,
    is_public: bool,
}

async fn show(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let mix = sqlx::query_as::<_, MixDetailRow>(
        "SELECT id, owner_user_id, name, notes, is_public FROM mixes WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let Some(mix) = mix else {
        return Redirect::to("/mixes").into_response();
    };
    let is_owner = mix.owner_user_id == current_user.id;

    let flavors = sqlx::query_as::<_, MixFlavorRow>(
        "SELECT f.id, f.name, f.box_image_path, mf.ratio_percent, mf.grams
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
         WHERE mf.mix_id = ? ORDER BY f.name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let (avg_rating, rating_count): (Option<f64>, i64) =
        sqlx::query_as("SELECT AVG(rating), COUNT(*) FROM mix_ratings WHERE mix_id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await
            .unwrap_or((None, 0));

    let your_rating: Option<i64> = sqlx::query_as::<_, (i64,)>(
        "SELECT rating FROM mix_ratings WHERE mix_id = ? AND user_id = ?",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|(r,)| r);

    let avg_rounded = avg_rating.map(|v| v.round() as i64).unwrap_or(0);
    let mut avg_star_filled = [false; 5];
    for (i, filled) in avg_star_filled.iter_mut().enumerate() {
        *filled = (i as i64) < avg_rounded;
    }
    let your_rating_value = your_rating.unwrap_or(0);
    let mut your_star_filled = [false; 5];
    for (i, filled) in your_star_filled.iter_mut().enumerate() {
        *filled = (i as i64) < your_rating_value;
    }

    let comment_rows = sqlx::query_as::<_, CommentRow>(
        "SELECT c.id, c.user_id, u.display_name, c.body, c.visible_to_others
         FROM mix_comments c JOIN users u ON u.id = c.user_id
         WHERE c.mix_id = ? AND (c.visible_to_others = 1 OR c.user_id = ?)
         ORDER BY c.created_at",
    )
    .bind(id)
    .bind(current_user.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let comments = comment_rows
        .into_iter()
        .map(|c| CommentView {
            id: c.id,
            display_name: c.display_name,
            body: c.body,
            is_mine: c.user_id == current_user.id,
            hidden_from_others: c.visible_to_others == 0,
        })
        .collect();

    MixShowTemplate {
        display_name: current_user.display_name,
        current_user_id: current_user.id,
        current_user_avatar: current_user.avatar_image_path.clone(),
        id: mix.id,
        name: mix.name,
        owner_user_id: mix.owner_user_id,
        notes: mix.notes.unwrap_or_default(),
        avg_rating,
        rating_count,
        avg_star_filled,
        your_star_filled,
        flavors,
        comments,
        is_owner,
        is_public: mix.is_public,
    }
    .into_response()
}

async fn ensure_owner(state: &AppState, id: i64, owner_user_id: i64) -> bool {
    sqlx::query_as::<_, (i64,)>("SELECT owner_user_id FROM mixes WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .map(|(o,)| o == owner_user_id)
        .unwrap_or(false)
}

#[derive(Deserialize)]
pub struct RatingForm {
    rating: i64,
}

async fn update_rating(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<RatingForm>,
) -> impl IntoResponse {
    if !(1..=5).contains(&form.rating) {
        return Redirect::to(&format!("/mixes/{id}"));
    }
    let _ = sqlx::query(
        "INSERT INTO mix_ratings (mix_id, user_id, rating) VALUES (?, ?, ?)
         ON CONFLICT(mix_id, user_id) DO UPDATE SET rating = excluded.rating, updated_at = datetime('now')",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(form.rating)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct NotesForm {
    notes: String,
}

async fn update_notes(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<NotesForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    let _ = sqlx::query("UPDATE mixes SET notes = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(form.notes)
        .bind(id)
        .execute(&state.db)
        .await;
    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct VisibilityForm {
    #[serde(default)]
    is_public: Option<String>,
}

async fn update_visibility(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<VisibilityForm>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }
    let _ =
        sqlx::query("UPDATE mixes SET is_public = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(form.is_public.is_some())
            .bind(id)
            .execute(&state.db)
            .await;
    Redirect::to(&format!("/mixes/{id}"))
}

/// 「作った」操作: レシピの各フレーバーのグラム数を、容量(capacity_grams)が
/// 設定されているフレーバーに限って在庫（remaining_percent）から差し引く。
async fn consume(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    if !ensure_owner(&state, id, current_user.id).await {
        return Redirect::to("/mixes");
    }

    let rows = sqlx::query_as::<_, (i64, f64, Option<f64>, f64)>(
        "SELECT f.id, mf.grams, f.capacity_grams, f.remaining_percent
         FROM mix_flavors mf JOIN flavors f ON f.id = mf.flavor_id
         WHERE mf.mix_id = ? AND mf.grams IS NOT NULL",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for (flavor_id, used_grams, capacity_grams, remaining_percent) in rows {
        let Some(capacity) = capacity_grams else {
            continue;
        };
        if capacity <= 0.0 {
            continue;
        }
        let current_grams = capacity * remaining_percent / 100.0;
        let new_grams = (current_grams - used_grams).clamp(0.0, capacity);
        let new_percent = (new_grams / capacity) * 100.0;
        let _ = sqlx::query(
            "UPDATE flavors SET remaining_percent = ?, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(new_percent)
        .bind(flavor_id)
        .execute(&state.db)
        .await;
    }

    Redirect::to(&format!("/mixes/{id}"))
}

#[derive(Deserialize)]
pub struct CommentForm {
    body: String,
    #[serde(default)]
    visible_to_others: Option<String>,
}

async fn create_comment(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<CommentForm>,
) -> impl IntoResponse {
    let body = form.body.trim().to_string();
    if body.is_empty() {
        return Redirect::to(&format!("/mixes/{id}"));
    }
    let visible = form.visible_to_others.is_some();
    let _ = sqlx::query(
        "INSERT INTO mix_comments (mix_id, user_id, body, visible_to_others) VALUES (?, ?, ?, ?)",
    )
    .bind(id)
    .bind(current_user.id)
    .bind(&body)
    .bind(visible)
    .execute(&state.db)
    .await;
    Redirect::to(&format!("/mixes/{id}"))
}

async fn delete_comment(
    current_user: CurrentUser,
    State(state): State<AppState>,
    Path((id, comment_id)): Path<(i64, i64)>,
) -> impl IntoResponse {
    let _ = sqlx::query("DELETE FROM mix_comments WHERE id = ? AND mix_id = ? AND user_id = ?")
        .bind(comment_id)
        .bind(id)
        .bind(current_user.id)
        .execute(&state.db)
        .await;
    Redirect::to(&format!("/mixes/{id}"))
}
