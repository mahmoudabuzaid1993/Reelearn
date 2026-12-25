//! Ready-made topic packs. The platform operator snapshots published topics of one company
//! into a pack and decides who may install it; a company's admin installs it, which copies
//! the topics, reels, questions and series in as content awaiting the company's own review.

use crate::auth::AuthUser;
use crate::dto::Page;
use crate::error::ApiError;
use crate::routes::topics::slugify;
use crate::routes::{record_audit, Json, Path};
use crate::state::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::Router;
use chrono::{DateTime, Utc};
use reelearn_db::repos::{packs as repo, reels, series, topics};
use reelearn_db::TenantTx;
use reelearn_domain::{ExtractionStatus, ReelKind, ReelStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn platform_routes() -> Router<AppState> {
    Router::new()
        .route("/platform/packs", get(list_all).post(create))
        .route(
            "/platform/packs/{pack_id}",
            axum::routing::patch(patch).delete(remove),
        )
        .route("/platform/packs/{pack_id}/grants", put(set_grants))
}

pub fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/admin/packs", get(available))
        .route("/admin/packs/{pack_id}/install", post(install))
}

// ---------------------------------------------------------------- the snapshot

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct PackPayload {
    pub topics: Vec<PackTopic>,
    #[serde(default)]
    pub series: Vec<PackSeries>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackTopic {
    pub name: String,
    pub name_ar: Option<String>,
    pub description: Option<String>,
    pub compliance_tag: Option<String>,
    pub reels: Vec<PackReel>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackReel {
    pub title: String,
    pub language: String,
    pub kind: ReelKind,
    #[serde(default)]
    pub format: String,
    pub script: Option<String>,
    pub source_citation: Option<String>,
    pub presenter: serde_json::Value,
    pub video_key: Option<String>,
    pub thumbnail_key: Option<String>,
    pub captions_key: Option<String>,
    pub duration_ms: Option<i32>,
    pub outcome_script: Option<String>,
    pub outcome_video_key: Option<String>,
    pub outcome_duration_ms: Option<i32>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub difficulty: Option<i16>,
    #[serde(default)]
    pub questions: Vec<PackQuestion>,
    #[serde(default)]
    pub variants: Vec<PackVariant>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackQuestion {
    pub language: String,
    pub prompt: String,
    pub options: serde_json::Value,
    pub correct_key: String,
    pub explanation: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackVariant {
    pub language: String,
    pub video_key: Option<String>,
    pub captions_key: Option<String>,
    pub audio_key: Option<String>,
    pub script: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PackSeries {
    pub title: String,
    pub title_ar: Option<String>,
    pub description: Option<String>,
    /// (topic index, reel index) into `topics`, in series order.
    pub reels: Vec<(usize, usize)>,
}

/// Snapshot the published reels of these topics. Recordings of the company's own people are
/// left out: their consent was given to their employer, not to other companies.
async fn snapshot(tx: &mut TenantTx, topic_ids: &[Uuid]) -> Result<PackPayload, ApiError> {
    let mut payload = PackPayload::default();
    let mut index: std::collections::HashMap<Uuid, (usize, usize)> = Default::default();
    for topic_id in topic_ids {
        let t = topics::get(tx.conn(), *topic_id).await?;
        let mut out = Vec::new();
        for r in reels::published_in_topic(tx.conn(), t.id).await? {
            if r.kind == ReelKind::SmeRecorded {
                continue;
            }
            let (tags, difficulty) = reels::features(tx.conn(), r.id).await?;
            let questions = reels::questions_for_reel(tx.conn(), r.id)
                .await?
                .into_iter()
                .map(|q| PackQuestion {
                    language: q.language,
                    prompt: q.prompt,
                    options: q.options,
                    correct_key: q.correct_key,
                    explanation: q.explanation,
                })
                .collect();
            let variants = reels::variants(tx.conn(), r.id)
                .await?
                .into_iter()
                .filter(|v| v.dub_status == ExtractionStatus::Done)
                .map(|v| PackVariant {
                    language: v.language,
                    video_key: v.video_key,
                    captions_key: v.captions_key,
                    audio_key: v.audio_key,
                    script: v.script,
                })
                .collect();
            index.insert(r.id, (payload.topics.len(), out.len()));
            out.push(PackReel {
                title: r.title,
                language: r.language,
                kind: r.kind,
                format: r.format,
                script: r.script,
                source_citation: r.source_citation,
                presenter: r.presenter,
                video_key: r.video_key,
                thumbnail_key: r.thumbnail_key,
                captions_key: r.captions_key,
                duration_ms: r.duration_ms,
                outcome_script: r.outcome_script,
                outcome_video_key: r.outcome_video_key,
                outcome_duration_ms: r.outcome_duration_ms,
                tags,
                difficulty,
                questions,
                variants,
            });
        }
        if !out.is_empty() {
            payload.topics.push(PackTopic {
                name: t.name,
                name_ar: t.name_ar,
                description: t.description,
                compliance_tag: t.compliance_tag,
                reels: out,
            });
        }
    }
    // A series travels with the pack when every one of its reels does.
    for s in series::list(tx.conn()).await? {
        if s.status != "published" {
            continue;
        }
        let items = series::items(tx.conn(), s.id).await?;
        let refs: Vec<(usize, usize)> = items
            .iter()
            .filter_map(|i| index.get(&i.reel_id).copied())
            .collect();
        if refs.len() >= 2 && refs.len() == items.len() {
            payload.series.push(PackSeries {
                title: s.title,
                title_ar: s.title_ar,
                description: s.description,
                reels: refs,
            });
        }
    }
    Ok(payload)
}

// ---------------------------------------------------------------- platform operator

#[derive(Debug, Serialize)]
pub struct Pack {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub name_ar: Option<String>,
    pub description: Option<String>,
    pub languages: Vec<String>,
    pub topic_count: i32,
    pub reel_count: i32,
    pub status: String,
    pub open_to_all: bool,
    pub granted_to: Vec<Uuid>,
    pub installs: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn pack_view(r: repo::PackAdminRow) -> Pack {
    Pack {
        id: r.pack.id,
        slug: r.pack.slug,
        name: r.pack.name,
        name_ar: r.pack.name_ar,
        description: r.pack.description,
        languages: r.pack.languages,
        topic_count: r.pack.topic_count,
        reel_count: r.pack.reel_count,
        status: r.pack.status,
        open_to_all: r.pack.open_to_all,
        granted_to: r.granted_to,
        installs: r.installs,
        created_at: r.pack.created_at,
        updated_at: r.pack.updated_at,
    }
}

async fn list_all(State(state): State<AppState>) -> Result<Json<Page<Pack>>, ApiError> {
    let mut tx = state.db.admin_tx().await?;
    let rows = repo::list_admin(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(Page {
        items: rows.into_iter().map(pack_view).collect(),
        next_cursor: None,
    }))
}

#[derive(Debug, Deserialize)]
struct PackCreate {
    /// The company whose published topics become the pack.
    tenant_id: Uuid,
    topic_ids: Vec<Uuid>,
    name: String,
    slug: Option<String>,
    name_ar: Option<String>,
    description: Option<String>,
    #[serde(default)]
    open_to_all: bool,
}

async fn create(
    State(state): State<AppState>,
    Json(body): Json<PackCreate>,
) -> Result<(StatusCode, Json<Pack>), ApiError> {
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::field("name", "must be 1 to 120 characters"));
    }
    if body.topic_ids.is_empty() || body.topic_ids.len() > 20 {
        return Err(ApiError::field("topic_ids", "choose 1 to 20 topics"));
    }
    let slug = slugify(body.slug.as_deref().unwrap_or(name));
    if slug.len() < 2 {
        return Err(ApiError::field(
            "slug",
            "must be at least two letters or digits",
        ));
    }
    let mut src = state.db.tenant_tx(body.tenant_id).await?;
    let payload = snapshot(&mut src, &body.topic_ids).await?;
    src.commit().await?;
    let reel_count: usize = payload.topics.iter().map(|t| t.reels.len()).sum();
    if reel_count == 0 {
        return Err(ApiError::UnprocessableEntity(
            "these topics have no published reels to put in a pack".into(),
        ));
    }
    let mut languages: Vec<String> = payload
        .topics
        .iter()
        .flat_map(|t| t.reels.iter())
        .flat_map(|r| {
            std::iter::once(r.language.clone()).chain(r.variants.iter().map(|v| v.language.clone()))
        })
        .collect();
    languages.sort();
    languages.dedup();
    let mut tx = state.db.admin_tx().await?;
    let id = repo::create_admin(
        &mut tx,
        repo::NewPack {
            slug: &slug,
            name,
            name_ar: body
                .name_ar
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            description: body
                .description
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            languages: &languages,
            topic_count: i32::try_from(payload.topics.len()).unwrap_or(0),
            reel_count: i32::try_from(reel_count).unwrap_or(0),
            payload: &serde_json::to_value(&payload)?,
            open_to_all: body.open_to_all,
        },
    )
    .await
    .map_err(|e| match e {
        reelearn_db::DbError::Conflict(_) => {
            ApiError::Conflict("a pack with this slug exists".into())
        }
        other => other.into(),
    })?;
    let out = repo::get_admin(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(pack_view(out))))
}

#[derive(Debug, Deserialize)]
struct PackPatch {
    name: Option<String>,
    name_ar: Option<String>,
    description: Option<String>,
    status: Option<String>,
    open_to_all: Option<bool>,
}

async fn patch(
    State(state): State<AppState>,
    Path(pack_id): Path<Uuid>,
    Json(body): Json<PackPatch>,
) -> Result<Json<Pack>, ApiError> {
    if let Some(s) = body.status.as_deref() {
        if !["draft", "published", "retired"].contains(&s) {
            return Err(ApiError::field(
                "status",
                "must be draft, published or retired",
            ));
        }
    }
    if body.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return Err(ApiError::field("name", "cannot be empty"));
    }
    let mut tx = state.db.admin_tx().await?;
    repo::update_admin(
        &mut tx,
        pack_id,
        repo::PackPatch {
            name: body.name.map(|n| n.trim().to_string()),
            name_ar: body.name_ar,
            description: body.description,
            status: body.status,
            open_to_all: body.open_to_all,
        },
    )
    .await?;
    let out = repo::get_admin(&mut tx, pack_id).await?;
    tx.commit().await?;
    Ok(Json(pack_view(out)))
}

async fn remove(
    State(state): State<AppState>,
    Path(pack_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.admin_tx().await?;
    repo::get_admin(&mut tx, pack_id).await?;
    if !repo::delete_admin(&mut tx, pack_id).await? {
        return Err(ApiError::Conflict(
            "a company has installed this pack; retire it instead of deleting it".into(),
        ));
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct GrantsBody {
    tenant_ids: Vec<Uuid>,
}

async fn set_grants(
    State(state): State<AppState>,
    Path(pack_id): Path<Uuid>,
    Json(body): Json<GrantsBody>,
) -> Result<Json<Pack>, ApiError> {
    let mut tx = state.db.admin_tx().await?;
    repo::get_admin(&mut tx, pack_id).await?;
    repo::set_grants_admin(&mut tx, pack_id, &body.tenant_ids).await?;
    let out = repo::get_admin(&mut tx, pack_id).await?;
    tx.commit().await?;
    Ok(Json(pack_view(out)))
}

// ---------------------------------------------------------------- a company's admin

#[derive(Debug, Serialize)]
pub struct AvailablePack {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub name_ar: Option<String>,
    pub description: Option<String>,
    pub languages: Vec<String>,
    pub topic_count: i32,
    pub reel_count: i32,
    pub installed_at: Option<DateTime<Utc>>,
}

async fn available(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<Page<AvailablePack>>, ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    let rows = repo::available(tx.conn()).await?;
    tx.commit().await?;
    Ok(Json(Page {
        items: rows
            .into_iter()
            .map(|r| AvailablePack {
                id: r.pack.id,
                slug: r.pack.slug,
                name: r.pack.name,
                name_ar: r.pack.name_ar,
                description: r.pack.description,
                languages: r.pack.languages,
                topic_count: r.pack.topic_count,
                reel_count: r.pack.reel_count,
                installed_at: r.installed_at,
            })
            .collect(),
        next_cursor: None,
    }))
}

#[derive(Debug, Serialize)]
pub struct InstallResult {
    pub pack_id: Uuid,
    pub topics: i32,
    pub reels: i32,
    pub series: i32,
}

/// A slug this company does not use yet: `name`, then `name-2`, `name-3`…
async fn free_slug(tx: &mut TenantTx, name: &str) -> Result<String, ApiError> {
    let base = slugify(name);
    let base = if base.is_empty() {
        "topic".to_string()
    } else {
        base
    };
    let mut slug = base.clone();
    let mut n = 2;
    while topics::find_by_slug(tx.conn(), &slug).await?.is_some() {
        slug = format!("{base}-{n}");
        n += 1;
    }
    Ok(slug)
}

/// Copy the pack in. Reels arrive "in review": the company's L&D and subject expert approve
/// each one before anyone sees it, exactly as for reels it generated itself.
async fn install(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(pack_id): Path<Uuid>,
) -> Result<(StatusCode, Json<InstallResult>), ApiError> {
    let mut tx = state.db.tenant_tx(auth.tenant_id).await?;
    if repo::is_installed(tx.conn(), pack_id).await? {
        return Err(ApiError::Conflict("this pack is already installed".into()));
    }
    let (pack, payload) = repo::installable(tx.conn(), pack_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("pack not found".into()))?;
    let payload: PackPayload = serde_json::from_value(payload).map_err(|e| {
        ApiError::Internal(anyhow::anyhow!("pack {} is unreadable: {e}", pack.slug))
    })?;
    let tid = auth.tenant_id;
    let mut ids: Vec<Vec<Uuid>> = Vec::with_capacity(payload.topics.len());
    let mut reel_total = 0;
    for t in &payload.topics {
        let slug = free_slug(&mut tx, &t.name).await?;
        let topic = topics::create(
            tx.conn(),
            tid,
            topics::TopicWrite {
                slug: &slug,
                name: &t.name,
                name_ar: t.name_ar.as_deref(),
                description: t.description.as_deref(),
                compliance_tag: t.compliance_tag.as_deref(),
                // The company decides what is mandatory for its people.
                is_mandatory: false,
            },
        )
        .await?;
        let mut topic_ids = Vec::with_capacity(t.reels.len());
        for r in &t.reels {
            let format = if r.format == "decision" {
                "decision"
            } else {
                "lesson"
            };
            let created = reels::create(
                tx.conn(),
                tid,
                reels::NewReel {
                    topic_id: topic.id,
                    source_id: None,
                    generation_job_id: None,
                    kind: r.kind,
                    status: ReelStatus::InReview,
                    title: &r.title,
                    language: &r.language,
                    script: r.script.as_deref(),
                    source_citation: r.source_citation.as_deref(),
                    presenter: r.presenter.clone(),
                    video_key: r.video_key.as_deref(),
                    captions_key: r.captions_key.as_deref(),
                    thumbnail_key: r.thumbnail_key.as_deref(),
                    duration_ms: r.duration_ms,
                    compliance_tag: t.compliance_tag.as_deref(),
                    consent_confirmed: true,
                    created_by: auth.user_id,
                    format,
                },
            )
            .await?;
            if r.outcome_script.is_some() || r.outcome_video_key.is_some() {
                reels::update(
                    tx.conn(),
                    created.id,
                    reels::ReelUpdate {
                        outcome_script: r.outcome_script.clone(),
                        outcome_video_key: r.outcome_video_key.clone(),
                        outcome_duration_ms: r.outcome_duration_ms,
                        ..Default::default()
                    },
                )
                .await?;
            }
            reels::set_features(tx.conn(), created.id, &r.tags, r.difficulty).await?;
            for q in &r.questions {
                reels::upsert_question(
                    tx.conn(),
                    tid,
                    created.id,
                    &q.language,
                    &q.prompt,
                    &q.options,
                    &q.correct_key,
                    q.explanation.as_deref(),
                )
                .await?;
            }
            for v in &r.variants {
                reels::upsert_variant(
                    tx.conn(),
                    tid,
                    created.id,
                    &v.language,
                    v.video_key.as_deref(),
                    v.captions_key.as_deref(),
                    v.audio_key.as_deref(),
                    v.script.as_deref(),
                    ExtractionStatus::Done,
                )
                .await?;
            }
            topic_ids.push(created.id);
            reel_total += 1;
        }
        ids.push(topic_ids);
    }
    let mut series_total = 0;
    for s in &payload.series {
        let reel_ids: Vec<Uuid> = s
            .reels
            .iter()
            .filter_map(|(t, r)| ids.get(*t).and_then(|v| v.get(*r)).copied())
            .collect();
        if reel_ids.len() < 2 {
            continue;
        }
        let row = series::create(
            tx.conn(),
            tid,
            &s.title,
            s.title_ar.as_deref(),
            s.description.as_deref(),
            Some(auth.user_id),
        )
        .await?;
        series::set_items(tx.conn(), tid, row.id, &reel_ids).await?;
        series_total += 1;
    }
    let topic_total = i32::try_from(ids.len()).unwrap_or(0);
    repo::record_install(
        tx.conn(),
        tid,
        pack_id,
        auth.user_id,
        topic_total,
        reel_total,
    )
    .await?;
    record_audit(
        &mut tx,
        auth.user_id,
        "pack.install",
        "pack",
        Some(pack_id),
        Some(serde_json::json!({ "slug": pack.slug, "topics": topic_total, "reels": reel_total, "series": series_total })),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(InstallResult {
            pack_id,
            topics: topic_total,
            reels: reel_total,
            series: series_total,
        }),
    ))
}
