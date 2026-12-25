//! Series: ordered sets of reels with a start and an end ("First week in the store").

use crate::error::DbError;
use chrono::{DateTime, Utc};
use reelearn_domain::ReelStatus;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SeriesRow {
    pub id: Uuid,
    pub title: String,
    pub title_ar: Option<String>,
    pub description: Option<String>,
    pub status: String,
    pub reel_count: i64,
    pub published_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const SQL: &str = "SELECT s.id, s.title, s.title_ar, s.description, s.status,
    (SELECT count(*) FROM series_reels sr WHERE sr.series_id = s.id) AS reel_count,
    (SELECT count(*) FROM series_reels sr JOIN reels r ON r.id = sr.reel_id AND r.status = 'published' WHERE sr.series_id = s.id) AS published_count,
    s.created_at, s.updated_at
  FROM series s";

pub async fn list(conn: &mut PgConnection) -> Result<Vec<SeriesRow>, DbError> {
    Ok(sqlx::query_as::<_, SeriesRow>(&format!(
        "{SQL} WHERE s.status <> 'archived' ORDER BY s.created_at DESC, s.id DESC"
    ))
    .fetch_all(conn)
    .await?)
}

pub async fn find(conn: &mut PgConnection, id: Uuid) -> Result<Option<SeriesRow>, DbError> {
    Ok(
        sqlx::query_as::<_, SeriesRow>(&format!("{SQL} WHERE s.id = $1"))
            .bind(id)
            .fetch_optional(conn)
            .await?,
    )
}

pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<SeriesRow, DbError> {
    find(conn, id).await?.ok_or(DbError::NotFound("series"))
}

pub async fn create(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    title: &str,
    title_ar: Option<&str>,
    description: Option<&str>,
    created_by: Option<Uuid>,
) -> Result<SeriesRow, DbError> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO series (tenant_id, title, title_ar, description, created_by) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tenant_id)
    .bind(title)
    .bind(title_ar)
    .bind(description)
    .bind(created_by)
    .fetch_one(&mut *conn)
    .await?;
    get(conn, id).await
}

#[derive(Debug, Default)]
pub struct SeriesPatch {
    pub title: Option<String>,
    /// `Some(None)` clears the Arabic title.
    pub title_ar: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub status: Option<String>,
}

pub async fn update(
    conn: &mut PgConnection,
    id: Uuid,
    p: SeriesPatch,
) -> Result<SeriesRow, DbError> {
    sqlx::query(
        "UPDATE series SET title = coalesce($2, title),
           title_ar = CASE WHEN $3 THEN $4 ELSE title_ar END,
           description = CASE WHEN $5 THEN $6 ELSE description END,
           status = coalesce($7, status)
         WHERE id = $1",
    )
    .bind(id)
    .bind(p.title)
    .bind(p.title_ar.is_some())
    .bind(p.title_ar.flatten())
    .bind(p.description.is_some())
    .bind(p.description.flatten())
    .bind(p.status)
    .execute(&mut *conn)
    .await?;
    get(conn, id).await
}

pub async fn delete(conn: &mut PgConnection, id: Uuid) -> Result<(), DbError> {
    sqlx::query("DELETE FROM series WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SeriesReelRow {
    pub reel_id: Uuid,
    pub position: i16,
    pub title: String,
    pub status: ReelStatus,
    pub format: String,
    pub duration_ms: Option<i32>,
    pub thumbnail_key: Option<String>,
    pub topic_name: String,
}

pub async fn items(
    conn: &mut PgConnection,
    series_id: Uuid,
) -> Result<Vec<SeriesReelRow>, DbError> {
    Ok(sqlx::query_as::<_, SeriesReelRow>(
        "SELECT r.id AS reel_id, sr.position, r.title, r.status, r.format, r.duration_ms, r.thumbnail_key, t.name AS topic_name
         FROM series_reels sr JOIN reels r ON r.id = sr.reel_id JOIN topics t ON t.id = r.topic_id
         WHERE sr.series_id = $1 ORDER BY sr.position",
    )
    .bind(series_id)
    .fetch_all(conn)
    .await?)
}

/// Replace the series' reels, in the order given.
pub async fn set_items(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    series_id: Uuid,
    reel_ids: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM series_reels WHERE series_id = $1")
        .bind(series_id)
        .execute(&mut *conn)
        .await?;
    for (i, reel_id) in reel_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO series_reels (series_id, reel_id, tenant_id, position) VALUES ($1, $2, $3, $4)",
        )
        .bind(series_id)
        .bind(reel_id)
        .bind(tenant_id)
        .bind(i16::try_from(i).unwrap_or(i16::MAX))
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query("UPDATE series SET updated_at = now() WHERE id = $1")
        .bind(series_id)
        .execute(conn)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- learner side

/// A reel of a published series counts for a person unless it is limited to groups they are
/// not in. "Done" is a completed watch, whenever it happened.
const VISIBLE: &str = "r.status = 'published' AND (
      NOT EXISTS (SELECT 1 FROM reel_audiences ra WHERE ra.reel_id = r.id)
      OR EXISTS (SELECT 1 FROM reel_audiences ra JOIN group_members gm ON gm.group_id = ra.group_id AND gm.user_id = $1 WHERE ra.reel_id = r.id))";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LearnerSeriesRow {
    pub id: Uuid,
    pub title: String,
    pub title_ar: Option<String>,
    pub description: Option<String>,
    pub total: i64,
    pub done: i64,
    pub next_reel_id: Option<Uuid>,
    pub cover_key: Option<String>,
    pub total_ms: i64,
}

