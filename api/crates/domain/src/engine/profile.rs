//! A person's learning profile: what the engine has learnt about how they like to learn.
//!
//! It is built from aggregates only (counts per topic, per length band, per hour of the day),
//! never from a timeline of what someone did when. It describes preferences for planning
//! content; it carries no individual answers and it is not a performance rating. A label is
//! shown only once there is enough evidence for it, and every profile says how much evidence
//! it rests on.
//!
//! Everything here is pure: the `db` crate loads the counts, this module turns them into the
//! profile, and the same profile is what the person sees about themselves.

use serde::{Deserialize, Serialize};

/// Signals needed before any label is shown.
pub const MIN_SIGNALS: u32 = 10;
/// Starts needed in a length band, style or daypart before it can be called a preference.
pub const MIN_STARTS_PER_BUCKET: u32 = 5;
/// A bucket is a preference when its completion rate beats the person's own by this ratio.
pub const PREFERENCE_LIFT: f32 = 1.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Too little activity to say anything.
    None,
    Low,
    Medium,
    High,
}

pub fn confidence(signals: u32) -> Confidence {
    match signals {
        s if s < MIN_SIGNALS => Confidence::None,
        s if s < 40 => Confidence::Low,
        s if s < 150 => Confidence::Medium,
        _ => Confidence::High,
    }
}

/// How regularly someone learns, from recency and frequency over the last 28 days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngagementLevel {
    /// Joined recently and has not had time to form a habit.
    New,
    /// Learns most working days.
    Champion,
    /// Learns every week.
    Steady,
    /// Learns now and then.
    Occasional,
    /// Used to learn regularly and has gone quiet.
    Slipping,
    /// No activity for four weeks or more.
    Inactive,
}

impl EngagementLevel {
    pub const ALL: [EngagementLevel; 6] = [
        EngagementLevel::Champion,
        EngagementLevel::Steady,
        EngagementLevel::Occasional,
        EngagementLevel::Slipping,
        EngagementLevel::Inactive,
        EngagementLevel::New,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            EngagementLevel::New => "new",
            EngagementLevel::Champion => "champion",
            EngagementLevel::Steady => "steady",
            EngagementLevel::Occasional => "occasional",
            EngagementLevel::Slipping => "slipping",
            EngagementLevel::Inactive => "inactive",
        }
    }
}

/// Activity counts for one person. Days are whole days in the company's time zone.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Activity {
    /// Days since the person joined.
    pub tenure_days: u32,
    /// Days since they last learnt; `None` when they never have.
    pub days_since_active: Option<u32>,
    /// Days with any learning in the last 28.
    pub active_days_28: u32,
    /// Days with any learning in the 28 before that.
    pub active_days_prev_28: u32,
    pub minutes_28: f32,
    pub sessions_28: u32,
    pub streak_current: u32,
}

pub fn engagement_level(a: &Activity) -> EngagementLevel {
    let recency = a.days_since_active;
    if a.tenure_days < 14 && a.active_days_28 < 8 {
        return EngagementLevel::New;
    }
    match recency {
        None => EngagementLevel::Inactive,
        Some(d) if d >= 28 => EngagementLevel::Inactive,
        Some(d) if d >= 10 && a.active_days_prev_28 >= 6 => EngagementLevel::Slipping,
        Some(d) if d >= 14 => EngagementLevel::Slipping,
        Some(_) if a.active_days_28 >= 12 => EngagementLevel::Champion,
        Some(_) if a.active_days_28 >= 4 => EngagementLevel::Steady,
        Some(_) => EngagementLevel::Occasional,
    }
}

/// The chance, 0 to 1, that someone stops learning in the next two weeks. A hand-set score
/// from the three things retention studies agree on: how long since the last visit, whether
/// visits are falling, and whether a streak is holding. It ranks people for a reminder; it is
/// not a prediction to act on alone.
pub fn drop_off_risk(a: &Activity) -> f32 {
    let Some(days) = a.days_since_active else {
        return if a.tenure_days < 7 { 0.5 } else { 1.0 };
    };
    let recency = (days as f32 / 14.0).min(1.0);
    let trend = if a.active_days_prev_28 == 0 {
        0.0
    } else {
        let now = a.active_days_28 as f32;
        let before = a.active_days_prev_28 as f32;
        ((before - now) / before).clamp(0.0, 1.0)
    };
    let habit = 1.0 - (a.active_days_28 as f32 / 12.0).min(1.0);
    let streak_relief = if a.streak_current >= 3 { 0.15 } else { 0.0 };
    (0.5 * recency + 0.25 * trend + 0.25 * habit - streak_relief).clamp(0.0, 1.0)
}

