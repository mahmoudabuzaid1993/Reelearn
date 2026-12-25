//! Series: ordered sets of reels. Admins build them; learners follow them with a progress bar.

use crate::auth::AuthUser;
use crate::dto::Page;
use crate::error::ApiError;
use crate::routes::{record_audit, Json, Path};
use crate::services::media::signed_url;
use crate::state::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::Router;
use chrono::{DateTime, Utc};
use reelearn_db::repos::{reels, series as repo};
use reelearn_db::TenantTx;
use reelearn_domain::decision::ReelFormat;
use reelearn_domain::ReelStatus;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MAX_SERIES_REELS: usize = 30;

pub fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/admin/series", get(list).post(create))
        .route(
            "/admin/series/{series_id}",
            get(detail).patch(patch).delete(remove),
        )
        .route("/admin/series/{series_id}/reels", put(set_reels))
}

pub fn learner_routes() -> Router<AppState> {
    Router::new()
        .route("/me/series", get(my_list))
        .route("/me/series/{series_id}", get(my_detail))
}

#[derive(Debug, Serialize)]
pub struct SeriesReel {
    pub reel_id: Uuid,
    pub position: i16,
    pub title: String,
    pub status: ReelStatus,
    pub format: ReelFormat,
    pub duration_ms: Option<i32>,
    pub thumbnail_url: Option<String>,
    pub topic_name: String,
}

#[derive(Debug, Serialize)]
pub struct Series {
    pub id: Uuid,
    pub title: String,
    pub title_ar: Option<String>,
    pub description: Option<String>,
    pub status: String,
    pub reel_count: i64,
    /// Learners see only the published reels of a series.
    pub published_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Present on the detail endpoints.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reels: Option<Vec<SeriesReel>>,
}

fn view(r: &repo::SeriesRow, reels: Option<Vec<SeriesReel>>) -> Series {
    Series {
        id: r.id,
        title: r.title.clone(),
        title_ar: r.title_ar.clone(),
        description: r.description.clone(),
        status: r.status.clone(),
        reel_count: r.reel_count,
        published_count: r.published_count,
        created_at: r.created_at,
        updated_at: r.updated_at,
        reels,
    }
}

async fn full(state: &AppState, tx: &mut TenantTx, id: Uuid) -> Result<Series, ApiError> {
    let row = repo::find(tx.conn(), id)
        .await?
        .ok_or_else(|| ApiError::NotFound("series not found".into()))?;
    let mut items = Vec::new();
    for i in repo::items(tx.conn(), id).await? {
        items.push(SeriesReel {
            reel_id: i.reel_id,
            position: i.position,
            title: i.title,
            status: i.status,
            format: ReelFormat::parse(&i.format).unwrap_or_default(),
            duration_ms: i.duration_ms,
            thumbnail_url: signed_url(state, i.thumbnail_key.as_deref()).await,
            topic_name: i.topic_name,
        });
    }
    Ok(view(&row, Some(items)))
}

async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Page<Series>>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let rows = repo::list(tx.conn()).await?;
    tx.commit().await?;
    Ok(Json(Page {
        items: rows.iter().map(|r| view(r, None)).collect(),
        next_cursor: None,
    }))
}

#[derive(Debug, Deserialize)]
struct SeriesCreate {
    title: String,
    title_ar: Option<String>,
    description: Option<String>,
    #[serde(default)]
    reel_ids: Vec<Uuid>,
}

fn clean_title(title: &str) -> Result<String, ApiError> {
    let t = title.trim();
    if t.is_empty() || t.chars().count() > 120 {
        return Err(ApiError::field("title", "must be 1 to 120 characters"));
    }
    Ok(t.to_string())
}

