//! Decision reels, how colleagues chose, series, topic packs and decision styles over HTTP,
//! against a fresh seeded database per test.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use reelearn_api::seed::{seed_demo, seed_demo_formats};
use reelearn_api::{build_router, AppState, Config};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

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

async fn patch(app: &App, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
    let (s, v, _) = call(app, Method::PATCH, path, Some(token), Some(body), &[]).await;
    (s, v)
}

async fn delete(app: &App, path: &str, token: &str) -> StatusCode {
    call(app, Method::DELETE, path, Some(token), None, &[])
        .await
        .0
}

/// Three options the way a decision reel stores them.
fn decision_options() -> Value {
    json!([
        { "key": "A", "text": "Refund in cash to keep the customer happy", "consequence": "The till is short tonight and nobody can explain why.", "grade": "poor", "traits": ["flexible", "customer_first"] },
        { "key": "B", "text": "Look the purchase up by card or phone", "consequence": "You find the sale in a minute and the customer leaves with store credit.", "grade": "best", "traits": ["by_the_book", "thorough"] },
        { "key": "C", "text": "Call the supervisor over", "consequence": "It is sorted, though the queue grows while you wait.", "grade": "acceptable", "traits": ["consults"] }
    ])
}

/// The first reel of Sara's day and its question, with the reel turned into a decision reel.
async fn sara_decision_reel(app: &App, pool: &PgPool, sara: &str) -> (String, String) {
    let (s, plan) = get(app, "/me/today", sara).await;
    assert_eq!(s, StatusCode::OK, "{plan}");
    let item = plan["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["kind"] == "reel")
        .expect("a new reel today")
        .clone();
    let reel_id = item["reel"]["id"].as_str().expect("reel").to_string();
    sqlx::query("UPDATE reels SET format = 'decision', outcome_script = 'Step by step, then a word to the supervisor.' WHERE id = $1::uuid")
        .bind(&reel_id)
        .execute(pool)
        .await
        .expect("format");
    sqlx::query("UPDATE questions SET options = $2, correct_key = 'B', explanation = 'Policy: look the purchase up first; cash refunds need proof.' WHERE reel_id = $1::uuid")
        .bind(&reel_id)
        .bind(decision_options())
        .execute(pool)
        .await
        .expect("options");
    let (s, reel) = get(app, &format!("/reels/{reel_id}"), sara).await;
    assert_eq!(s, StatusCode::OK, "{reel}");
    let question_id = reel["question"]["id"]
        .as_str()
        .expect("question")
        .to_string();
    (reel_id, question_id)
}

/// A decision reel: the learner never sees consequences, grades or traits before choosing; after
/// choosing they get the consequence of their own option, its grade and the policy line.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_decision_reel_hides_the_outcome_until_the_choice(pool: PgPool) {
    let app = app(pool.clone()).await;
    let sara = login(&app, SARA).await;
    let (reel_id, question_id) = sara_decision_reel(&app, &pool, &sara).await;

    let (_, reel) = get(&app, &format!("/reels/{reel_id}"), &sara).await;
    assert_eq!(reel["format"], "decision");
    let text = reel.to_string();
    for hidden in [
        "consequence",
        "grade",
        "traits",
        "correct_key",
        "by_the_book",
        "till is short",
    ] {
        assert!(
            !text.contains(hidden),
            "{hidden} leaked to the learner: {text}"
        );
    }
    assert_eq!(
        reel["question"]["options"].as_array().map(Vec::len),
        Some(3)
    );

    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&sara),
        json!({ "question_id": question_id, "chosen_key": "C" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["grade"], "acceptable");
    assert_eq!(
        out["consequence"],
        "It is sorted, though the queue grows while you wait."
    );
    assert_eq!(out["correct_key"], "B");
    assert_eq!(out["is_correct"], false);
    assert!(out["explanation"]
        .as_str()
        .expect("policy")
        .starts_with("Policy:"));
    // No clip was rendered for this reel, so none is offered.
    assert!(out["outcome_video_url"].is_null());
    assert!(out["outcome_duration_ms"].is_null());
    let text = out.to_string();
    assert!(
        !text.contains("till is short"),
        "another option's consequence leaked: {text}"
    );
    assert!(
        !text.contains("traits"),
        "traits are never sent to the phone: {text}"
    );
}

/// A lesson reel's answer carries none of the decision fields.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_lesson_answer_has_no_decision_fields(pool: PgPool) {
    let app = app(pool.clone()).await;
    let sara = login(&app, SARA).await;
    let (_, plan) = get(&app, "/me/today", &sara).await;
    let item = plan["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|i| i["kind"] == "reel")
        .expect("a reel")
        .clone();
    assert_eq!(item["reel"]["format"], "lesson");
    let q = &item["question"];
    let key = q["options"][0]["key"].as_str().expect("key");
    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&sara),
        json!({ "question_id": q["id"], "chosen_key": key }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert!(
        out["grade"].is_null() && out["consequence"].is_null(),
        "{out}"
    );
}