/// Starts and completions in one bucket (a length band, a style, a part of the day).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    pub key: String,
    pub starts: u32,
    pub completions: u32,
}

impl Bucket {
    pub fn rate(&self) -> f32 {
        if self.starts == 0 {
            0.0
        } else {
            self.completions as f32 / self.starts as f32
        }
    }
}

/// One bucket compared with the person's own average.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BucketShare {
    pub key: String,
    pub starts: u32,
    /// Share of the person's starts that fell in this bucket, 0 to 1.
    pub share: f32,
    /// Completion rate in this bucket, 0 to 1.
    pub completion_rate: f32,
    /// Completion rate divided by the person's overall rate; 1 means no different.
    pub lift: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preference {
    /// The bucket the person finishes most reliably, when one stands out.
    pub preferred: Option<String>,
    pub buckets: Vec<BucketShare>,
}

/// Which bucket someone finishes clearly more often than their own average. Uses the lift over
/// the person's own rate, so someone who finishes everything has no preference and someone who
/// finishes little can still have one.
pub fn preference(buckets: &[Bucket]) -> Preference {
    let starts: u32 = buckets.iter().map(|b| b.starts).sum();
    let completions: u32 = buckets.iter().map(|b| b.completions).sum();
    let overall = if starts == 0 {
        0.0
    } else {
        completions as f32 / starts as f32
    };
    let shares: Vec<BucketShare> = buckets
        .iter()
        .filter(|b| b.starts > 0)
        .map(|b| BucketShare {
            key: b.key.clone(),
            starts: b.starts,
            share: b.starts as f32 / starts.max(1) as f32,
            completion_rate: b.rate(),
            lift: if overall > 0.0 {
                b.rate() / overall
            } else {
                1.0
            },
        })
        .collect();
    let qualified: Vec<&BucketShare> = shares
        .iter()
        .filter(|b| b.starts >= MIN_STARTS_PER_BUCKET)
        .collect();
    // A preference needs something to be preferred over.
    let preferred = if qualified.len() < 2 {
        None
    } else {
        qualified
            .iter()
            .filter(|b| b.lift >= PREFERENCE_LIFT)
            .max_by(|a, b| a.lift.total_cmp(&b.lift))
            .map(|b| b.key.clone())
    };
    Preference {
        preferred,
        buckets: shares,
    }
}

/// When in the day someone learns. Hours are local to the company's time zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rhythm {
    /// `morning` (05-11), `midday` (11-14), `afternoon` (14-18), `evening` (18-23) or `night`.
    pub daypart: Option<String>,
    /// The hour, 0 to 23, that starts the busiest two-hour stretch: the best time to reach them.
    pub best_hour: Option<u8>,
    /// Share of activity per weekday, Monday first, 0 to 1.
    pub weekdays: [f32; 7],
    /// Share of activity per hour, 0 to 1.
    pub hours: [f32; 24],
}

pub fn daypart_of(hour: u8) -> &'static str {
    match hour {
        5..=10 => "morning",
        11..=13 => "midday",
        14..=17 => "afternoon",
        18..=22 => "evening",
        _ => "night",
    }
}

pub fn rhythm(hour_counts: &[u32; 24], weekday_counts: &[u32; 7]) -> Rhythm {
    let total: u32 = hour_counts.iter().sum();
    let share = |n: u32, of: u32| if of == 0 { 0.0 } else { n as f32 / of as f32 };
    let mut hours = [0.0; 24];
    for (i, n) in hour_counts.iter().enumerate() {
        hours[i] = share(*n, total);
    }
    let week_total: u32 = weekday_counts.iter().sum();
    let mut weekdays = [0.0; 7];
    for (i, n) in weekday_counts.iter().enumerate() {
        weekdays[i] = share(*n, week_total);
    }
    if total < MIN_SIGNALS {
        return Rhythm {
            daypart: None,
            best_hour: None,
            weekdays,
            hours,
        };
    }
    let best = (0..24u8)
        .max_by_key(|h| {
            let a = hour_counts[*h as usize];
            let b = hour_counts[((*h + 1) % 24) as usize];
            // Earlier hours win ties, so a reminder goes out before the usual time, not after.
            (a + b, std::cmp::Reverse(*h))
        })
        .unwrap_or(8);
    let mut parts: std::collections::BTreeMap<&'static str, u32> = Default::default();
    for (h, n) in hour_counts.iter().enumerate() {
        *parts.entry(daypart_of(h as u8)).or_default() += n;
    }
    let daypart = parts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(p, _)| p.to_string());
    Rhythm {
        daypart,
        best_hour: Some(best),
        weekdays,
        hours,
    }
}

