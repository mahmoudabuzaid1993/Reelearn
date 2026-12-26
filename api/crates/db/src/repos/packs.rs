//! Ready-made topic packs. The catalogue and the grants are platform tables: functions named
//! `*_admin` run on an admin transaction; the others run inside a company's transaction, where
//! the app role can read the catalogue and its own grants and installs.

use crate::error::DbError;
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PackRow {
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
    /// Price before VAT in the currency's smallest unit; 0 is free.
    pub price_halalas: i32,
    pub currency: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLS: &str = "p.id, p.slug, p.name, p.name_ar, p.description, p.languages, p.topic_count, p.reel_count, p.status, p.open_to_all, p.price_halalas, p.currency, p.created_at, p.updated_at";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PackAdminRow {
    #[sqlx(flatten)]
    pub pack: PackRow,
    pub granted_to: Vec<Uuid>,
    pub installs: i64,
}

pub async fn list_admin(conn: &mut PgConnection) -> Result<Vec<PackAdminRow>, DbError> {
    Ok(sqlx::query_as::<_, PackAdminRow>(&format!(
        "SELECT {COLS},
           coalesce((SELECT array_agg(g.tenant_id ORDER BY g.granted_at) FROM content_pack_grants g WHERE g.pack_id = p.id), '{{}}') AS granted_to,
           (SELECT count(*) FROM content_pack_installs i WHERE i.pack_id = p.id) AS installs
         FROM content_packs p ORDER BY p.created_at DESC, p.id DESC"
    ))
    .fetch_all(conn)
    .await?)
}

pub async fn get_admin(conn: &mut PgConnection, id: Uuid) -> Result<PackAdminRow, DbError> {
    sqlx::query_as::<_, PackAdminRow>(&format!(
        "SELECT {COLS},
           coalesce((SELECT array_agg(g.tenant_id ORDER BY g.granted_at) FROM content_pack_grants g WHERE g.pack_id = p.id), '{{}}') AS granted_to,
           (SELECT count(*) FROM content_pack_installs i WHERE i.pack_id = p.id) AS installs
         FROM content_packs p WHERE p.id = $1"
    ))
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(DbError::NotFound("pack"))
}

pub struct NewPack<'a> {
    pub slug: &'a str,
    pub name: &'a str,
    pub name_ar: Option<&'a str>,
    pub description: Option<&'a str>,
    pub languages: &'a [String],
    pub topic_count: i32,
    pub reel_count: i32,
    pub payload: &'a serde_json::Value,
    pub open_to_all: bool,
}

pub async fn create_admin(conn: &mut PgConnection, p: NewPack<'_>) -> Result<Uuid, DbError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO content_packs (slug, name, name_ar, description, languages, topic_count, reel_count, payload, open_to_all)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(p.slug)
    .bind(p.name)
    .bind(p.name_ar)
    .bind(p.description)
    .bind(p.languages)
    .bind(p.topic_count)
    .bind(p.reel_count)
    .bind(p.payload)
    .bind(p.open_to_all)
    .fetch_one(conn)
    .await?)
}

#[derive(Debug, Default)]
pub struct PackPatch {
    pub name: Option<String>,
    pub name_ar: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub open_to_all: Option<bool>,
    pub price_halalas: Option<i32>,
}

pub async fn update_admin(conn: &mut PgConnection, id: Uuid, p: PackPatch) -> Result<(), DbError> {
    let n = sqlx::query(
        "UPDATE content_packs SET name = coalesce($2, name), name_ar = coalesce($3, name_ar), description = coalesce($4, description),
           status = coalesce($5, status), open_to_all = coalesce($6, open_to_all), price_halalas = coalesce($7, price_halalas) WHERE id = $1",
    )
    .bind(id)
    .bind(p.name)
    .bind(p.name_ar)
    .bind(p.description)
    .bind(p.status)
    .bind(p.open_to_all)
    .bind(p.price_halalas)
    .execute(conn)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(DbError::NotFound("pack"));
    }
    Ok(())
}

/// Delete a pack nobody installed or ordered. Returns false when a company already has it.
pub async fn delete_admin(conn: &mut PgConnection, id: Uuid) -> Result<bool, DbError> {
    let installs: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM content_pack_installs WHERE pack_id = $1) + (SELECT count(*) FROM pack_orders WHERE pack_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    if installs > 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM content_packs WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(true)
}