fn clean_opt(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Reels of this company, each once, at most `MAX_SERIES_REELS`.
async fn check_reels(tx: &mut TenantTx, ids: &[Uuid]) -> Result<(), ApiError> {
    if ids.len() > MAX_SERIES_REELS {
        return Err(ApiError::field(
            "reel_ids",
            &format!("a series holds at most {MAX_SERIES_REELS} reels"),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if !ids.iter().all(|id| seen.insert(*id)) {
        return Err(ApiError::field(
            "reel_ids",
            "a reel can be in a series once",
        ));
    }
    let found = reels::existing_ids(tx.conn(), ids).await?;
    if found.len() != ids.len() {
        return Err(ApiError::field(
            "reel_ids",
            "contains a reel that does not exist",
        ));
    }
    Ok(())
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<SeriesCreate>,
) -> Result<(StatusCode, Json<Series>), ApiError> {
    let title = clean_title(&body.title)?;
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    check_reels(&mut tx, &body.reel_ids).await?;
    let row = repo::create(
        tx.conn(),
        auth.tenant_id,
        &title,
        clean_opt(body.title_ar).as_deref(),
        clean_opt(body.description).as_deref(),
        Some(auth.user_id),
    )
    .await?;
    if !body.reel_ids.is_empty() {
        repo::set_items(tx.conn(), auth.tenant_id, row.id, &body.reel_ids).await?;
    }
    record_audit(
        &mut tx,
        auth.user_id,
        "series.create",
        "series",
        Some(row.id),
        None,
    )
    .await?;
    let out = full(&state, &mut tx, row.id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(out)))
}

async fn detail(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(series_id): Path<Uuid>,
) -> Result<Json<Series>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let out = full(&state, &mut tx, series_id).await?;
    tx.commit().await?;
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct SeriesPatch {
    title: Option<String>,
    /// An empty string clears it.
    title_ar: Option<String>,
    description: Option<String>,
    status: Option<String>,
}

async fn patch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(series_id): Path<Uuid>,
    Json(body): Json<SeriesPatch>,
) -> Result<Json<Series>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let before = repo::find(tx.conn(), series_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("series not found".into()))?;
    if let Some(s) = body.status.as_deref() {
        if !["draft", "published", "archived"].contains(&s) {
            return Err(ApiError::field(
                "status",
                "must be draft, published or archived",
            ));
        }
        // A series is a path: one reel is not one, and learners see only published reels.
        if s == "published" && before.published_count < 2 {
            return Err(ApiError::Conflict(
                "a series needs at least two published reels before it can be published".into(),
            ));
        }
    }
    let title = body.title.as_deref().map(clean_title).transpose()?;
    repo::update(
        tx.conn(),
        series_id,
        repo::SeriesPatch {
            title,
            title_ar: body.title_ar.map(|v| clean_opt(Some(v))),
            description: body.description.map(|v| clean_opt(Some(v))),
            status: body.status.clone(),
        },
    )
    .await?;
    if body.status.as_deref().is_some_and(|s| s != before.status) {
        record_audit(
            &mut tx,
            auth.user_id,
            "series.status",
            "series",
            Some(series_id),
            Some(serde_json::json!({ "before": before.status, "after": body.status })),
        )
        .await?;
    }
    let out = full(&state, &mut tx, series_id).await?;
    tx.commit().await?;
    Ok(Json(out))
}

#[derive(Debug, Deserialize)]
struct SeriesReelsBody {
    reel_ids: Vec<Uuid>,
}

async fn set_reels(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(series_id): Path<Uuid>,
    Json(body): Json<SeriesReelsBody>,
) -> Result<Json<Series>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    repo::find(tx.conn(), series_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("series not found".into()))?;
    check_reels(&mut tx, &body.reel_ids).await?;
    repo::set_items(tx.conn(), auth.tenant_id, series_id, &body.reel_ids).await?;
    let after = repo::get(tx.conn(), series_id).await?;
    // Taking reels out must not leave a published series with less than a path.
    if after.status == "published" && after.published_count < 2 {
        return Err(ApiError::Conflict(
            "a published series needs at least two published reels; unpublish it first".into(),
        ));
    }
    let out = full(&state, &mut tx, series_id).await?;
    tx.commit().await?;
    Ok(Json(out))
}

async fn remove(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(series_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    repo::find(tx.conn(), series_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("series not found".into()))?;
    repo::delete(tx.conn(), series_id).await?;
    record_audit(
        &mut tx,
        auth.user_id,
        "series.delete",
        "series",
        Some(series_id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- learner side

#[derive(Debug, Serialize)]
pub struct MySeriesReel {
    pub reel_id: Uuid,
    pub position: i16,
    pub title: String,
    pub format: ReelFormat,
    pub duration_ms: i32,
    pub thumbnail_url: Option<String>,
    pub done: bool,
}

#[derive(Debug, Serialize)]
pub struct MySeries {
    pub id: Uuid,
    pub title: String,
    pub title_ar: Option<String>,
    pub description: Option<String>,
    pub total: i64,
    pub done: i64,
    /// The first reel not finished yet; null once the series is complete.
    pub next_reel_id: Option<Uuid>,
    pub cover_url: Option<String>,
    pub minutes: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reels: Option<Vec<MySeriesReel>>,
}

async fn my_view(
    state: &AppState,
    r: &repo::LearnerSeriesRow,
    reels: Option<Vec<MySeriesReel>>,
) -> MySeries {
    MySeries {
        id: r.id,
        title: r.title.clone(),
        title_ar: r.title_ar.clone(),
        description: r.description.clone(),
        total: r.total,
        done: r.done,
        next_reel_id: r.next_reel_id,
        cover_url: signed_url(state, r.cover_key.as_deref()).await,
        minutes: ((r.total_ms + 59_999) / 60_000).max(1),
        reels,
    }
}

async fn my_list(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Page<MySeries>>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let rows = repo::learner_list(tx.conn(), auth.user_id).await?;
    tx.commit().await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows.iter().filter(|r| r.total >= 2) {
        items.push(my_view(&state, r, None).await);
    }
    Ok(Json(Page {
        items,
        next_cursor: None,
    }))
}

async fn my_detail(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(series_id): Path<Uuid>,
) -> Result<Json<MySeries>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let row = repo::learner_get(tx.conn(), auth.user_id, series_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("series not found".into()))?;
    let rows = repo::learner_items(tx.conn(), auth.user_id, series_id).await?;
    tx.commit().await?;
    let mut reels = Vec::with_capacity(rows.len());
    for i in rows {
        reels.push(MySeriesReel {
            reel_id: i.reel_id,
            position: i.position,
            title: i.title,
            format: ReelFormat::parse(&i.format).unwrap_or_default(),
            duration_ms: i.duration_ms.unwrap_or(30_000),
            thumbnail_url: signed_url(&state, i.thumbnail_key.as_deref()).await,
            done: i.done,
        });
    }
    Ok(Json(my_view(&state, &row, Some(reels)).await))
}