/// Counts behind the style traits.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StyleCounts {
    pub starts: u32,
    pub completions: u32,
    pub skips: u32,
    pub rewatches: u32,
    pub saves: u32,
    pub shares: u32,
    /// Topics with any engagement, and topics open to the person.
    pub topics_engaged: u32,
    pub topics_available: u32,
    /// Starts in the single most-watched topic.
    pub top_topic_starts: u32,
}

/// Short, factual descriptions of how someone uses the app. Each needs its own evidence.
pub fn traits(s: &StyleCounts) -> Vec<&'static str> {
    let mut out = Vec::new();
    if s.starts < MIN_SIGNALS {
        return out;
    }
    let per_start = |n: u32| n as f32 / s.starts as f32;
    if s.topics_available >= 3
        && s.topics_engaged as f32 / s.topics_available as f32 >= 0.7
        && per_start(s.top_topic_starts) < 0.5
    {
        out.push("explorer");
    } else if per_start(s.top_topic_starts) >= 0.6 {
        out.push("specialist");
    }
    if per_start(s.completions) >= 0.8 {
        out.push("finisher");
    }
    if per_start(s.skips) >= 0.3 {
        out.push("selective");
    }
    if s.saves >= 3 && per_start(s.saves) >= 0.08 {
        out.push("collector");
    }
    if s.shares >= 2 && per_start(s.shares) >= 0.04 {
        out.push("sharer");
    }
    if s.rewatches >= 3 && per_start(s.rewatches) >= 0.08 {
        out.push("rewatcher");
    }
    out
}

/// Where a topic stands for someone, from spaced reviews. Never shows which answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mastery {
    /// Fewer than three questions seen.
    Starting,
    /// Under half remembered on review.
    Building,
    /// Half to four fifths remembered.
    Solid,
    /// Four fifths or more remembered.
    Strong,
}