pub async fn set_grants_admin(
    conn: &mut PgConnection,
    pack_id: Uuid,
    tenant_ids: &[Uuid],
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM content_pack_grants WHERE pack_id = $1 AND NOT (tenant_id = ANY($2))")
        .bind(pack_id)
        .bind(tenant_ids)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        // Ids that are not companies are ignored.
        "INSERT INTO content_pack_grants (pack_id, tenant_id) SELECT $1, t.id FROM tenants t WHERE t.id = ANY($2) ON CONFLICT DO NOTHING",
    )
    .bind(pack_id)
    .bind(tenant_ids)
    .execute(conn)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- a company's view

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AvailablePackRow {
    #[sqlx(flatten)]
    pub pack: PackRow,
    pub installed_at: Option<DateTime<Utc>>,
    /// The company bought it or was given it.
    pub granted: bool,
}

/// Published packs the company may install (open to all, or granted), plus the ones it has.
pub async fn available(conn: &mut PgConnection) -> Result<Vec<AvailablePackRow>, DbError> {
    Ok(sqlx::query_as::<_, AvailablePackRow>(&format!(
        "SELECT {COLS}, i.installed_at,
                EXISTS (SELECT 1 FROM content_pack_grants g WHERE g.pack_id = p.id) AS granted
         FROM content_packs p
         LEFT JOIN content_pack_installs i ON i.pack_id = p.id
         WHERE i.pack_id IS NOT NULL
            OR (p.status = 'published' AND (p.open_to_all OR EXISTS (SELECT 1 FROM content_pack_grants g WHERE g.pack_id = p.id)))
         ORDER BY p.name, p.id"
    ))
    .fetch_all(conn)
    .await?)
}

/// The pack's content, when the company may install it: it is free and open to all, or the
/// company bought it or was given it.
pub async fn installable(
    conn: &mut PgConnection,
    pack_id: Uuid,
) -> Result<Option<(PackRow, serde_json::Value)>, DbError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        pack: PackRow,
        payload: serde_json::Value,
    }
    Ok(sqlx::query_as::<_, Row>(&format!(
        "SELECT {COLS}, p.payload FROM content_packs p
         WHERE p.id = $1 AND p.status = 'published'
           AND ((p.open_to_all AND p.price_halalas = 0) OR EXISTS (SELECT 1 FROM content_pack_grants g WHERE g.pack_id = p.id))"
    ))
    .bind(pack_id)
    .fetch_optional(conn)
    .await?
    .map(|r| (r.pack, r.payload)))
}

pub async fn is_installed(conn: &mut PgConnection, pack_id: Uuid) -> Result<bool, DbError> {
    Ok(
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM content_pack_installs WHERE pack_id = $1)",
        )
        .bind(pack_id)
        .fetch_one(conn)
        .await?,
    )
}

pub async fn record_install(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    pack_id: Uuid,
    installed_by: Uuid,
    topic_count: i32,
    reel_count: i32,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO content_pack_installs (tenant_id, pack_id, installed_by, topic_count, reel_count) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tenant_id)
    .bind(pack_id)
    .bind(installed_by)
    .bind(topic_count)
    .bind(reel_count)
    .execute(conn)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- orders

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct OrderRow {
    pub id: Uuid,
    pub reference: String,
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub pack_id: Uuid,
    pub pack_name: String,
    pub method: String,
    pub status: String,
    pub amount_halalas: i32,
    pub vat_halalas: i32,
    pub total_halalas: i32,
    pub currency: String,
    pub provider_ref: Option<String>,
    pub checkout_url: Option<String>,
    pub paid_at: Option<DateTime<Utc>>,
    pub paid_note: Option<String>,
    pub created_at: DateTime<Utc>,
}

const ORDER_SQL: &str = "SELECT o.id, o.reference, o.tenant_id, t.name AS tenant_name, o.pack_id, p.name AS pack_name, o.method, o.status,
        o.amount_halalas, o.vat_halalas, o.total_halalas, o.currency, o.provider_ref, o.checkout_url, o.paid_at, o.paid_note, o.created_at
     FROM pack_orders o JOIN content_packs p ON p.id = o.pack_id JOIN tenants t ON t.id = o.tenant_id";

