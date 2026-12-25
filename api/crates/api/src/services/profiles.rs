//! Learning profiles: what the engine has learnt about how each person likes to learn.
//!
//! One function builds the profile, and both the person (`GET /me/profile`) and, when the
//! company has switched profiles on, its admins (`GET /admin/profiles/{id}`) get exactly that.
//! It is made of aggregates and bands: no individual answers, no timeline, no scores to rank
//! people by. A person who switched personalisation off has no profile for anyone to open.
//! The rules for each label are in `reelearn_domain::engine::profile`.

use crate::error::ApiError;
use crate::services::engine::interest_level;
use chrono::{DateTime, NaiveDate, Utc};
use reelearn_db::engine as loader;
use reelearn_db::repos::engine::{self as engine_repo, Scope};
use reelearn_db::repos::users::UserRow;
use reelearn_db::repos::{learning, profiles as repo, topics};
use reelearn_db::settings::TenantSettings;
use reelearn_db::TenantTx;
use reelearn_domain::decision::DecisionStyle;
use reelearn_domain::engine::profile::{
    self as rules, Activity, Bucket, Confidence, EngagementLevel, Mastery, Preference, Rhythm,
    StyleCounts,
};
use reelearn_domain::engine::{self as eng, band_of};
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

/// Days of activity a profile looks back over.
pub const WINDOW_DAYS: i32 = 90;
/// Groups smaller than this are not broken out in company-wide counts.
pub const MIN_GROUP: usize = 3;

const BAND_KEYS: [&str; 5] = ["under_20s", "20_35s", "35_50s", "50_70s", "over_70s"];

#[derive(Debug, Serialize)]
pub struct Evidence {
    /// Interest signals the profile rests on.
    pub signals: u32,
    pub confidence: Confidence,
    pub window_days: i32,
}

#[derive(Debug, Serialize)]
pub struct Engagement {
    pub level: EngagementLevel,
    /// `low`, `medium` or `high`: how likely the person is to stop learning soon.
    pub drop_off_risk: &'static str,
    pub active_days_28: u32,
    pub sessions_28: u32,
    pub minutes_28: f32,
    pub streak_current: u32,
    pub last_active_on: Option<NaiveDate>,
}

