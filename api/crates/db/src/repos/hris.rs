//! People kept in step with an HR system (`users.hris_source`, `users.hris_id`).

use crate::error::DbError;
use reelearn_domain::{Role, UserStatus};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Linked {
    pub id: Uuid,
    pub hris_id: String,
    pub status: UserStatus,
    pub role: Role,
}

/// Everyone in this company who came from `source`.
pub async fn linked(conn: &mut PgConnection, source: &str) -> Result<Vec<Linked>, DbError> {
    Ok(sqlx::query_as::<_, Linked>(
        "SELECT id, hris_id, status, role FROM users WHERE hris_source = $1 AND hris_id IS NOT NULL",
    )
    .bind(source)
    .fetch_all(conn)
    .await?)
}

pub async fn link(
    conn: &mut PgConnection,
    user_id: Uuid,
    source: &str,
    hris_id: &str,
) -> Result<(), DbError> {
    sqlx::query("UPDATE users SET hris_source = $2, hris_id = $3 WHERE id = $1")
        .bind(user_id)
        .bind(source)
        .bind(hris_id)
        .execute(conn)
        .await?;
    Ok(())
}