/// A published pack the company can see and has to pay for.
pub async fn for_sale(conn: &mut PgConnection, pack_id: Uuid) -> Result<Option<PackRow>, DbError> {
    Ok(sqlx::query_as::<_, PackRow>(&format!(
        "SELECT {COLS} FROM content_packs p
         WHERE p.id = $1 AND p.status = 'published' AND p.open_to_all AND p.price_halalas > 0
           AND NOT EXISTS (SELECT 1 FROM content_pack_grants g WHERE g.pack_id = p.id)"
    ))
    .bind(pack_id)
    .fetch_optional(conn)
    .await?)
}

pub struct NewOrder<'a> {
    pub reference: &'a str,
    pub pack_id: Uuid,
    pub ordered_by: Uuid,
    pub method: &'a str,
    pub amount_halalas: i32,
    pub vat_halalas: i32,
    pub total_halalas: i32,
    pub currency: &'a str,
}

/// Place an order. An earlier unpaid order for the same pack is cancelled: one is open at a time.
pub async fn create_order(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    o: NewOrder<'_>,
) -> Result<Uuid, DbError> {
    sqlx::query(
        "UPDATE pack_orders SET status = 'cancelled' WHERE pack_id = $1 AND status = 'pending'",
    )
    .bind(o.pack_id)
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar(
        "INSERT INTO pack_orders (reference, tenant_id, pack_id, ordered_by, method, amount_halalas, vat_halalas, total_halalas, currency)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(o.reference)
    .bind(tenant_id)
    .bind(o.pack_id)
    .bind(o.ordered_by)
    .bind(o.method)
    .bind(o.amount_halalas)
    .bind(o.vat_halalas)
    .bind(o.total_halalas)
    .bind(o.currency)
    .fetch_one(conn)
    .await?)
}

pub async fn set_order_checkout(
    conn: &mut PgConnection,
    id: Uuid,
    provider: &str,
    provider_ref: &str,
    checkout_url: &str,
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE pack_orders SET provider = $2, provider_ref = $3, checkout_url = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(provider)
    .bind(provider_ref)
    .bind(checkout_url)
    .execute(conn)
    .await?;
    Ok(())
}

/// The company's own orders, newest first (row-level security keeps it to the company).
pub async fn orders(conn: &mut PgConnection) -> Result<Vec<OrderRow>, DbError> {
    Ok(
        sqlx::query_as::<_, OrderRow>(&format!("{ORDER_SQL} ORDER BY o.created_at DESC LIMIT 200"))
            .fetch_all(conn)
            .await?,
    )
}

pub async fn order(conn: &mut PgConnection, id: Uuid) -> Result<OrderRow, DbError> {
    sqlx::query_as::<_, OrderRow>(&format!("{ORDER_SQL} WHERE o.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or(DbError::NotFound("order"))
}

pub async fn order_by_provider_ref_admin(
    conn: &mut PgConnection,
    provider_ref: &str,
) -> Result<Option<OrderRow>, DbError> {
    Ok(
        sqlx::query_as::<_, OrderRow>(&format!("{ORDER_SQL} WHERE o.provider_ref = $1"))
            .bind(provider_ref)
            .fetch_optional(conn)
            .await?,
    )
}

/// Close an unpaid order as `cancelled` or `expired`. Returns whether it was open.
pub async fn close_order(conn: &mut PgConnection, id: Uuid, status: &str) -> Result<bool, DbError> {
    Ok(
        sqlx::query("UPDATE pack_orders SET status = $2 WHERE id = $1 AND status = 'pending'")
            .bind(id)
            .bind(status)
            .execute(conn)
            .await?
            .rows_affected()
            > 0,
    )
}

/// Settle an order and give the company the pack. Admin connection: a company can never mark
/// its own order paid. Money that arrived for an order closed in the meantime still counts.
/// Returns false when it was already paid.
pub async fn settle_order_admin(
    conn: &mut PgConnection,
    id: Uuid,
    note: Option<&str>,
    marked_by: Option<Uuid>,
) -> Result<bool, DbError> {
    let row: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE pack_orders SET status = 'paid', paid_at = now(), paid_note = $2, marked_by = $3
         WHERE id = $1 AND status <> 'paid' RETURNING pack_id, tenant_id",
    )
    .bind(id)
    .bind(note)
    .bind(marked_by)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((pack_id, tenant_id)) = row else {
        return Ok(false);
    };
    sqlx::query("INSERT INTO content_pack_grants (pack_id, tenant_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(pack_id)
        .bind(tenant_id)
        .execute(conn)
        .await?;
    Ok(true)
}
