//! Learning-engine integration tests over HTTP: practice batches, signals, topics, sharing,
//! company tuning and insights, against a fresh seeded database per test.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use reelearn_api::seed::seed_demo;
use reelearn_api::{build_router, AppState, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

const MIGRATIONS: &str = "../../../db/migrations";

struct App {
    router: Router,
}

async fn app(pool: PgPool) -> App {
    let prefix = format!("test:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(Config::for_tests("postgres://unused"), pool, &prefix)
        .await
        .expect("state");
    seed_demo(&state).await.expect("seed");
    App {
        router: build_router(state),
    }
}

async fn call(
    app: &App,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
    extra: &[(&str, &str)],
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut req = Request::builder().method(method).uri(format!("/v1{path}"));
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    for (k, v) in extra {
        req = req.header(*k, *v);
    }
    let req = match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("request");
    let resp = app.router.clone().oneshot(req).await.expect("response");
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    (status, json, headers)
}

async fn get(app: &App, path: &str, token: &str) -> (StatusCode, Value) {
    let (s, v, _) = call(app, Method::GET, path, Some(token), None, &[]).await;
    (s, v)
}

async fn post(app: &App, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
    let (s, v, _) = call(app, Method::POST, path, token, Some(body), &[]).await;
    (s, v)
}

/// Sign in with the development OTP (1234) and return the access token.
async fn login(app: &App, phone: &str) -> String {
    let (s, v) = post(
        app,
        "/auth/otp/request",
        None,
        json!({ "tenant_slug": "alwadi", "phone": phone }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "otp request: {v}");
    let challenge = v["challenge_id"].as_str().expect("challenge").to_string();
    let (s, v) = post(app, "/auth/otp/verify", None, json!({ "challenge_id": challenge, "code": "1234", "device": { "device_id": "test-device", "platform": "ios" } })).await;
    assert_eq!(s, StatusCode::OK, "otp verify: {v}");
    v["access_token"].as_str().expect("token").to_string()
}

const SARA: &str = "+966500000010";
const RIZWAN: &str = "+966500000011";
const NOURA: &str = "+966500000001";

async fn put(app: &App, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let (s, v, _) = call(app, Method::PUT, path, Some(token), Some(body), &[]).await;
    (s, v)
}

/// Open practice whatever the wall clock says (tests run outside delivery windows too).
async fn open_practice(app: &App, admin: &str) {
    let (s, v) = put(
        app,
        "/admin/engine",
        admin,
        json!({ "practice_outside_work_hours": true, "exploration_rate": 0.0 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["settings"]["intensity"], "custom");
}

fn reel_ids(batch: &Value) -> Vec<String> {
    batch["items"]
        .as_array()
        .expect("items")
        .iter()
        // New reels only: a review also carries its reel, which it plays again.
        .filter(|i| i["kind"] == "reel")
        .filter_map(|i| i["reel"]["id"].as_str().map(str::to_string))
        .collect()
}

/// A review in a practice batch plays its reel again before the question.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn reviews_in_practice_carry_their_reel(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "practice_outside_work_hours": true, "exploration_rate": 0.0, "review_every": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // Give Sara something to review: a wrong answer on a question she has seen.
    sqlx::query(
        "INSERT INTO memory_states (user_id, question_id, tenant_id, due_on, reps, lapses, last_result, last_answered_at)
         SELECT u.id, q.id, u.tenant_id, current_date, 1, 1, false, now()
         FROM users u, questions q WHERE u.phone_e164 = $1
         ORDER BY q.id LIMIT 1 ON CONFLICT DO NOTHING",
    )
    .bind(SARA)
    .execute(&pool)
    .await
    .expect("memory");
    let (s, batch) = get(&app, "/me/next?limit=4", &sara).await;
    assert_eq!(s, StatusCode::OK, "{batch}");
    let items = batch["items"].as_array().expect("items");
    assert_eq!(items[0]["kind"], "reel", "a batch opens on a reel: {batch}");
    let review = items
        .iter()
        .find(|i| i["kind"] == "question_only")
        .unwrap_or_else(|| panic!("a review is interleaved: {batch}"));
    assert!(review["reel"]["id"].is_string(), "{review}");
    assert!(review["question"]["id"].is_string(), "{review}");
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn practice_ranks_shares_first_never_repeats_in_a_session_and_records_impressions(
    pool: PgPool,
) {
    let _ = MIGRATIONS;
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    open_practice(&app, &admin).await;
    let sara = login(&app, SARA).await;

    let (s, today) = get(&app, "/me/today", &sara).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(today["practice_available"], true);

    let (s, first) = get(&app, "/me/next?limit=4", &sara).await;
    assert_eq!(s, StatusCode::OK, "{first}");
    assert_eq!(first["budget"]["open"], true, "{first}");
    let items = first["items"].as_array().expect("items");
    assert!(!items.is_empty(), "{first}");
    assert_eq!(
        items[0]["reason"], "shared",
        "the seeded colleague share leads: {first}"
    );
    assert_eq!(items[0]["reason_detail"], "Fatimah");
    for item in items {
        assert!(item["reason"].is_string() && item["id"].is_string());
    }
    let session = first["session_id"].as_str().expect("session").to_string();

    let (s, second) = get(
        &app,
        &format!("/me/next?limit=4&session_id={session}"),
        &sara,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{second}");
    assert_eq!(second["session_id"], session.as_str());
    let a = reel_ids(&first);
    for id in reel_ids(&second) {
        assert!(!a.contains(&id), "reel {id} served twice in one session");
    }

    let impressions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM engagement_events WHERE session_id = $1::uuid AND kind = 'impression' AND score IS NOT NULL AND reason IS NOT NULL",
    )
    .bind(&session)
    .fetch_one(&pool)
    .await
    .expect("count");
    assert_eq!(
        impressions as usize,
        reel_ids(&first).len() + reel_ids(&second).len()
    );
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn the_budget_closes_practice_by_company_settings(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;

    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "intensity": "gentle" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["settings"]["intensity"], "gentle");
    let (_, batch) = get(&app, "/me/next", &sara).await;
    assert_eq!(batch["budget"]["open"], false);
    assert_eq!(batch["budget"]["stop"], "disabled");
    assert_eq!(batch["items"].as_array().map(Vec::len), Some(0));
    let (_, today) = get(&app, "/me/today", &sara).await;
    assert_eq!(today["practice_available"], false);

    // A one-minute session cap: spend it, and the session closes.
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "intensity": "custom", "continuous_enabled": true, "session_minutes_cap": 1, "daily_minutes_cap": 0, "practice_outside_work_hours": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, batch) = get(&app, "/me/next", &sara).await;
    assert_eq!(batch["budget"]["open"], true, "{batch}");
    assert_eq!(batch["budget"]["remaining_session_s"], 60);
    let session = batch["session_id"].as_str().expect("session");
    let (s, v) = post(
        &app,
        "/me/events",
        Some(&sara),
        json!({ "session_id": session, "active_ms": 61_000, "events": [] }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    let (_, after) = get(&app, &format!("/me/next?session_id={session}"), &sara).await;
    assert_eq!(after["budget"]["stop"], "session_cap", "{after}");
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn signals_move_interest_and_reel_statistics(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    open_practice(&app, &admin).await;
    let sara = login(&app, SARA).await;
    let (_, batch) = get(&app, "/me/next?limit=3", &sara).await;
    let reel = batch["items"][0]["reel"]["id"]
        .as_str()
        .expect("reel")
        .to_string();
    let topic_of = |pool: PgPool, reel: String| async move {
        sqlx::query_scalar::<_, uuid::Uuid>("SELECT topic_id FROM reels WHERE id = $1::uuid")
            .bind(reel)
            .fetch_one(&pool)
            .await
            .expect("topic")
    };
    let topic = topic_of(pool.clone(), reel.clone()).await;
    let interest = |v: &Value| -> i64 {
        v["topics"]
            .as_array()
            .expect("topics")
            .iter()
            .find(|t| t["topic_id"] == topic.to_string().as_str())
            .and_then(|t| t["interest"].as_i64())
            .unwrap_or(0)
    };
    let (s, before) = get(&app, "/me/topics", &sara).await;
    assert_eq!(s, StatusCode::OK, "{before}");

    let (s, v) = post(
        &app,
        "/me/events",
        Some(&sara),
        json!({ "events": [ { "reel_id": reel, "kind": "start" }, { "reel_id": reel, "kind": "rewatch", "watched_ms": 30000 }, { "reel_id": reel, "kind": "more_like_this" } ] }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert_eq!(v["recorded"], 3);
    let (_, after) = get(&app, "/me/topics", &sara).await;
    assert!(interest(&after) > interest(&before), "{before} -> {after}");

    let (s, _) = post(&app, "/me/events", Some(&sara), json!({ "events": [ { "reel_id": reel, "kind": "not_relevant" }, { "reel_id": reel, "kind": "not_relevant" }, { "reel_id": reel, "kind": "not_relevant" } ] })).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (_, later) = get(&app, "/me/topics", &sara).await;
    assert!(
        interest(&later) < interest(&after),
        "negative feedback lowers interest"
    );

    // Completions and answers arrive through the existing endpoints and still count.
    let stats = |pool: PgPool, reel: String| async move {
        sqlx::query_as::<_, (i32, i32, i32)>("SELECT completions, not_relevant, rewatches FROM reel_engagement_stats WHERE reel_id = $1::uuid")
            .bind(reel)
            .fetch_one(&pool)
            .await
            .expect("stats")
    };
    let (c0, nr, rw) = stats(pool.clone(), reel.clone()).await;
    assert!(nr >= 3 && rw >= 1);
    let (s, _) = post(
        &app,
        "/me/watch",
        Some(&sara),
        json!({ "reel_id": reel, "watched_ms": 29000, "completed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (c1, _, _) = stats(pool.clone(), reel.clone()).await;
    assert_eq!(c1, c0 + 1);

    // Server-side kinds are refused from the app.
    let (s, v) = post(
        &app,
        "/me/events",
        Some(&sara),
        json!({ "events": [ { "reel_id": reel, "kind": "complete" } ] }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn people_follow_and_mute_topics_but_not_mandatory_ones(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    open_practice(&app, &admin).await;
    let sara = login(&app, SARA).await;
    let (_, topics) = get(&app, "/me/topics", &sara).await;
    let list = topics["topics"].as_array().expect("topics");
    let mandatory = list
        .iter()
        .find(|t| t["is_mandatory"] == true)
        .expect("a mandatory topic");
    let optional = list
        .iter()
        .find(|t| t["is_mandatory"] == false)
        .expect("an optional topic");

    let (s, v) = put(
        &app,
        &format!("/me/topics/{}", mandatory["topic_id"].as_str().expect("id")),
        &sara,
        json!({ "preference": "mute" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    let muted = optional["topic_id"].as_str().expect("id").to_string();
    let (s, v) = put(
        &app,
        &format!("/me/topics/{muted}"),
        &sara,
        json!({ "preference": "mute" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let row = v["topics"]
        .as_array()
        .expect("t")
        .iter()
        .find(|t| t["topic_id"] == muted.as_str())
        .cloned()
        .expect("row");
    assert_eq!(row["preference"], "mute");

    // The only thing left to review is in the muted topic: it must not come back that way.
    sqlx::query(
        "DELETE FROM memory_states WHERE user_id = (SELECT id FROM users WHERE phone_e164 = $1)",
    )
    .bind(SARA)
    .execute(&pool)
    .await
    .expect("clear");
    let added = sqlx::query(
        "INSERT INTO memory_states (tenant_id, user_id, question_id, due_on, interval_days, last_result, last_answered_at)
         SELECT u.tenant_id, u.id, q.id, current_date, 1, false, now() - interval '9 days'
         FROM users u, questions q JOIN reels r ON r.id = q.reel_id
         WHERE u.phone_e164 = $1 AND r.topic_id = $2::uuid AND r.status = 'published'",
    )
    .bind(SARA)
    .bind(&muted)
    .execute(&pool)
    .await
    .expect("memories");
    assert!(added.rows_affected() > 0, "the muted topic has a question");

    let (_, batch) = get(&app, "/me/next?limit=20", &sara).await;
    for item in batch["items"].as_array().expect("items") {
        if let Some(id) = item["reel"]["id"].as_str() {
            let t: uuid::Uuid =
                sqlx::query_scalar("SELECT topic_id FROM reels WHERE id = $1::uuid")
                    .bind(id)
                    .fetch_one(&pool)
                    .await
                    .expect("topic");
            assert_ne!(t.to_string(), muted, "a muted topic was served");
        }
    }
    let (s, v) = put(
        &app,
        &format!("/me/topics/{muted}"),
        &sara,
        json!({ "preference": null }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, _) = put(
        &app,
        &format!("/me/topics/{muted}"),
        &sara,
        json!({ "preference": "loud" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn colleagues_share_reels_and_the_share_leads_their_next_batch(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    open_practice(&app, &admin).await;
    let sara = login(&app, SARA).await;
    let (s, people) = get(&app, "/me/colleagues?q=Riz", &sara).await;
    assert_eq!(s, StatusCode::OK, "{people}");
    let rizwan_id = people[0]["id"].as_str().expect("rizwan").to_string();
    assert_eq!(people[0]["full_name"], "Rizwan Ahmed");

    let (_, batch) = get(&app, "/me/next?limit=3", &sara).await;
    let reel = batch["items"][1]["reel"]["id"]
        .as_str()
        .expect("reel")
        .to_string();
    let (s, v) = post(
        &app,
        "/me/shares",
        Some(&sara),
        json!({ "reel_id": reel, "recipient_ids": [rizwan_id], "note": "Saw this today" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["sent"], 1);
    let (_, again) = post(
        &app,
        "/me/shares",
        Some(&sara),
        json!({ "reel_id": reel, "recipient_ids": [rizwan_id] }),
    )
    .await;
    assert_eq!(again["sent"], 0, "the same share is sent once");

    let rizwan = login(&app, RIZWAN).await;
    let (_, theirs) = get(&app, "/me/next?limit=3", &rizwan).await;
    assert_eq!(theirs["items"][0]["reason"], "shared", "{theirs}");
    assert_eq!(theirs["items"][0]["reel"]["id"], reel.as_str());
    assert_eq!(theirs["items"][0]["reason_detail"], "Sara");

    // Opening it marks the share opened.
    let (s, _) = post(
        &app,
        "/me/events",
        Some(&rizwan),
        json!({ "events": [ { "reel_id": reel, "kind": "start" } ] }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let opened: bool = sqlx::query_scalar("SELECT opened_at IS NOT NULL FROM reel_shares WHERE reel_id = $1::uuid AND recipient_id = $2::uuid")
        .bind(&reel)
        .bind(&rizwan_id)
        .fetch_one(&pool)
        .await
        .expect("share");
    assert!(opened);

    // A company can switch sharing off.
    let (s, _) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "peer_sharing": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = post(
        &app,
        "/me/shares",
        Some(&sara),
        json!({ "reel_id": reel, "recipient_ids": [rizwan_id] }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn admins_tune_the_engine_and_read_insights(pool: PgPool) {
    let app = app(pool).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;

    let (s, v) = get(&app, "/admin/engine", &admin).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["settings"]["intensity"], "balanced");
    for p in ["gentle", "balanced", "intense", "maximum"] {
        assert_eq!(v["presets"][p]["intensity"], p);
    }
    let (s, _) = get(&app, "/admin/engine", &sara).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "weights": { "share": 9 }, "batch_size": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "intensity": "maximum" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["settings"]["daily_minutes_cap"], 90);
    assert_eq!(v["settings"]["break_reminder_minutes"], 30);
    assert_eq!(v["settings"]["max_nudges_per_day"], 3);
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "weights": { "learning": 2.0 } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["settings"]["intensity"], "custom");
    assert_eq!(v["settings"]["weights"]["learning"], 2.0);

    let (s, ins) = get(&app, "/admin/engine/insights?range=30d", &admin).await;
    assert_eq!(s, StatusCode::OK, "{ins}");
    assert_eq!(ins["intensity"], "custom");
    assert!(ins["sessions"].as_i64().unwrap_or(0) > 0, "{ins}");
    assert!(ins["practice_minutes"].as_f64().unwrap_or(0.0) > 0.0);
    assert!(!ins["daily"].as_array().expect("daily").is_empty());
    assert!(!ins["topics"].as_array().expect("topics").is_empty());
    assert!(!ins["tags"].as_array().expect("tags").is_empty());
    assert!(!ins["reels"].as_array().expect("reels").is_empty());
    assert_eq!(ins["bands"].as_array().map(Vec::len), Some(5));
    assert!(ins["sharing"]["shares"].as_i64().unwrap_or(0) >= 1);
    let audit: Value = get(&app, "/admin/audit", &admin).await.1;
    assert!(audit["items"]
        .as_array()
        .expect("audit")
        .iter()
        .any(|a| a["action"] == "engine.update"));
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_person_can_turn_personalisation_off(pool: PgPool) {
    let app = app(pool).await;
    let admin = login(&app, NOURA).await;
    open_practice(&app, &admin).await;
    let sara = login(&app, SARA).await;
    let (_, topics) = get(&app, "/me/topics", &sara).await;
    assert_eq!(topics["personalized"], true);
    let (s, v) = put(
        &app,
        "/me/personalization",
        &sara,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["personalized"], false);
    let (_, batch) = get(&app, "/me/next?limit=10", &sara).await;
    for item in batch["items"].as_array().expect("items") {
        let reason = item["reason"].as_str().unwrap_or("");
        assert!(
            !matches!(reason, "interest" | "popular" | "explore"),
            "profiling reason {reason} with personalisation off"
        );
    }
}

/// Learning profiles: off until the company switches them on, the person sees exactly what
/// admins can open, every view is audited, and opting out of personalisation empties it.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn learning_profiles_are_opt_in_transparent_and_audited(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;
    open_practice(&app, &admin).await;

    // Sara learns: starts and finishes reels, saves one, says one was useful.
    let (_, batch) = get(&app, "/me/next?limit=6", &sara).await;
    let session = batch["session_id"].as_str().expect("session").to_string();
    let ids = reel_ids(&batch);
    assert!(ids.len() >= 3, "{batch}");
    let mut events = Vec::new();
    for id in &ids {
        events.push(json!({ "reel_id": id, "kind": "start" }));
    }
    events.push(json!({ "reel_id": ids[0], "kind": "useful" }));
    events.push(json!({ "reel_id": ids[1], "kind": "more_like_this" }));
    let (s, v) = post(
        &app,
        "/me/events",
        Some(&sara),
        json!({ "session_id": session, "events": events, "active_ms": 60000 }),
    )
    .await;
    assert!(s.is_success(), "{v}");
    for id in &ids {
        let (s, v) = post(
            &app,
            "/me/watch",
            Some(&sara),
            json!({ "reel_id": id, "watched_ms": 60000, "completed": true, "session_id": session }),
        )
        .await;
        assert!(s.is_success(), "{v}");
    }
    let useful: i32 =
        sqlx::query_scalar("SELECT useful FROM reel_engagement_stats WHERE reel_id = $1::uuid")
            .bind(&ids[0])
            .fetch_one(&pool)
            .await
            .expect("useful");
    assert_eq!(useful, 1);

    // Off by default: the company sees how regularly people learn, nobody by name.
    let (s, v) = get(&app, "/admin/profiles", &admin).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["enabled"], false);
    assert_eq!(v["people"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["levels"].as_array().map(Vec::len), Some(6));
    let sara_id: String = sqlx::query_scalar("SELECT id::text FROM users WHERE phone_e164 = $1")
        .bind(SARA)
        .fetch_one(&pool)
        .await
        .expect("sara");
    let (s, _) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert_eq!(mine["visible_to_company"], false);

    // Switching on needs the admin to confirm employees were told.
    let (s, _) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true, "employees_informed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["enabled"], true);
    let people = v["people"].as_array().expect("people");
    let row = people
        .iter()
        .find(|p| p["user_id"] == sara_id.as_str())
        .expect("sara is listed");
    assert!(row["top_interest"].is_string(), "{row}");
    assert_eq!(row["personalized"], true);

    // The admin opens the profile; Sara sees the same thing, marked visible.
    let (s, theirs) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    assert_eq!(s, StatusCode::OK, "{theirs}");
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert_eq!(mine["visible_to_company"], true);
    for key in [
        "interests",
        "length",
        "style",
        "rhythm",
        "traits",
        "mastery",
        "engagement",
        "evidence",
    ] {
        assert_eq!(
            theirs[key], mine[key],
            "{key} differs between the two views"
        );
    }
    assert!(
        !theirs["interests"]
            .as_array()
            .expect("interests")
            .is_empty(),
        "{theirs}"
    );
    assert!(
        theirs["evidence"]["signals"].as_i64().unwrap_or(0) >= 6,
        "{theirs}"
    );
    assert!(
        theirs["engagement"]["active_days_28"].as_i64().unwrap_or(0) >= 1,
        "{theirs}"
    );
    assert!(
        theirs.to_string().find("correct_key").is_none(),
        "no answers in a profile"
    );
    let views: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'profile.view' AND entity_id = $1::uuid",
    )
    .bind(&sara_id)
    .fetch_one(&pool)
    .await
    .expect("audit");
    assert_eq!(
        views, 1,
        "the admin's view is on the record; Sara's own is not"
    );

    // Managers cannot open profiles.
    let rizwan = login(&app, RIZWAN).await;
    let (s, _) = get(&app, &format!("/admin/profiles/{sara_id}"), &rizwan).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Sara switches personalisation off: the profile empties for everyone.
    let (s, _) = put(
        &app,
        "/me/personalization",
        &sara,
        json!({ "enabled": false }),
    )
    .await;
    assert!(s.is_success());
    let (_, theirs) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    assert_eq!(theirs["personalized"], false);
    assert_eq!(theirs["interests"].as_array().map(Vec::len), Some(0));
    let (_, v) = get(&app, "/admin/profiles", &admin).await;
    let row = v["people"]
        .as_array()
        .expect("people")
        .iter()
        .find(|p| p["user_id"] == sara_id.as_str())
        .expect("still listed for activity")
        .clone();
    assert_eq!(row["personalized"], false);
    assert!(row["top_interest"].is_null());

    // Off again: the list empties.
    let (_, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(v["enabled"], false);
    assert_eq!(v["people"].as_array().map(Vec::len), Some(0));
}

/// The hourly upkeep builds "also finished" pairs from three people up, flags trending reels
/// and learns each person's best hour; the ranker then reads them.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn similarity_trending_and_best_hours_are_built_from_the_event_log(pool: PgPool) {
    use reelearn_db::repos::engine as repo;
    let _app = app(pool.clone()).await;
    let tenant: uuid::Uuid = sqlx::query_scalar("SELECT id FROM tenants WHERE slug = 'alwadi'")
        .fetch_one(&pool)
        .await
        .expect("tenant");
    let sara: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE phone_e164 = $1")
        .bind(SARA)
        .fetch_one(&pool)
        .await
        .expect("sara");
    // Three reels Sara is allowed to see, so the ranker's own query returns them.
    let reels: Vec<uuid::Uuid> = {
        let mut conn = pool.acquire().await.expect("conn");
        repo::features(
            &mut conn,
            sara,
            chrono::Utc::now().date_naive(),
            repo::Scope::Practice {
                open_catalog: true,
                exclude: &[],
                cooldown_days: 0,
            },
            &[],
        )
        .await
        .expect("features")
        .iter()
        .take(3)
        .map(|r| r.reel_id)
        .collect()
    };
    let users: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE tenant_id = $1 ORDER BY id LIMIT 4")
            .bind(tenant)
            .fetch_all(&pool)
            .await
            .expect("users");
    assert!(reels.len() == 3 && users.len() == 4);
    // Start from an empty log so the demo data's own activity does not add pairs.
    sqlx::query("DELETE FROM engagement_events WHERE tenant_id = $1")
        .bind(tenant)
        .execute(&pool)
        .await
        .expect("clear");
    sqlx::query("UPDATE users SET best_hour = NULL WHERE tenant_id = $1")
        .bind(tenant)
        .execute(&pool)
        .await
        .expect("clear");
    let session: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO engine_sessions (tenant_id, user_id) VALUES ($1, $2) RETURNING id",
    )
    .bind(tenant)
    .bind(users[0])
    .fetch_one(&pool)
    .await
    .expect("session");
    // Four people finish reels 0 and 1 today; only one finishes reel 2. Each starts twelve
    // reels at 09:00 UTC (12:00 in Riyadh).
    for u in &users {
        for r in &reels[..2] {
            sqlx::query("INSERT INTO engagement_events (tenant_id, user_id, reel_id, session_id, kind) VALUES ($1, $2, $3, $4, 'complete')")
                .bind(tenant).bind(u).bind(r).bind(session).execute(&pool).await.expect("event");
        }
        sqlx::query(
            "INSERT INTO engagement_events (tenant_id, user_id, reel_id, kind, occurred_at)
             SELECT $1, $2, $3, 'start', date_trunc('day', now()) - interval '1 day' + interval '9 hours' + (g || ' minutes')::interval
             FROM generate_series(1, 12) g",
        )
        .bind(tenant).bind(u).bind(reels[0]).execute(&pool).await.expect("starts");
    }
    sqlx::query("INSERT INTO engagement_events (tenant_id, user_id, reel_id, session_id, kind) VALUES ($1, $2, $3, $4, 'complete')")
        .bind(tenant).bind(users[0]).bind(reels[2]).bind(session).execute(&pool).await.expect("event");
    sqlx::query("INSERT INTO reel_engagement_stats (reel_id, tenant_id) SELECT id, tenant_id FROM reels WHERE id = ANY($1) ON CONFLICT DO NOTHING")
        .bind(&reels).execute(&pool).await.expect("stats");

    let mut conn = pool.acquire().await.expect("conn");
    let pairs = repo::refresh_similarity(&mut conn, tenant)
        .await
        .expect("similarity");
    assert_eq!(
        pairs, 2,
        "reels 0 and 1, both directions; reel 2 has one person"
    );
    let score: f32 = sqlx::query_scalar(
        "SELECT score FROM reel_similarity WHERE reel_id = $1 AND other_id = $2",
    )
    .bind(reels[0])
    .bind(reels[1])
    .fetch_one(&pool)
    .await
    .expect("pair");
    // cosine 4/√(4·4) = 1, shrunk by 4/(4+5).
    assert!((score - 4.0 / 9.0).abs() < 1e-4, "{score}");

    let trending = repo::refresh_trending(&mut conn, tenant)
        .await
        .expect("trending");
    assert_eq!(trending, 2);
    let trend: f32 =
        sqlx::query_scalar("SELECT trend FROM reel_engagement_stats WHERE reel_id = $1")
            .bind(reels[0])
            .fetch_one(&pool)
            .await
            .expect("trend");
    assert!(trend > 0.5, "{trend}");
    let quiet: f32 =
        sqlx::query_scalar("SELECT trend FROM reel_engagement_stats WHERE reel_id = $1")
            .bind(reels[2])
            .fetch_one(&pool)
            .await
            .expect("trend");
    assert_eq!(quiet, 0.0);

    let hours = repo::refresh_best_hours(&mut conn, tenant, "Asia/Riyadh")
        .await
        .expect("hours");
    assert_eq!(hours, 4);
    let best: i16 = sqlx::query_scalar("SELECT best_hour FROM users WHERE id = $1")
        .bind(users[0])
        .fetch_one(&pool)
        .await
        .expect("best hour");
    assert_eq!(best, 12);

    // Someone who finished reel 0 gets reel 1 marked as similar.
    let rows = repo::features(
        &mut conn,
        sara,
        chrono::Utc::now().date_naive(),
        repo::Scope::Ids(&reels),
        &reels[..1],
    )
    .await
    .expect("features");
    let one = rows.iter().find(|r| r.reel_id == reels[1]).expect("reel 1");
    assert!((one.similar - 4.0 / 9.0).abs() < 1e-4);
    assert!(one.trend > 0.5);
    assert!(
        rows.iter()
            .find(|r| r.reel_id == reels[2])
            .expect("reel 2")
            .similar
            == 0.0
    );
}

/// First answers move the two ratings, later ones do not; reviews come from what is most
/// likely forgotten; a half-watched reel counts only against the person's own habit.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn round_three_signals_reach_the_database(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "practice_outside_work_hours": true, "exploration_rate": 0.0, "review_every": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let sara = login(&app, SARA).await;
    let user: String = sqlx::query_scalar("SELECT id::text FROM users WHERE phone_e164 = $1")
        .bind(SARA)
        .fetch_one(&pool)
        .await
        .expect("user");

    // Elo: a question Sara has never answered.
    let (question, reel, key): (String, String, String) = sqlx::query_as(
        "SELECT q.id::text, q.reel_id::text, q.correct_key FROM questions q JOIN reels r ON r.id = q.reel_id
         WHERE r.status = 'published' AND NOT EXISTS
           (SELECT 1 FROM memory_states m WHERE m.question_id = q.id AND m.user_id = $1::uuid)
         ORDER BY q.id LIMIT 1",
    )
    .bind(&user)
    .fetch_one(&pool)
    .await
    .expect("an unanswered question");
    let ratings = || async {
        sqlx::query_as::<_, (Option<f32>, i32, Option<f32>, i32)>(
            "SELECT u.ability, u.ability_answers, s.elo, s.elo_answers
             FROM user_stats u, reel_engagement_stats s WHERE u.user_id = $1::uuid AND s.reel_id = $2::uuid",
        )
        .bind(&user)
        .bind(&reel)
        .fetch_one(&pool)
        .await
        .expect("ratings")
    };
    let answer = json!({ "question_id": question, "chosen_key": key });
    let (s, v) = post(&app, "/me/answers", Some(&sara), answer.clone()).await;
    assert!(s.is_success(), "{s} {v}");
    let first = ratings().await;
    assert!(first.0.is_some() && first.2.is_some(), "{first:?}");
    let _ = post(&app, "/me/answers", Some(&sara), answer).await;
    assert_eq!(
        ratings().await,
        first,
        "only the first answer moves ratings"
    );

    // Reviews: one fresh memory and one long overdue; the overdue one is asked.
    sqlx::query("DELETE FROM memory_states WHERE user_id = $1::uuid")
        .bind(&user)
        .execute(&pool)
        .await
        .expect("clear");
    sqlx::query(
        "INSERT INTO memory_states (user_id, question_id, tenant_id, due_on, interval_days, reps, last_result, last_answered_at)
         SELECT $1::uuid, q.id, q.tenant_id, current_date, CASE WHEN n = 1 THEN 30 ELSE 1 END, 2, true,
                now() - CASE WHEN n = 1 THEN interval '1 day' ELSE interval '90 days' END
         FROM (SELECT q.*, row_number() OVER (ORDER BY q.id) AS n FROM questions q JOIN reels r ON r.id = q.reel_id
               WHERE r.status = 'published') q WHERE n <= 2",
    )
    .bind(&user)
    .execute(&pool)
    .await
    .expect("memories");
    let overdue: String = sqlx::query_scalar(
        "SELECT question_id::text FROM memory_states WHERE user_id = $1::uuid AND interval_days = 1",
    )
    .bind(&user)
    .fetch_one(&pool)
    .await
    .expect("overdue");
    let (_, batch) = get(&app, "/me/next?limit=4", &sara).await;
    assert_eq!(batch["adapt_on_device"], true, "{batch}");
    let asked: Vec<&str> = batch["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter(|i| i["kind"] == "question_only")
        .filter_map(|i| i["question"]["id"].as_str())
        .collect();
    assert_eq!(asked, vec![overdue.as_str()], "{batch}");

    // Partial watches: ignored without a habit to compare with, then a mild negative.
    let score = || async {
        sqlx::query_scalar::<_, Option<f32>>(
            "SELECT (SELECT score FROM user_topic_affinity i JOIN reels r ON r.topic_id = i.topic_id
                     WHERE i.user_id = $1::uuid AND r.id = $2::uuid)",
        )
        .bind(&user)
        .bind(&reel)
        .fetch_one(&pool)
        .await
        .expect("score")
        .unwrap_or(0.0)
    };
    sqlx::query("DELETE FROM engagement_events WHERE user_id = $1::uuid")
        .bind(&user)
        .execute(&pool)
        .await
        .expect("clear events");
    let partial =
        json!({ "events": [ { "reel_id": reel, "kind": "partial", "watched_ms": 4000 } ] });
    let before = score().await;
    let (s, v) = post(&app, "/me/events", Some(&sara), partial.clone()).await;
    assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    assert!((score().await - before).abs() < 0.01, "no habit yet");
    for _ in 0..10 {
        let done = json!({ "reel_id": reel, "watched_ms": 30000, "completed": true });
        let (s, v) = post(&app, "/me/watch", Some(&sara), done).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{v}");
    }
    let before = score().await;
    let (s, _) = post(&app, "/me/events", Some(&sara), partial).await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let moved = score().await - before;
    assert!((-0.25..-0.15).contains(&moved), "{moved}");
}