fn learner_sql(filter: &str) -> String {
    format!(
        "SELECT s.id, s.title, s.title_ar, s.description,
           count(*) AS total,
           count(*) FILTER (WHERE d.done) AS done,
           (array_agg(r.id ORDER BY sr.position) FILTER (WHERE NOT d.done))[1] AS next_reel_id,
           (array_agg(r.thumbnail_key ORDER BY sr.position) FILTER (WHERE r.thumbnail_key IS NOT NULL))[1] AS cover_key,
           sum(coalesce(r.duration_ms, 30000))::bigint AS total_ms
         FROM series s
         JOIN series_reels sr ON sr.series_id = s.id
         JOIN reels r ON r.id = sr.reel_id AND {VISIBLE}
         CROSS JOIN LATERAL (SELECT (EXISTS (SELECT 1 FROM watch_events w WHERE w.user_id = $1 AND w.reel_id = r.id AND w.completed) OR EXISTS (SELECT 1 FROM answers a WHERE a.user_id = $1 AND a.reel_id = r.id)) AS done) d
         WHERE s.status = 'published' {filter}
         GROUP BY s.id"
    )
}

/// Published series the person can follow: started ones first, finished ones last.
pub async fn learner_list(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<LearnerSeriesRow>, DbError> {
    Ok(sqlx::query_as::<_, LearnerSeriesRow>(&format!(
        "SELECT * FROM ({}) x ORDER BY (x.done > 0 AND x.done < x.total) DESC, (x.done >= x.total) ASC, x.id DESC",
        learner_sql("")
    ))
    .bind(user_id)
    .fetch_all(conn)
    .await?)
}

pub async fn learner_get(
    conn: &mut PgConnection,
    user_id: Uuid,
    series_id: Uuid,
) -> Result<Option<LearnerSeriesRow>, DbError> {
    Ok(
        sqlx::query_as::<_, LearnerSeriesRow>(&learner_sql("AND s.id = $2"))
            .bind(user_id)
            .bind(series_id)
            .fetch_optional(conn)
            .await?,
    )
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LearnerSeriesReelRow {
    pub reel_id: Uuid,
    pub position: i16,
    pub title: String,
    pub format: String,
    pub duration_ms: Option<i32>,
    pub thumbnail_key: Option<String>,
    pub done: bool,
}

pub async fn learner_items(
    conn: &mut PgConnection,
    user_id: Uuid,
    series_id: Uuid,
) -> Result<Vec<LearnerSeriesReelRow>, DbError> {
    Ok(sqlx::query_as::<_, LearnerSeriesReelRow>(&format!(
        "SELECT r.id AS reel_id, sr.position, r.title, r.format, r.duration_ms, r.thumbnail_key,
           (EXISTS (SELECT 1 FROM watch_events w WHERE w.user_id = $1 AND w.reel_id = r.id AND w.completed) OR EXISTS (SELECT 1 FROM answers a WHERE a.user_id = $1 AND a.reel_id = r.id)) AS done
         FROM series_reels sr JOIN reels r ON r.id = sr.reel_id AND {VISIBLE}
         JOIN series s ON s.id = sr.series_id AND s.status = 'published'
         WHERE sr.series_id = $2 ORDER BY sr.position"
    ))
    .bind(user_id)
    .bind(series_id)
    .fetch_all(conn)
    .await?)
}

/// The next unfinished part of every series the person has started: the ranker lifts these.
pub async fn next_in_started(conn: &mut PgConnection, user_id: Uuid) -> Result<Vec<Uuid>, DbError> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT x.next_reel_id FROM ({}) x WHERE x.done > 0 AND x.next_reel_id IS NOT NULL",
        learner_sql("")
    ))
    .bind(user_id)
    .fetch_all(conn)
    .await?)
}