pub fn mastery(questions_seen: u32, remembered: u32) -> Mastery {
    if questions_seen < 3 {
        return Mastery::Starting;
    }
    let share = remembered as f32 / questions_seen as f32;
    if share >= 0.8 {
        Mastery::Strong
    } else if share >= 0.5 {
        Mastery::Solid
    } else {
        Mastery::Building
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bucket(key: &str, starts: u32, completions: u32) -> Bucket {
        Bucket {
            key: key.into(),
            starts,
            completions,
        }
    }

    #[test]
    fn confidence_grows_with_signals() {
        assert_eq!(confidence(3), Confidence::None);
        assert_eq!(confidence(10), Confidence::Low);
        assert_eq!(confidence(60), Confidence::Medium);
        assert_eq!(confidence(400), Confidence::High);
    }

    #[test]
    fn engagement_levels_follow_recency_and_frequency() {
        let base = Activity {
            tenure_days: 200,
            days_since_active: Some(0),
            active_days_28: 16,
            active_days_prev_28: 15,
            minutes_28: 90.0,
            sessions_28: 20,
            streak_current: 6,
        };
        assert_eq!(engagement_level(&base), EngagementLevel::Champion);
        assert_eq!(
            engagement_level(&Activity {
                active_days_28: 6,
                ..base
            }),
            EngagementLevel::Steady
        );
        assert_eq!(
            engagement_level(&Activity {
                active_days_28: 2,
                ..base
            }),
            EngagementLevel::Occasional
        );
        assert_eq!(
            engagement_level(&Activity {
                days_since_active: Some(11),
                active_days_28: 3,
                ..base
            }),
            EngagementLevel::Slipping,
            "was regular, now quiet for 11 days"
        );
        assert_eq!(
            engagement_level(&Activity {
                days_since_active: Some(40),
                active_days_28: 0,
                ..base
            }),
            EngagementLevel::Inactive
        );
        assert_eq!(
            engagement_level(&Activity {
                days_since_active: None,
                active_days_28: 0,
                ..base
            }),
            EngagementLevel::Inactive
        );
        assert_eq!(
            engagement_level(&Activity {
                tenure_days: 5,
                days_since_active: Some(1),
                active_days_28: 3,
                active_days_prev_28: 0,
                ..base
            }),
            EngagementLevel::New
        );
    }

    #[test]
    fn drop_off_risk_rises_with_silence_and_falls_with_habit() {
        let regular = Activity {
            tenure_days: 120,
            days_since_active: Some(0),
            active_days_28: 14,
            active_days_prev_28: 14,
            minutes_28: 80.0,
            sessions_28: 18,
            streak_current: 5,
        };
        let quiet = Activity {
            days_since_active: Some(9),
            active_days_28: 4,
            streak_current: 0,
            ..regular
        };
        let gone = Activity {
            days_since_active: Some(30),
            active_days_28: 0,
            streak_current: 0,
            ..regular
        };
        let (a, b, c) = (
            drop_off_risk(&regular),
            drop_off_risk(&quiet),
            drop_off_risk(&gone),
        );
        assert!(a < 0.1, "{a}");
        assert!(b > a && b < c, "{a} {b} {c}");
        assert!(c > 0.9, "{c}");
        let never = Activity {
            days_since_active: None,
            tenure_days: 60,
            ..Activity::default()
        };
        assert_eq!(drop_off_risk(&never), 1.0);
    }

    #[test]
    fn preference_is_a_lift_over_the_persons_own_rate() {
        // Finishes short reels far more often than long ones.
        let p = preference(&[
            bucket("under_20s", 20, 18),
            bucket("35_50s", 20, 8),
            bucket("over_70s", 2, 2),
        ]);
        assert_eq!(p.preferred.as_deref(), Some("under_20s"));
        let short = p.buckets.iter().find(|b| b.key == "under_20s").unwrap();
        assert!((short.share - 20.0 / 42.0).abs() < 1e-6);
        assert!(short.lift > 1.3);
        // Finishes everything: nothing stands out.
        let even = preference(&[bucket("a", 12, 11), bucket("b", 12, 11)]);
        assert_eq!(even.preferred, None);
        // Too little in each bucket to say.
        let thin = preference(&[bucket("a", 3, 3), bucket("b", 4, 0)]);
        assert_eq!(thin.preferred, None);
        // One bucket only: nothing to prefer it over.
        assert_eq!(preference(&[bucket("a", 30, 30)]).preferred, None);
        assert!(preference(&[]).buckets.is_empty());
    }

    #[test]
    fn rhythm_finds_the_daypart_and_the_best_hour() {
        let mut hours = [0u32; 24];
        hours[8] = 9;
        hours[9] = 7;
        hours[13] = 3;
        hours[20] = 2;
        let mut days = [0u32; 7];
        days[0] = 10;
        days[6] = 11;
        let r = rhythm(&hours, &days);
        assert_eq!(r.daypart.as_deref(), Some("morning"));
        assert_eq!(r.best_hour, Some(8));
        assert!((r.weekdays[6] - 11.0 / 21.0).abs() < 1e-6);
        assert!((r.hours.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        let thin = rhythm(
            &{
                let mut h = [0u32; 24];
                h[8] = 4;
                h
            },
            &[0; 7],
        );
        assert_eq!((thin.daypart, thin.best_hour), (None, None));
    }

    #[test]
    fn traits_need_their_own_evidence() {
        let none = traits(&StyleCounts {
            starts: 5,
            completions: 5,
            ..Default::default()
        });
        assert!(none.is_empty(), "under the minimum");
        let t = traits(&StyleCounts {
            starts: 50,
            completions: 44,
            skips: 3,
            rewatches: 5,
            saves: 6,
            shares: 3,
            topics_engaged: 5,
            topics_available: 6,
            top_topic_starts: 14,
        });
        assert_eq!(
            t,
            vec!["explorer", "finisher", "collector", "sharer", "rewatcher"]
        );
        let s = traits(&StyleCounts {
            starts: 40,
            completions: 14,
            skips: 16,
            topics_engaged: 2,
            topics_available: 6,
            top_topic_starts: 30,
            ..Default::default()
        });
        assert_eq!(s, vec!["specialist", "selective"]);
    }

    #[test]
    fn mastery_needs_three_questions() {
        assert_eq!(mastery(2, 2), Mastery::Starting);
        assert_eq!(mastery(10, 3), Mastery::Building);
        assert_eq!(mastery(10, 6), Mastery::Solid);
        assert_eq!(mastery(10, 9), Mastery::Strong);
    }
}