#[derive(Debug, Serialize)]
pub struct InterestLine {
    pub topic_id: Uuid,
    pub name: String,
    /// 0 to 100.
    pub interest: i32,
    /// `follow` or `mute` when the person chose it themselves; otherwise the line is inferred.
    pub chosen: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TagLine {
    pub tag: String,
    pub interest: i32,
}

#[derive(Debug, Serialize)]
pub struct MasteryLine {
    pub topic_id: Uuid,
    pub name: String,
    pub level: Mastery,
    pub next_review_on: Option<NaiveDate>,
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub reel_id: Uuid,
    pub title: String,
    pub topic: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct Person {
    pub id: Uuid,
    pub full_name: String,
    pub job_title: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LearnerProfile {
    pub person: Person,
    /// Whether the company's admins can open this profile.
    pub visible_to_company: bool,
    /// False when the person switched personalisation off: nothing below is filled in.
    pub personalized: bool,
    pub evidence: Evidence,
    pub engagement: Engagement,
    pub interests: Vec<InterestLine>,
    pub tags: Vec<TagLine>,
    pub length: Preference,
    pub style: Preference,
    pub rhythm: Rhythm,
    pub traits: Vec<&'static str>,
    pub mastery: Vec<MasteryLine>,
    pub suggestions: Vec<Suggestion>,
    /// How the person tends to choose in decision reels, once there is enough to say so.
    /// The person always sees their own; the company only with its decision-style switch on.
    pub decision_style: Option<DecisionStyle>,
    pub decision_style_visible_to_company: bool,
}

fn n(v: i64) -> u32 {
    u32::try_from(v.max(0)).unwrap_or(u32::MAX)
}

fn risk_band(risk: f32) -> &'static str {
    if risk >= 0.6 {
        "high"
    } else if risk >= 0.3 {
        "medium"
    } else {
        "low"
    }
}

fn activity_of(row: &repo::ActivityRow, today: NaiveDate) -> Activity {
    Activity {
        tenure_days: n((today - row.joined_on).num_days()),
        days_since_active: row.last_active_on.map(|d| n((today - d).num_days())),
        active_days_28: n(row.active_days_28),
        active_days_prev_28: n(row.active_days_prev_28),
        minutes_28: row.watched_ms_28 as f32 / 60_000.0,
        sessions_28: n(row.sessions_28),
        streak_current: n(i64::from(row.streak_current)),
    }
}

fn engagement_of(row: &repo::ActivityRow, today: NaiveDate) -> Engagement {
    let a = activity_of(row, today);
    Engagement {
        level: rules::engagement_level(&a),
        drop_off_risk: risk_band(rules::drop_off_risk(&a)),
        active_days_28: a.active_days_28,
        sessions_28: a.sessions_28,
        minutes_28: (a.minutes_28 * 10.0).round() / 10.0,
        streak_current: a.streak_current,
        last_active_on: row.last_active_on,
    }
}

/// Who is looking at a profile: the person themself, or their company's admin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    Person,
    Company,
}

/// The decision style a viewer may see. Never for someone who switched personalisation off.
async fn decision_style_for(
    tx: &mut TenantTx,
    settings: &TenantSettings,
    user: &UserRow,
    viewer: Viewer,
) -> Result<Option<DecisionStyle>, ApiError> {
    let shared = settings.profiles.enabled && settings.profiles.decision_styles;
    if !user.personalized || (viewer == Viewer::Company && !shared) {
        return Ok(None);
    }
    let (decisions, rows) =
        reelearn_db::repos::learning::decision_trait_counts(tx.conn(), user.id).await?;
    let counts: HashMap<String, u32> = rows.into_iter().map(|(k, v)| (k, n(v))).collect();
    Ok(reelearn_domain::decision::decision_style(
        &counts,
        n(decisions),
    ))
}

/// Build one person's profile. `visible_to_company` is the company's switch.
pub async fn build(
    tx: &mut TenantTx,
    settings: &TenantSettings,
    timezone: &str,
    today: NaiveDate,
    user: &UserRow,
    now: DateTime<Utc>,
    viewer: Viewer,
) -> Result<LearnerProfile, ApiError> {
    let es = &settings.engine;
    let decision_style = decision_style_for(tx, settings, user, viewer).await?;
    let decision_style_visible_to_company =
        settings.profiles.enabled && settings.profiles.decision_styles;
    let row = repo::activity(tx.conn(), timezone, today, Some(user.id))
        .await?
        .into_iter()
        .next();
    let person = Person {
        id: user.id,
        full_name: user.full_name.clone(),
        job_title: user.job_title.clone(),
        location: user.location.clone(),
    };
    let engagement = match &row {
        Some(r) => engagement_of(r, today),
        None => Engagement {
            level: EngagementLevel::New,
            drop_off_risk: "low",
            active_days_28: 0,
            sessions_28: 0,
            minutes_28: 0.0,
            streak_current: 0,
            last_active_on: None,
        },
    };
    let empty_pref = || Preference {
        preferred: None,
        buckets: Vec::new(),
    };
    if !user.personalized {
        // The person asked not to be profiled: activity only, which reports already show.
        return Ok(LearnerProfile {
            person,
            visible_to_company: settings.profiles.enabled,
            personalized: false,
            evidence: Evidence {
                signals: 0,
                confidence: Confidence::None,
                window_days: WINDOW_DAYS,
            },
            engagement,
            interests: Vec::new(),
            tags: Vec::new(),
            length: empty_pref(),
            style: empty_pref(),
            rhythm: rules::rhythm(&[0; 24], &[0; 7]),
            traits: Vec::new(),
            mastery: Vec::new(),
            suggestions: Vec::new(),
            decision_style: None,
            decision_style_visible_to_company,
        });
    }

    let all_topics = topics::list(tx.conn()).await?;
    let topic_name: HashMap<Uuid, String> =
        all_topics.iter().map(|t| (t.id, t.name.clone())).collect();
    let hl = es.interest_half_life_days;

    // Interests: the person's own choices first, then what the engine inferred.
    let mut signals = 0u32;
    let mut interests: Vec<InterestLine> = Vec::new();
    for t in engine_repo::topic_interest(tx.conn(), user.id).await? {
        signals = signals.saturating_add(n(i64::from(t.events)));
        let level = interest_level(eng::decayed(t.score, t.last_event_at, now, hl));
        if level == 0 && t.preference.is_none() {
            continue;
        }
        if let Some(name) = topic_name.get(&t.topic_id) {
            interests.push(InterestLine {
                topic_id: t.topic_id,
                name: name.clone(),
                interest: level,
                chosen: t.preference.clone(),
            });
        }
    }
    interests.sort_by(|a, b| {
        (b.chosen.as_deref() == Some("follow"))
            .cmp(&(a.chosen.as_deref() == Some("follow")))
            .then(b.interest.cmp(&a.interest))
            .then(a.name.cmp(&b.name))
    });
    interests.truncate(10);
    let mut tags: Vec<TagLine> = engine_repo::tag_interest(tx.conn(), user.id)
        .await?
        .into_iter()
        .map(|t| TagLine {
            interest: interest_level(eng::decayed(t.score, t.last_event_at, now, hl)),
            tag: t.tag,
        })
        .filter(|t| t.interest > 0)
        .collect();
    tags.sort_by(|a, b| b.interest.cmp(&a.interest).then(a.tag.cmp(&b.tag)));
    tags.truncate(8);

    let confidence = rules::confidence(signals);
    let known = confidence != Confidence::None;

    // Length and style: what they finish more often than their own average.
    let format = engine_repo::format_counts(tx.conn(), user.id, WINDOW_DAYS).await?;
    let mut bands: Vec<Bucket> = BAND_KEYS
        .iter()
        .map(|k| Bucket {
            key: (*k).to_string(),
            starts: 0,
            completions: 0,
        })
        .collect();
    let mut kinds: HashMap<String, Bucket> = HashMap::new();
    for r in &format {
        if let Some(b) = usize::try_from(r.band).ok().and_then(|i| bands.get_mut(i)) {
            b.starts += n(r.starts);
            b.completions += n(r.completions);
        }
        let k = kinds.entry(r.kind.clone()).or_insert_with(|| Bucket {
            key: r.kind.clone(),
            starts: 0,
            completions: 0,
        });
        k.starts += n(r.starts);
        k.completions += n(r.completions);
    }
    let mut kinds: Vec<Bucket> = kinds.into_values().collect();
    kinds.sort_by(|a, b| b.starts.cmp(&a.starts).then(a.key.cmp(&b.key)));
    let (length, style) = if known {
        (rules::preference(&bands), rules::preference(&kinds))
    } else {
        (empty_pref(), empty_pref())
    };

    // Rhythm.
    let mut hours = [0u32; 24];
    let mut weekdays = [0u32; 7];
    for r in repo::start_times(tx.conn(), user.id, timezone, WINDOW_DAYS).await? {
        if let Some(h) = usize::try_from(r.hour).ok().and_then(|i| hours.get_mut(i)) {
            *h += n(r.n);
        }
        if let Some(d) = usize::try_from(r.weekday - 1)
            .ok()
            .and_then(|i| weekdays.get_mut(i))
        {
            *d += n(r.n);
        }
    }
    let rhythm = rules::rhythm(&hours, &weekdays);

    // Style traits.
    let counts = repo::signal_counts(tx.conn(), user.id, WINDOW_DAYS).await?;
    let per_topic = repo::topic_starts(tx.conn(), user.id, WINDOW_DAYS).await?;
    let traits = rules::traits(&StyleCounts {
        starts: n(counts.starts),
        completions: n(counts.completions),
        skips: n(counts.skips),
        rewatches: n(counts.rewatches),
        saves: n(counts.saves),
        shares: n(counts.shares),
        topics_engaged: n(per_topic.len() as i64),
        topics_available: n(all_topics.len() as i64),
        top_topic_starts: per_topic.iter().map(|t| n(t.starts)).max().unwrap_or(0),
    });

    // Where each topic stands on spaced reviews. Counts only, never which answers.
    let mut mastery: Vec<MasteryLine> = learning::memory_by_topic(tx.conn(), user.id, today)
        .await?
        .into_iter()
        .filter_map(|m| {
            Some(MasteryLine {
                name: topic_name.get(&m.topic_id)?.clone(),
                topic_id: m.topic_id,
                level: rules::mastery(n(m.total), n(m.remembered)),
                next_review_on: m.next_due_on,
            })
        })
        .collect();
    mastery.sort_by(|a, b| a.name.cmp(&b.name));

    // What the engine would show them next.
    let inputs = loader::load(
        tx.conn(),
        user,
        es,
        now,
        today,
        Scope::Practice {
            open_catalog: es.open_catalog,
            exclude: &[],
            cooldown_days: loader::PRACTICE_COOLDOWN_DAYS,
        },
        false,
        None,
    )
    .await?;
    let mut quiet = es.clone();
    quiet.exploration_rate = 0.0;
    let ctx = inputs.context(&quiet, now, today, [user.id.as_u128(), 0, 0]);
    let ranked = eng::rank(&inputs.candidates, &inputs.profile, &ctx, 3);
    let ids: Vec<Uuid> = ranked.iter().map(|r| r.reel_id).collect();
    let titles: HashMap<Uuid, (String, Uuid)> = repo::reel_titles(tx.conn(), &ids)
        .await?
        .into_iter()
        .map(|(id, title, topic)| (id, (title, topic)))
        .collect();
    let suggestions = ranked
        .iter()
        .filter_map(|r| {
            let (title, topic) = titles.get(&r.reel_id)?;
            Some(Suggestion {
                reel_id: r.reel_id,
                title: title.clone(),
                topic: topic_name.get(topic).cloned().unwrap_or_default(),
                reason: r.reason.as_str().to_string(),
            })
        })
        .collect();

    Ok(LearnerProfile {
        person,
        visible_to_company: settings.profiles.enabled,
        personalized: true,
        evidence: Evidence {
            signals,
            confidence,
            window_days: WINDOW_DAYS,
        },
        engagement,
        interests,
        tags,
        length,
        style,
        rhythm,
        traits,
        mastery,
        suggestions,
        decision_style,
        decision_style_visible_to_company,
    })
}

#[derive(Debug, Serialize)]
pub struct ProfileRow {
    pub user_id: Uuid,
    pub full_name: String,
    pub job_title: Option<String>,
    pub location: Option<String>,
    pub level: EngagementLevel,
    pub drop_off_risk: &'static str,
    pub active_days_28: u32,
    pub last_active_on: Option<NaiveDate>,
    pub top_interest: Option<String>,
    pub confidence: Confidence,
    /// False when the person switched personalisation off: no profile to open.
    pub personalized: bool,
}

#[derive(Debug, Serialize)]
pub struct LevelCount {
    pub level: EngagementLevel,
    /// `None` when fewer than three people are at this level, so nobody is singled out.
    pub people: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct ProfileOverview {
    /// Whether admins may open individual profiles.
    pub enabled: bool,
    pub enabled_at: Option<DateTime<Utc>>,
    /// Whether those profiles include each person's decision style.
    pub decision_styles: bool,
    pub learners: usize,
    /// How regularly the company learns. Always available; small groups are not broken out.
    pub levels: Vec<LevelCount>,
    /// Empty unless individual profiles are switched on.
    pub people: Vec<ProfileRow>,
}

pub async fn overview(
    tx: &mut TenantTx,
    settings: &TenantSettings,
    timezone: &str,
    today: NaiveDate,
) -> Result<ProfileOverview, ApiError> {
    let rows = repo::activity(tx.conn(), timezone, today, None).await?;
    let mut by_level: HashMap<EngagementLevel, usize> = HashMap::new();
    let mut people = Vec::with_capacity(rows.len());
    for r in &rows {
        let a = activity_of(r, today);
        let level = rules::engagement_level(&a);
        *by_level.entry(level).or_default() += 1;
        if settings.profiles.enabled {
            people.push(ProfileRow {
                user_id: r.user_id,
                full_name: r.full_name.clone(),
                job_title: r.job_title.clone(),
                location: r.location.clone(),
                level,
                drop_off_risk: risk_band(rules::drop_off_risk(&a)),
                active_days_28: a.active_days_28,
                last_active_on: r.last_active_on,
                top_interest: if r.personalized {
                    r.top_topic.clone()
                } else {
                    None
                },
                confidence: if r.personalized {
                    rules::confidence(n(r.signals))
                } else {
                    Confidence::None
                },
                personalized: r.personalized,
            });
        }
    }
    let levels = EngagementLevel::ALL
        .iter()
        .map(|l| {
            let count = by_level.get(l).copied().unwrap_or(0);
            LevelCount {
                level: *l,
                people: (count == 0 || count >= MIN_GROUP).then_some(count),
            }
        })
        .collect();
    Ok(ProfileOverview {
        enabled: settings.profiles.enabled,
        enabled_at: settings.profiles.enabled_at,
        decision_styles: settings.profiles.enabled && settings.profiles.decision_styles,
        learners: rows.len(),
        levels,
        people,
    })
}

/// The length band a duration falls in, as the profile names it.
pub fn band_key(duration_ms: i32) -> &'static str {
    BAND_KEYS[band_of(duration_ms).min(BAND_KEYS.len() - 1)]
}