/// "62% of colleagues chose this": only after answering, only from ten people up, percentages
/// that add up, and nothing at all when the company switched colleague activity off.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn how_colleagues_chose_needs_ten_people_and_the_company_switch(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;
    let rizwan = login(&app, RIZWAN).await;
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "social_proof": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (reel_id, question_id) = sara_decision_reel(&app, &pool, &sara).await;

    // Eight colleagues so far: with Sara that is nine, still too few to show.
    let add = |from: i32, to: i32| {
        let pool = pool.clone();
        let reel_id = reel_id.clone();
        let question_id = question_id.clone();
        async move {
            sqlx::query(
                "INSERT INTO answers (tenant_id, user_id, question_id, reel_id, chosen_key, is_correct)
                 SELECT r.tenant_id, uuid_generate_v7(), $2::uuid, r.id,
                        CASE WHEN g % 4 = 0 THEN 'A' ELSE 'B' END, g % 4 <> 0
                 FROM reels r, generate_series($3::int, $4::int) g WHERE r.id = $1::uuid",
            )
            .bind(&reel_id)
            .bind(&question_id)
            .bind(from)
            .bind(to)
            .execute(&pool)
            .await
            .expect("answers");
        }
    };
    add(1, 8).await;
    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&sara),
        json!({ "question_id": question_id, "chosen_key": "B" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert!(
        out["choice_shares"].is_null(),
        "nine people is too few: {out}"
    );

    // More colleagues answer; the next person to answer sees the split.
    add(9, 20).await;
    let (s, reel) = get(&app, &format!("/reels/{reel_id}"), &rizwan).await;
    assert_eq!(s, StatusCode::OK, "{reel}");
    assert!(
        !reel.to_string().contains("choice_shares"),
        "never before answering"
    );
    let rizwan_q = reel["question"]["id"].clone();
    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&rizwan),
        json!({ "question_id": rizwan_q, "chosen_key": "C" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    let shares = out["choice_shares"].as_array().expect("shares").clone();
    assert_eq!(shares.len(), 3, "one line per option: {out}");
    let total: u64 = shares.iter().map(|s| s["pct"].as_u64().expect("pct")).sum();
    assert_eq!(total, 100, "{out}");
    let pct = |k: &str| {
        shares
            .iter()
            .find(|s| s["key"] == k)
            .and_then(|s| s["pct"].as_u64())
            .expect("key")
    };
    assert!(pct("B") > pct("A") && pct("A") > pct("C"), "{out}");
    assert!(pct("C") > 0, "Rizwan's own choice is counted: {out}");
    assert!(
        !out.to_string().contains("user_id"),
        "no names, no ids: {out}"
    );

    // The company switches colleague activity off: nothing is shown.
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "social_proof": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let noura_reel = get(&app, &format!("/reels/{reel_id}"), &admin).await.1;
    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&admin),
        json!({ "question_id": noura_reel["question"]["id"], "chosen_key": "B" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert!(out["choice_shares"].is_null(), "{out}");
}

/// The editor's rules for a decision reel: every option needs a consequence, the best option is
/// the correct one, grades and traits are checked, and a lesson keeps none of it.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn the_editor_checks_a_decision(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (_, list) = get(&app, "/admin/reels?limit=50", &admin).await;
    let reel_id = list["items"]
        .as_array()
        .expect("reels")
        .iter()
        .find(|r| r["status"] == "draft" || r["status"] == "in_review")
        .or_else(|| list["items"].as_array().and_then(|a| a.first()))
        .expect("a reel")["id"]
        .as_str()
        .expect("id")
        .to_string();
    let path = format!("/admin/reels/{reel_id}");

    // A decision without consequences is refused.
    let (s, v) = patch(
        &app,
        &path,
        &admin,
        json!({ "format": "decision", "question": { "prompt": "What do you do?", "options": [
            { "key": "A", "text": "Refund in cash" }, { "key": "B", "text": "Look it up" }, { "key": "C", "text": "Call the supervisor" }
        ], "correct_key": "B", "explanation": "Policy: look it up first." } }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // An unknown trait is refused.
    let mut bad = decision_options();
    bad[0]["traits"] = json!(["lazy"]);
    let (s, v) = patch(
        &app,
        &path,
        &admin,
        json!({ "format": "decision", "question": { "prompt": "What do you do?", "options": bad, "correct_key": "B", "explanation": "Policy." } }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // A complete one is stored; the correct option is graded best whatever was sent.
    let mut opts = decision_options();
    opts[1]["grade"] = json!("poor");
    opts[2].as_object_mut().expect("option").remove("grade");
    let (s, v) = patch(
        &app,
        &path,
        &admin,
        json!({ "format": "decision", "outcome_script": "Step by step.", "question": { "prompt": "What do you do?", "options": opts, "correct_key": "B", "explanation": "Policy: look it up first." } }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["format"], "decision");
    assert_eq!(v["outcome_script"], "Step by step.");
    let stored = v["question"]["options"].as_array().expect("options");
    assert_eq!(stored[1]["grade"], "best");
    assert_eq!(
        stored[2]["grade"], "poor",
        "an ungraded option is not the best one"
    );
    assert_eq!(stored[0]["traits"], json!(["customer_first", "flexible"]));
    assert_eq!(
        stored[0]["consequence"],
        "The till is short tonight and nobody can explain why."
    );

    // Back to a lesson: the extras are gone.
    let (s, v) = patch(&app, &path, &admin, json!({ "format": "lesson" })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["format"], "lesson");
    let text = v["question"].to_string();
    assert!(
        !text.contains("consequence") && !text.contains("traits"),
        "{text}"
    );
}

/// A decision reel is priced with two renders.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_decision_job_is_quoted_with_two_clips(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (source, topic): (uuid::Uuid, uuid::Uuid) = sqlx::query_as(
        "WITH t AS (SELECT id, tenant_id FROM topics ORDER BY created_at LIMIT 1),
              u AS (SELECT u.id FROM users u JOIN t ON t.tenant_id = u.tenant_id WHERE u.phone_e164 = $1),
              s AS (INSERT INTO sources (tenant_id, kind, title, prompt, created_by)
                    SELECT t.tenant_id, 'topic_prompt', 'Returns policy', 'Returns without a receipt', u.id FROM t, u RETURNING id)
         SELECT s.id, t.id FROM s, t",
    )
    .bind(NOURA)
    .fetch_one(&pool)
    .await
    .expect("a source and a topic");
    let body = |format: &str| json!({ "source_id": source, "topic_id": topic, "languages": ["en"], "reel_count": 2, "style": "motion", "format": format });
    let (s, lesson) = post(
        &app,
        "/admin/generation-jobs/quote",
        Some(&admin),
        body("lesson"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{lesson}");
    let (s, decision) = post(
        &app,
        "/admin/generation-jobs/quote",
        Some(&admin),
        body("decision"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{decision}");
    let render = |q: &Value| {
        q["breakdown"]
            .as_array()
            .expect("breakdown")
            .iter()
            .find(|l| l["step"] == "render")
            .and_then(|l| l["credits"].as_i64())
            .expect("render line")
    };
    assert_eq!(render(&decision), 2 * render(&lesson));
    assert!(decision["cost_credits"].as_i64() > lesson["cost_credits"].as_i64());
}

async fn published_reels(app: &App, admin: &str) -> Vec<String> {
    let (_, list) = get(app, "/admin/reels?limit=50", admin).await;
    list["items"]
        .as_array()
        .expect("reels")
        .iter()
        .filter(|r| r["status"] == "published")
        .filter_map(|r| r["id"].as_str().map(str::to_string))
        .collect()
}

/// Series: built by an admin, published only as a real path, followed by a learner with
/// progress, a next reel and an end.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_series_has_an_order_progress_and_an_end(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;
    let rizwan = login(&app, RIZWAN).await;
    let reels = published_reels(&app, &admin).await;
    assert!(reels.len() >= 3, "the demo has published reels");

    // Managers cannot build series.
    let (s, _) = post(
        &app,
        "/admin/series",
        Some(&rizwan),
        json!({ "title": "x" }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, made) = post(
        &app,
        "/admin/series",
        Some(&admin),
        json!({ "title": "First week in the store", "title_ar": "الأسبوع الأول في المتجر", "reel_ids": [reels[0]] }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let id = made["id"].as_str().expect("id").to_string();
    assert_eq!(made["status"], "draft");

    // A draft is not shown to learners, and one reel is not a series.
    let (_, mine) = get(&app, "/me/series", &sara).await;
    assert_eq!(mine["items"].as_array().map(Vec::len), Some(0), "{mine}");
    let (s, v) = patch(
        &app,
        &format!("/admin/series/{id}"),
        &admin,
        json!({ "status": "published" }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");

    // The same reel twice, or a reel that does not exist, is refused.
    let (s, _) = put(
        &app,
        &format!("/admin/series/{id}/reels"),
        &admin,
        json!({ "reel_ids": [reels[0], reels[0]] }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = put(
        &app,
        &format!("/admin/series/{id}/reels"),
        &admin,
        json!({ "reel_ids": [reels[0], uuid::Uuid::new_v4()] }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let order = vec![reels[2].clone(), reels[0].clone(), reels[1].clone()];
    let (s, v) = put(
        &app,
        &format!("/admin/series/{id}/reels"),
        &admin,
        json!({ "reel_ids": order }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let got: Vec<&str> = v["reels"]
        .as_array()
        .expect("reels")
        .iter()
        .filter_map(|r| r["reel_id"].as_str())
        .collect();
    assert_eq!(
        got,
        order.iter().map(String::as_str).collect::<Vec<_>>(),
        "order is kept"
    );
    let (s, v) = patch(
        &app,
        &format!("/admin/series/{id}"),
        &admin,
        json!({ "status": "published" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Sara sees it, not started.
    let (s, mine) = get(&app, "/me/series", &sara).await;
    assert_eq!(s, StatusCode::OK, "{mine}");
    let row = &mine["items"][0];
    assert_eq!(row["title"], "First week in the store");
    assert_eq!(row["title_ar"], "الأسبوع الأول في المتجر");
    assert_eq!(
        (row["total"].as_i64(), row["done"].as_i64()),
        (Some(3), Some(0))
    );
    assert_eq!(row["next_reel_id"], json!(order[0]));

    // She finishes the first reel: progress moves and the next reel is the second.
    let (s, _) = post(
        &app,
        "/me/watch",
        Some(&sara),
        json!({ "reel_id": order[0], "watched_ms": 30000, "completed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (s, one) = get(&app, &format!("/me/series/{id}"), &sara).await;
    assert_eq!(s, StatusCode::OK, "{one}");
    assert_eq!(one["done"], 1);
    assert_eq!(one["next_reel_id"], json!(order[1]));
    let done: Vec<bool> = one["reels"]
        .as_array()
        .expect("reels")
        .iter()
        .map(|r| r["done"] == true)
        .collect();
    assert_eq!(done, vec![true, false, false]);
    // A started series brings its next part to the front of practice (only a colleague's share goes before it).
    let (s, v) = put(
        &app,
        "/admin/engine",
        &admin,
        json!({ "practice_outside_work_hours": true, "exploration_rate": 0.0 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, batch) = get(&app, "/me/next?limit=3", &sara).await;
    assert_eq!(s, StatusCode::OK, "{batch}");
    let items = batch["items"].as_array().expect("items");
    let at = items
        .iter()
        .position(|i| i["reason"] == "series")
        .expect("the next part is in the batch");
    assert_eq!(items[at]["reel"]["id"], json!(order[1]));
    assert!(
        items[..at].iter().all(|i| i["reason"] == "shared"),
        "only shares go first"
    );

    // Answering a reel's question finishes it too, even when the clip was cut short.
    let (_, second) = get(&app, &format!("/reels/{}", order[1]), &sara).await;
    let q = &second["question"];
    let (s, v) = post(
        &app,
        "/me/answers",
        Some(&sara),
        json!({ "question_id": q["id"], "chosen_key": q["options"][0]["key"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, one) = get(&app, &format!("/me/series/{id}"), &sara).await;
    assert_eq!(
        (one["done"].as_i64(), one["next_reel_id"].clone()),
        (Some(2), json!(order[2]))
    );
    // She watches the last one: the series ends.
    let (s, _) = post(
        &app,
        "/me/watch",
        Some(&sara),
        json!({ "reel_id": order[2], "watched_ms": 30000, "completed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::ACCEPTED);
    let (_, one) = get(&app, &format!("/me/series/{id}"), &sara).await;
    assert_eq!(one["done"], 3);
    assert!(
        one["next_reel_id"].is_null(),
        "a finished series has no next reel: {one}"
    );

    // A published series cannot be emptied below a path; archived, it leaves the phone.
    let (s, _) = put(
        &app,
        &format!("/admin/series/{id}/reels"),
        &admin,
        json!({ "reel_ids": [order[0]] }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (_, still) = get(&app, &format!("/admin/series/{id}"), &admin).await;
    assert_eq!(still["reel_count"], 3, "the refused change was not kept");
    let (s, _) = patch(
        &app,
        &format!("/admin/series/{id}"),
        &admin,
        json!({ "status": "archived" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, mine) = get(&app, "/me/series", &sara).await;
    assert_eq!(mine["items"].as_array().map(Vec::len), Some(0));
    let (s, _) = get(&app, &format!("/me/series/{id}"), &sara).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        delete(&app, &format!("/admin/series/{id}"), &admin).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        published_reels(&app, &admin).await.len(),
        reels.len(),
        "deleting a series keeps its reels"
    );
}

/// A second company, signed in as its admin.
async fn other_company(app: &App) -> (String, String) {
    let (s, created) = post(app, "/tenants", None, json!({ "company_name": "Other Co", "slug": "otherco", "admin_name": "Omar", "admin_email": "omar@otherco.example", "admin_phone": "+966511111111", "default_language": "en", "region": "ksa" })).await;
    assert_eq!(s, StatusCode::CREATED, "{created}");
    let challenge = created["challenge_id"].as_str().expect("challenge");
    let (s, tokens) = post(app, "/auth/otp/verify", None, json!({ "challenge_id": challenge, "code": "1234", "device": { "device_id": "web", "platform": "web" } })).await;
    assert_eq!(s, StatusCode::OK, "{tokens}");
    let token = tokens["access_token"].as_str().expect("token").to_string();
    let (_, t) = get(app, "/admin/tenant", &token).await;
    (token, t["id"].as_str().expect("tenant id").to_string())
}

/// Topic packs: the operator snapshots topics, decides who may install, and a company's
/// install lands as content awaiting that company's own review.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_pack_is_granted_installed_once_and_arrives_in_review(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (omar, other_id) = other_company(&app).await;
    let (_, me) = get(&app, "/admin/tenant", &admin).await;
    let source_tenant = me["id"].as_str().expect("tenant").to_string();
    let (_, topics) = get(&app, "/admin/topics", &admin).await;
    let topic_ids: Vec<Value> = topics
        .as_array()
        .expect("topics")
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    let reels = published_reels(&app, &admin).await;

    // A series fully inside the pack travels with it.
    let (s, made) = post(
        &app,
        "/admin/series",
        Some(&admin),
        json!({ "title": "Returns, start to finish", "reel_ids": [reels[0], reels[1]] }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{made}");
    let (s, v) = patch(
        &app,
        &format!("/admin/series/{}", made["id"].as_str().expect("id")),
        &admin,
        json!({ "status": "published" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Only the people who run the platform make packs.
    let body = json!({ "tenant_id": source_tenant, "topic_ids": topic_ids, "name": "Retail essentials", "name_ar": "أساسيات التجزئة", "description": "Returns, safety and service." });
    let (s, _) = post(&app, "/platform/packs", Some(&omar), body.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, pack) = post(&app, "/platform/packs", Some(&admin), body.clone()).await;
    assert_eq!(s, StatusCode::CREATED, "{pack}");
    let pack_id = pack["id"].as_str().expect("id").to_string();
    assert_eq!(pack["slug"], "retail-essentials");
    assert_eq!(pack["status"], "draft");
    assert_eq!(
        pack["reel_count"].as_i64(),
        Some(reels.len() as i64),
        "every published reel is in: {pack}"
    );
    assert!(
        !pack.to_string().contains("payload"),
        "the snapshot itself is not listed"
    );
    let (s, v) = post(&app, "/platform/packs", Some(&admin), body).await;
    assert_eq!(s, StatusCode::CONFLICT, "the slug is taken: {v}");

    // A draft pack is not offered; published but not granted, still not offered.
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert_eq!(
        offered["items"].as_array().map(Vec::len),
        Some(0),
        "{offered}"
    );
    let (s, v) = patch(
        &app,
        &format!("/platform/packs/{pack_id}"),
        &admin,
        json!({ "status": "published" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert_eq!(
        offered["items"].as_array().map(Vec::len),
        Some(0),
        "{offered}"
    );
    let (s, _) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::NOT_FOUND,
        "a pack you were not granted does not exist for you"
    );

    // Granted: offered, installed once.
    let (s, v) = put(
        &app,
        &format!("/platform/packs/{pack_id}/grants"),
        &admin,
        json!({ "tenant_ids": [other_id, uuid::Uuid::new_v4()] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["granted_to"],
        json!([other_id]),
        "ids that are not companies are ignored"
    );
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert_eq!(offered["items"][0]["name"], "Retail essentials");
    assert!(offered["items"][0]["installed_at"].is_null());
    let (s, done) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{done}");
    assert_eq!(done["reels"].as_i64(), Some(reels.len() as i64));
    assert_eq!(done["series"], 1);
    let (s, v) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert!(offered["items"][0]["installed_at"].is_string());

    // What arrived: the company's own copies, in review, nothing mandatory, series as a draft.
    let (_, list) = get(&app, "/admin/reels?limit=50", &omar).await;
    let arrived = list["items"].as_array().expect("reels");
    assert_eq!(arrived.len(), reels.len());
    assert!(arrived.iter().all(|r| r["status"] == "in_review"), "{list}");
    assert!(
        arrived
            .iter()
            .all(|r| !reels.contains(&r["id"].as_str().unwrap_or_default().to_string())),
        "copies, not the originals"
    );
    let (_, their_topics) = get(&app, "/admin/topics", &omar).await;
    let theirs = their_topics.as_array().expect("topics");
    assert!(
        !theirs.is_empty() && theirs.iter().all(|t| t["is_mandatory"] == false),
        "{their_topics}"
    );
    let (_, their_series) = get(&app, "/admin/series", &omar).await;
    assert_eq!(their_series["items"][0]["status"], "draft");
    assert_eq!(their_series["items"][0]["reel_count"], 2);
    let (_, one) = get(
        &app,
        &format!("/admin/reels/{}", arrived[0]["id"].as_str().expect("id")),
        &omar,
    )
    .await;
    assert!(
        one["question"]["prompt"].is_string(),
        "questions travel with their reels: {one}"
    );
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE action = 'pack.install' AND tenant_id = $1::uuid",
    )
    .bind(&other_id)
    .fetch_one(&pool)
    .await
    .expect("audit");
    assert_eq!(audits, 1);
    // The source company's library is untouched.
    assert_eq!(published_reels(&app, &admin).await.len(), reels.len());

    // An installed pack is retired, not deleted.
    assert_eq!(
        delete(&app, &format!("/platform/packs/{pack_id}"), &admin).await,
        StatusCode::CONFLICT
    );
    let (s, v) = patch(
        &app,
        &format!("/platform/packs/{pack_id}"),
        &admin,
        json!({ "status": "retired" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["installs"], 1);
}

/// Decision styles ("how someone tends to decide"): the person always sees their own, the
/// company only after switching it on and confirming employees were told, and opting out of
/// personalisation empties it.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn decision_styles_are_opt_in_and_the_person_sees_their_own(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let sara = login(&app, SARA).await;
    let (reel_id, question_id) = sara_decision_reel(&app, &pool, &sara).await;
    let (_, me) = get(&app, "/me", &sara).await;
    let sara_id = me["id"].as_str().expect("id").to_string();

    // Nothing to say yet.
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert!(mine["decision_style"].is_null(), "{mine}");
    assert_eq!(mine["decision_style_visible_to_company"], false);

    // Nine first-try decisions, all the by-the-book, thorough option.
    sqlx::query(
        "INSERT INTO answers (tenant_id, user_id, question_id, reel_id, chosen_key, is_correct, attempt_no)
         SELECT r.tenant_id, $2::uuid, $3::uuid, r.id, 'B', true, 1 FROM reels r, generate_series(1, 9) WHERE r.id = $1::uuid",
    )
    .bind(&reel_id)
    .bind(&sara_id)
    .bind(&question_id)
    .execute(&pool)
    .await
    .expect("answers");
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    let style = &mine["decision_style"];
    assert_eq!(style["decisions"], 9, "{mine}");
    assert!(
        ["by_the_book", "thorough"].contains(&style["style"].as_str().expect("style")),
        "{mine}"
    );
    let rules = style["axes"]
        .as_array()
        .expect("axes")
        .iter()
        .find(|a| a["axis"] == "rules")
        .expect("rules axis")
        .clone();
    assert_eq!(
        (
            rules["lean"].as_str(),
            rules["position"].as_i64(),
            rules["choices"].as_i64()
        ),
        (Some("low"), Some(0), Some(9))
    );
    assert!(
        !mine.to_string().contains("chosen_key"),
        "no individual answers: {mine}"
    );

    // Profiles on, decision styles still off: the admin sees the profile without it.
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true, "employees_informed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["decision_styles"], false);
    let (s, theirs) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    assert_eq!(s, StatusCode::OK, "{theirs}");
    assert!(theirs["decision_style"].is_null(), "{theirs}");

    // Switching decision styles on needs the confirmation of its own.
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true, "decision_styles": true }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true, "decision_styles": true, "employees_informed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["decision_styles"], true);
    let (_, theirs) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert_eq!(
        theirs["decision_style"], mine["decision_style"],
        "the person sees what the company sees"
    );
    assert_eq!(mine["decision_style_visible_to_company"], true);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'profiles.update'")
            .fetch_one(&pool)
            .await
            .expect("audit");
    assert_eq!(audited, 2, "each switch is in the audit log");

    // Sara opts out of personalisation: it is gone for her and for the company.
    let (s, v) = put(
        &app,
        "/me/personalization",
        &sara,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, theirs) = get(&app, &format!("/admin/profiles/{sara_id}"), &admin).await;
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert!(theirs["decision_style"].is_null() && mine["decision_style"].is_null());
    let (s, v) = put(
        &app,
        "/me/personalization",
        &sara,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Profiles off takes decision styles off with it; they do not come back by themselves.
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["decision_styles"], false);
    let (s, v) = put(
        &app,
        "/admin/profiles/settings",
        &admin,
        json!({ "enabled": true, "employees_informed": true }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["decision_styles"], false, "{v}");
    let (_, mine) = get(&app, "/me/profile", &sara).await;
    assert!(mine["decision_style"].is_object(), "still hers to see");
    assert_eq!(mine["decision_style_visible_to_company"], false);
}

/// The `seed` command's demo content for these formats: a decision reel a learner can play to
/// the end, and a series on the phone. Running it twice changes nothing.
#[sqlx::test(migrations = "../../../db/migrations")]
async fn the_demo_has_a_decision_reel_and_a_series(pool: PgPool) {
    let prefix = format!("test:{}:", uuid::Uuid::new_v4().simple());
    let state = AppState::for_tests(
        Config::for_tests("postgres://unused"),
        pool.clone(),
        &prefix,
    )
    .await
    .expect("state");
    seed_demo(&state).await.expect("seed");
    let first = seed_demo_formats(&state).await.expect("formats");
    assert!(first.contains("added"), "{first}");
    let again = seed_demo_formats(&state).await.expect("formats again");
    assert!(again.contains("nothing changed"), "{again}");
    let app = App {
        router: build_router(state),
    };
    let sara = login(&app, SARA).await;

    let (s, mine) = get(&app, "/me/series", &sara).await;
    assert_eq!(s, StatusCode::OK, "{mine}");
    assert_eq!(mine["items"].as_array().map(Vec::len), Some(1), "{mine}");
    assert!(mine["items"][0]["total"].as_i64().unwrap_or(0) >= 2);

    let (reel_id,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM reels WHERE format = 'decision'")
            .fetch_one(&pool)
            .await
            .expect("one decision reel");
    let (s, reel) = get(&app, &format!("/reels/{reel_id}"), &sara).await;
    assert_eq!(s, StatusCode::OK, "{reel}");
    assert_eq!(reel["format"], "decision");
    assert!(!reel.to_string().contains("consequence"));
    let (s, out) = post(
        &app,
        "/me/answers",
        Some(&sara),
        json!({ "question_id": reel["question"]["id"], "chosen_key": "A" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{out}");
    assert_eq!(out["grade"], "poor");
    assert!(
        out["consequence"].as_str().is_some_and(|c| !c.is_empty()),
        "{out}"
    );
    assert!(
        out["outcome_video_url"].is_string(),
        "the demo reel has its second clip: {out}"
    );
    assert_eq!(out["outcome_duration_ms"], 15000);
}

// ---------------------------------------------------------------- paid packs

/// A stand-in for Moyasar: it makes invoices and says "paid" when the test tells it to.
#[derive(Clone, Default)]
struct Moyasar {
    invoices: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    cancelled: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Moyasar {
    /// The customer pays `amount` on the invoice.
    fn pay(&self, id: &str, amount: i64) {
        for inv in self.invoices.lock().unwrap().iter_mut() {
            if inv["id"] == id {
                inv["status"] = json!("paid");
                inv["amount"] = json!(amount);
                inv["payments"] = json!([{ "id": "pay_77", "status": "paid" }]);
            }
        }
    }
}

async fn moyasar() -> (Moyasar, String) {
    use axum::extract::{Path as P, State as S};
    use axum::routing::{get as g, post as p, put as u};
    let m = Moyasar::default();
    let authed = |h: &axum::http::HeaderMap| {
        // HTTP Basic, the secret key as the user name and no password.
        h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Basic c2tfdGVzdF9hYmM6")
    };
    let refuse = || {
        (
            StatusCode::UNAUTHORIZED,
            axum::Json(
                json!({ "type": "authentication_error", "message": "Invalid authorization credentials" }),
            ),
        )
    };
    let router = Router::new()
        .route(
            "/invoices",
            p(
                move |S(m): S<Moyasar>,
                      h: axum::http::HeaderMap,
                      axum::Json(b): axum::Json<Value>| async move {
                    if !authed(&h) {
                        return refuse();
                    }
                    let mut all = m.invoices.lock().unwrap();
                    let id = format!("inv_{}", all.len() + 1);
                    let mut inv = b.clone();
                    inv["id"] = json!(id);
                    inv["status"] = json!("initiated");
                    inv["url"] = json!(format!("https://pay.example/{id}"));
                    inv["payments"] = json!([]);
                    all.push(inv.clone());
                    (StatusCode::CREATED, axum::Json(inv))
                },
            )
            .get(move |h: axum::http::HeaderMap| async move {
                if authed(&h) {
                    (StatusCode::OK, axum::Json(json!({ "invoices": [] })))
                } else {
                    refuse()
                }
            }),
        )
        .route(
            "/invoices/{id}",
            g(move |S(m): S<Moyasar>, P(id): P<String>| async move {
                match m
                    .invoices
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|i| i["id"] == id.as_str())
                {
                    Some(i) => (StatusCode::OK, axum::Json(i.clone())),
                    None => (
                        StatusCode::NOT_FOUND,
                        axum::Json(json!({ "message": "not found" })),
                    ),
                }
            }),
        )
        .route(
            "/invoices/{id}/cancel",
            u(move |S(m): S<Moyasar>, P(id): P<String>| async move {
                m.cancelled.lock().unwrap().push(id);
                axum::Json(json!({}))
            }),
        )
        .with_state(m.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, router).await.expect("serve") });
    (m, format!("http://{addr}"))
}

/// A published pack for sale to every company at SAR 1,000 before VAT.
async fn priced_pack(app: &App, admin: &str) -> String {
    let (_, me) = get(app, "/admin/tenant", admin).await;
    let (_, topics) = get(app, "/admin/topics", admin).await;
    let topic_ids: Vec<Value> = topics
        .as_array()
        .expect("topics")
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    let (s, pack) = post(app, "/platform/packs", Some(admin), json!({ "tenant_id": me["id"], "topic_ids": topic_ids, "name": "Customer service", "open_to_all": true })).await;
    assert_eq!(s, StatusCode::CREATED, "{pack}");
    let id = pack["id"].as_str().expect("id").to_string();
    assert_eq!(
        pack["price_halalas"], 0,
        "a pack is free until it is priced"
    );
    let (s, _) = patch(
        app,
        &format!("/platform/packs/{id}"),
        admin,
        json!({ "price_halalas": 50 }),
    )
    .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "under one riyal cannot be charged"
    );
    let (s, v) = patch(
        app,
        &format!("/platform/packs/{id}"),
        admin,
        json!({ "status": "published", "price_halalas": 100_000 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["price_halalas"], 100_000);
    id
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_priced_pack_is_paid_by_bank_transfer_before_it_installs(pool: PgPool) {
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (omar, _) = other_company(&app).await;
    let pack_id = priced_pack(&app, &admin).await;
    let (s, v) = put(
        &app,
        "/platform/integrations/payments",
        &admin,
        json!({ "bank_details": "Bank X, IBAN SA00 0000", "vat_percent": "15" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Offered with its price and VAT, not installable yet, and no card payment without a key.
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    let p = &offered["items"][0];
    assert_eq!(
        (
            p["price_halalas"].as_i64(),
            p["vat_halalas"].as_i64(),
            p["total_halalas"].as_i64()
        ),
        (Some(100_000), Some(15_000), Some(115_000)),
        "{p}"
    );
    assert_eq!(p["entitled"], false);
    assert_eq!(p["online_payment"], false);
    let (s, _) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);
    let (s, v) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "online", "return_url": "http://localhost:3000/packs" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // An order by bank transfer shows where to pay and what to quote.
    let (s, order) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "bank_transfer" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{order}");
    assert_eq!(order["status"], "pending");
    assert_eq!(order["total_halalas"], 115_000);
    assert_eq!(order["bank_details"], "Bank X, IBAN SA00 0000");
    assert!(order["reference"].as_str().unwrap().starts_with("RL-"));
    let order_id = order["id"].as_str().unwrap().to_string();
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert_eq!(offered["items"][0]["order"]["id"], order["id"]);

    // Ordering again replaces the open order instead of piling up.
    let (s, second) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "bank_transfer" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, mine) = get(&app, "/admin/pack-orders", &omar).await;
    let statuses: Vec<&str> = mine["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, vec!["pending", "cancelled"]);
    assert_ne!(second["id"].as_str().unwrap(), order_id);
    let order_id = second["id"].as_str().unwrap().to_string();

    // A company cannot settle its own order, and sees only its own.
    let (s, _) = post(
        &app,
        &format!("/platform/pack-orders/{order_id}/mark-paid"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (_, theirs) = get(&app, "/admin/pack-orders", &admin).await;
    assert_eq!(theirs["items"].as_array().map(Vec::len), Some(0));
    let (s, _) = post(
        &app,
        &format!("/admin/pack-orders/{order_id}/cancel"),
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // The operator sees it with the company's name and confirms the transfer.
    let (_, all) = get(&app, "/platform/pack-orders", &admin).await;
    assert_eq!(all["items"][0]["tenant_name"], "Other Co");
    let (s, paid) = post(
        &app,
        &format!("/platform/pack-orders/{order_id}/mark-paid"),
        Some(&admin),
        json!({ "note": "transfer 4471" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{paid}");
    assert_eq!(paid["status"], "paid");
    assert!(paid["bank_details"].is_null(), "nothing left to pay");
    let (s, _) = post(
        &app,
        &format!("/platform/pack-orders/{order_id}/mark-paid"),
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Now it installs, and it cannot be bought twice.
    let (_, offered) = get(&app, "/admin/packs", &omar).await;
    assert_eq!(offered["items"][0]["entitled"], true);
    assert!(offered["items"][0]["order"].is_null());
    let (s, done) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{done}");
    let (s, _) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "bank_transfer" }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        delete(&app, &format!("/platform/packs/{pack_id}"), &admin).await,
        StatusCode::CONFLICT
    );
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn a_priced_pack_is_paid_online_only_when_the_provider_says_so(pool: PgPool) {
    let (bank, base) = moyasar().await;
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (omar, _) = other_company(&app).await;
    let pack_id = priced_pack(&app, &admin).await;
    let (s, v) = put(
        &app,
        "/platform/integrations/payments",
        &admin,
        json!({ "secret_key": "sk_test_abc", "webhook_secret": "hook-1", "base_url": base }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let saved = v
        .as_array()
        .expect("list")
        .iter()
        .find(|i| i["kind"] == "payments")
        .cloned()
        .expect("payments row");
    assert_eq!(saved["status"], "connected", "{saved}");
    assert_eq!(saved["public_config"]["secret_key"], "••••");
    assert_eq!(saved["public_config"]["webhook_secret"], "••••");
    let (s, t) = post(
        &app,
        "/platform/integrations/payments/test",
        Some(&admin),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(t["ok"], true, "{t}");
    // The payment account is the platform's: a company cannot set one.
    let (s, _) = put(
        &app,
        "/admin/integrations/payments",
        &omar,
        json!({ "secret_key": "sk_test_abc" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // The buyer may only be sent back to the console.
    let (s, _) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "online", "return_url": "https://evil.example/x" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, order) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "online", "return_url": "http://localhost:3000/packs" }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{order}");
    assert_eq!(order["checkout_url"], "https://pay.example/inv_1");
    let order_id = order["id"].as_str().unwrap().to_string();
    let sent = bank.invoices.lock().unwrap()[0].clone();
    assert_eq!(sent["amount"], 115_000);
    assert_eq!(sent["currency"], "SAR");
    assert_eq!(
        sent["callback_url"],
        "http://localhost:8080/v1/webhooks/moyasar"
    );
    assert_eq!(
        sent["success_url"],
        format!("http://localhost:3000/packs?order={order_id}")
    );
    assert_eq!(sent["metadata"]["reference"], order["reference"]);

    // Coming back from the payment page proves nothing: Moyasar still says unpaid.
    let (s, o) = post(
        &app,
        &format!("/admin/pack-orders/{order_id}/refresh"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(o["status"], "pending");
    // Neither does a message claiming to be paid, nor one with the wrong secret.
    let (s, _) = post(
        &app,
        "/webhooks/moyasar",
        None,
        json!({ "id": "inv_1", "status": "paid", "amount": 115_000 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = post(&app, "/webhooks/moyasar", None, json!({ "type": "payment_paid", "secret_token": "guess", "data": { "invoice_id": "inv_1" } })).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::PAYMENT_REQUIRED);

    // Paid, but less than the total: nothing is granted.
    bank.pay("inv_1", 100);
    let (_, o) = post(
        &app,
        &format!("/admin/pack-orders/{order_id}/refresh"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(o["status"], "pending", "{o}");

    // Paid in full: the webhook is enough, with no one signed in.
    bank.pay("inv_1", 115_000);
    let (s, _) = post(&app, "/webhooks/moyasar", None, json!({ "type": "payment_paid", "secret_token": "hook-1", "data": { "id": "pay_77", "invoice_id": "inv_1" } })).await;
    assert_eq!(s, StatusCode::OK);
    let (_, mine) = get(&app, "/admin/pack-orders", &omar).await;
    assert_eq!(mine["items"][0]["status"], "paid");
    assert!(mine["items"][0]["checkout_url"].is_null());
    let (s, done) = post(
        &app,
        &format!("/admin/packs/{pack_id}/install"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{done}");
    // An unknown invoice is answered the same way.
    let (s, _) = post(&app, "/webhooks/moyasar", None, json!({ "id": "inv_999" })).await;
    assert_eq!(s, StatusCode::OK);
}

#[sqlx::test(migrations = "../../../db/migrations")]
async fn cancelling_an_online_order_closes_its_payment_page(pool: PgPool) {
    let (bank, base) = moyasar().await;
    let app = app(pool.clone()).await;
    let admin = login(&app, NOURA).await;
    let (omar, _) = other_company(&app).await;
    let pack_id = priced_pack(&app, &admin).await;
    let (s, _) = put(
        &app,
        "/platform/integrations/payments",
        &admin,
        json!({ "secret_key": "sk_test_abc", "base_url": base }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, order) = post(
        &app,
        &format!("/admin/packs/{pack_id}/orders"),
        Some(&omar),
        json!({ "method": "online", "return_url": "http://localhost:3000/packs" }),
    )
    .await;
    let order_id = order["id"].as_str().unwrap().to_string();
    let (s, o) = post(
        &app,
        &format!("/admin/pack-orders/{order_id}/cancel"),
        Some(&omar),
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{o}");
    assert_eq!(o["status"], "cancelled");
    assert_eq!(
        bank.cancelled.lock().unwrap().clone(),
        vec!["inv_1".to_string()]
    );

    // Money that arrives for a closed order still counts: the customer paid.
    bank.pay("inv_1", 115_000);
    let (s, _) = post(&app, "/webhooks/moyasar", None, json!({ "id": "inv_1" })).await;
    assert_eq!(s, StatusCode::OK);
    let (_, mine) = get(&app, "/admin/pack-orders", &omar).await;
    assert_eq!(mine["items"][0]["status"], "paid");

    // A wrong key is refused when the order is placed, and no order is left behind.
    let (omar2_pack, _) = (priced_pack_named(&app, &admin, "Safety").await, ());
    let (s, _) = put(
        &app,
        "/platform/integrations/payments",
        &admin,
        json!({ "secret_key": "sk_test_wrong" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = post(
        &app,
        &format!("/admin/packs/{omar2_pack}/orders"),
        Some(&omar),
        json!({ "method": "online", "return_url": "http://localhost:3000/packs" }),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert!(v.to_string().contains("refused the secret key"), "{v}");
    let (_, mine) = get(&app, "/admin/pack-orders", &omar).await;
    assert_eq!(mine["items"].as_array().map(Vec::len), Some(1));
}

async fn priced_pack_named(app: &App, admin: &str, name: &str) -> String {
    let (_, me) = get(app, "/admin/tenant", admin).await;
    let (_, topics) = get(app, "/admin/topics", admin).await;
    let topic_ids: Vec<Value> = topics
        .as_array()
        .expect("topics")
        .iter()
        .map(|t| t["id"].clone())
        .collect();
    let (s, pack) = post(
        app,
        "/platform/packs",
        Some(admin),
        json!({ "tenant_id": me["id"], "topic_ids": topic_ids, "name": name, "open_to_all": true }),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{pack}");
    let id = pack["id"].as_str().expect("id").to_string();
    let (s, _) = patch(
        app,
        &format!("/platform/packs/{id}"),
        admin,
        json!({ "status": "published", "price_halalas": 20_000 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    id
}
