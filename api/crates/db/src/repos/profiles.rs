//! Counts behind a person's learning profile. Every query returns aggregates (per hour of the
//! day, per weekday, per kind of signal, per topic); none returns a timeline of what someone
//! did when, and none returns answers.

use crate::error::DbError;
use chrono::NaiveDate;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct HourRow {
    pub hour: i32,
    /// 1 = Monday … 7 = Sunday.
    pub weekday: i32,
    pub n: i64,
}

/// When the person starts reels, by local hour and weekday, over the last `days`.
pub async fn start_times(
    conn: &mut PgConnection,
    user_id: Uuid,
    timezone: &str,
    days: i32,
) -> Result<Vec<HourRow>, DbError> {
    Ok(sqlx::query_as::<_, HourRow>(
        "SELECT extract(hour FROM occurred_at AT TIME ZONE $2)::int AS hour,
                extract(isodow FROM occurred_at AT TIME ZONE $2)::int AS weekday, count(*) AS n
         FROM engagement_events
         WHERE user_id = $1 AND kind = 'start' AND occurred_at >= now() - make_interval(days => $3)
         GROUP BY 1, 2",
    )
    .bind(user_id)
    .bind(timezone)
    .bind(days)
    .fetch_all(conn)
    .await?)
}

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct SignalCounts {
    pub starts: i64,
    pub completions: i64,
    pub skips: i64,
    pub rewatches: i64,
    pub saves: i64,
    pub shares: i64,
}

pub async fn signal_counts(
    conn: &mut PgConnection,
    user_id: Uuid,
    days: i32,
) -> Result<SignalCounts, DbError> {
    Ok(sqlx::query_as::<_, SignalCounts>(
        "SELECT count(*) FILTER (WHERE kind = 'start') AS starts,
                count(*) FILTER (WHERE kind = 'complete') AS completions,
                count(*) FILTER (WHERE kind = 'skip') AS skips,
                count(*) FILTER (WHERE kind = 'rewatch') AS rewatches,
                count(*) FILTER (WHERE kind = 'save') AS saves,
                count(*) FILTER (WHERE kind = 'share') AS shares
         FROM engagement_events
         WHERE user_id = $1 AND occurred_at >= now() - make_interval(days => $2)",
    )
    .bind(user_id)
    .bind(days)
    .fetch_one(conn)
    .await?)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TopicStartsRow {
    pub topic_id: Uuid,
    pub starts: i64,
}

pub async fn topic_starts(
    conn: &mut PgConnection,
    user_id: Uuid,
    days: i32,
) -> Result<Vec<TopicStartsRow>, DbError> {
    Ok(sqlx::query_as::<_, TopicStartsRow>(
        "SELECT r.topic_id, count(*) AS starts
         FROM engagement_events e JOIN reels r ON r.id = e.reel_id
         WHERE e.user_id = $1 AND e.kind = 'start' AND e.occurred_at >= now() - make_interval(days => $2)
         GROUP BY r.topic_id",
    )
    .bind(user_id)
    .bind(days)
    .fetch_all(conn)
    .await?)
}

/// How regularly each person learns. One row per learner.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ActivityRow {
    pub user_id: Uuid,
    pub full_name: String,
    pub job_title: Option<String>,
    pub location: Option<String>,
    pub personalized: bool,
    pub joined_on: NaiveDate,
    pub last_active_on: Option<NaiveDate>,
    pub streak_current: i32,
    pub active_days_28: i64,
    pub active_days_prev_28: i64,
    pub watched_ms_28: i64,
    pub sessions_28: i64,
    pub signals: i64,
    pub top_topic: Option<String>,
}

/// Activity for one person (`only`) or every learner in the company, by local day.
pub async fn activity(
    conn: &mut PgConnection,
    timezone: &str,
    today: NaiveDate,
    only: Option<Uuid>,
) -> Result<Vec<ActivityRow>, DbError> {
    Ok(sqlx::query_as::<_, ActivityRow>(
        "WITH days AS (
           SELECT user_id, (occurred_at AT TIME ZONE $1)::date AS day, sum(coalesce(watched_ms, 0)) AS ms
           FROM engagement_events
           WHERE kind IN ('start', 'complete', 'skip') AND occurred_at >= now() - interval '58 days'
             AND ($3::uuid IS NULL OR user_id = $3)
           GROUP BY 1, 2
         ),
         agg AS (
           SELECT user_id,
                  count(*) FILTER (WHERE day > $2 - 28) AS active_days_28,
                  count(*) FILTER (WHERE day <= $2 - 28 AND day > $2 - 56) AS active_days_prev_28,
                  coalesce(sum(ms) FILTER (WHERE day > $2 - 28), 0)::bigint AS watched_ms_28,
                  max(day) AS last_day
           FROM days GROUP BY user_id
         )
         SELECT u.id AS user_id, u.full_name, u.job_title, u.location, u.personalized,
                (u.created_at AT TIME ZONE $1)::date AS joined_on,
                greatest(s.last_active_on, a.last_day) AS last_active_on,
                coalesce(s.streak_current, 0) AS streak_current,
                coalesce(a.active_days_28, 0) AS active_days_28,
                coalesce(a.active_days_prev_28, 0) AS active_days_prev_28,
                coalesce(a.watched_ms_28, 0) AS watched_ms_28,
                (SELECT count(*) FROM engine_sessions es WHERE es.user_id = u.id
                   AND es.started_at >= now() - interval '28 days') AS sessions_28,
                coalesce((SELECT sum(t.events) FROM user_topic_affinity t WHERE t.user_id = u.id), 0)::bigint AS signals,
                (SELECT tp.name FROM user_topic_affinity t JOIN topics tp ON tp.id = t.topic_id
                 WHERE t.user_id = u.id AND t.score > 0 AND t.preference IS DISTINCT FROM 'mute'
                 ORDER BY t.score DESC, tp.name LIMIT 1) AS top_topic
         FROM users u
         LEFT JOIN user_stats s ON s.user_id = u.id
         LEFT JOIN agg a ON a.user_id = u.id
         WHERE u.role = 'learner' AND u.status <> 'deactivated' AND ($3::uuid IS NULL OR u.id = $3)
         ORDER BY u.full_name, u.id",
    )
    .bind(timezone)
    .bind(today)
    .bind(only)
    .fetch_all(conn)
    .await?)
}

/// Titles for suggested reels.
pub async fn reel_titles(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, String, Uuid)>, DbError> {
    Ok(
        sqlx::query_as("SELECT id, title, topic_id FROM reels WHERE id = ANY($1)")
            .bind(ids)
            .fetch_all(conn)
            .await?,
    )
}
