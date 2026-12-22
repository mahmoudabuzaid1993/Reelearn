//! What a company can tune: an intensity preset, the value-model weights, exploration,
//! diversity, practice caps, break reminders and re-engagement reminders.
//!
//! Stored under `tenants.settings.engine`. The four presets are our choices; the research
//! notes give no published values for an enterprise learning feed (see `docs/engine.md`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Intensity {
    /// The daily minute only, ordered by the engine. No practice after it.
    Gentle,
    /// The daily minute, then up to 15 minutes of practice a day.
    #[default]
    Balanced,
    /// Longer practice, more colleague signals, two reminders a day.
    Intense,
    /// No practice caps, strongest engagement weights, three reminders a day.
    Maximum,
    /// Any combination the company set by hand.
    Custom,
}

impl Intensity {
    pub const PRESETS: [Intensity; 4] = [
        Intensity::Gentle,
        Intensity::Balanced,
        Intensity::Intense,
        Intensity::Maximum,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Intensity::Gentle => "gentle",
            Intensity::Balanced => "balanced",
            Intensity::Intense => "intense",
            Intensity::Maximum => "maximum",
            Intensity::Custom => "custom",
        }
    }
}

/// Value-model weights. Every term is scaled to roughly 0..1 before weighting, so a weight
/// of 1 means "as important as a typical signal" and 0 switches the term off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Weights {
    /// Chance of finishing, compared with reels of the same length.
    pub completion: f32,
    /// Desirable difficulty: questions the person will probably, but not certainly, get right.
    pub learning: f32,
    pub save: f32,
    /// Sending to a colleague, the strongest public signal on Instagram.
    pub share: f32,
    /// Decayed interest in the reel's topic and tags.
    pub interest: f32,
    /// Mandatory topics and approaching deadlines.
    pub urgency: f32,
    pub freshness: f32,
    /// What colleagues in the same location, job and team finished, saved and shared.
    pub social: f32,
    /// Subtracted: chance of leaving in the first three seconds.
    pub skip_penalty: f32,
    /// Subtracted: chance of "not for my job".
    pub not_relevant_penalty: f32,
    /// Subtracted: the person already finished this reel.
    pub repeat_penalty: f32,
    /// What the person did in the last few reels of this session (Kuaishou's real-time re-rank).
    #[serde(default)]
    pub session: f32,
    /// "People who finished this also finished that" (item-to-item co-completion).
    #[serde(default)]
    pub similar: f32,
    /// How well the reel's length and style suit what this person finishes.
    #[serde(default)]
    pub format: f32,
    /// Reels colleagues are finishing more than usual in the last day.
    #[serde(default)]
    pub trending: f32,
}

impl Default for Weights {
    fn default() -> Self {
        EngineSettings::preset(Intensity::Balanced).weights
    }
}

impl Weights {
    pub const MAX: f32 = 5.0;

    /// Negative feedback is the person's right, not a tuning knob: it can be weakened but
    /// never switched off (research notes, "Admin knobs").
    pub fn min_for(name: &str) -> f32 {
        match name {
            "not_relevant_penalty" | "skip_penalty" => 1.0,
            _ => 0.0,
        }
    }

    fn named(&self) -> [(&'static str, f32); 15] {
        [
            ("completion", self.completion),
            ("learning", self.learning),
            ("save", self.save),
            ("share", self.share),
            ("interest", self.interest),
            ("urgency", self.urgency),
            ("freshness", self.freshness),
            ("social", self.social),
            ("skip_penalty", self.skip_penalty),
            ("not_relevant_penalty", self.not_relevant_penalty),
            ("repeat_penalty", self.repeat_penalty),
            ("session", self.session),
            ("similar", self.similar),
            ("format", self.format),
            ("trending", self.trending),
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineSettings {
    pub intensity: Intensity,
    pub weights: Weights,
    /// Share of slots given to reels with few impressions (0 to 0.5).
    pub exploration_rate: f32,
    /// Days after which an interest signal counts half (1 to 90).
    pub interest_half_life_days: f32,
    /// Longest run of reels from one topic (1 to 5).
    pub max_same_topic_in_row: u8,
    /// Each reel of a topic already in the batch multiplies the next one's score by this
    /// (0.5 to 1; 1 switches the discount off).
    pub topic_fatigue: f32,
    /// Interleave a review question every N reels in practice (0 = never, up to 10).
    pub review_every: u8,
    /// Choose reviews by how likely they are to have been forgotten, instead of by due date.
    pub review_by_forgetting: bool,
    /// The band of answer rates the engine aims for when choosing questions: lower edge
    /// (0.5 to 0.95, at most the upper edge)…
    pub min_correct_rate: f32,
    /// …and upper edge (0.5 to 0.95). Both are for four-option questions.
    pub target_correct_rate: f32,
    /// Include published reels outside the person's assigned topics.
    pub open_catalog: bool,
    /// Use colleagues' activity as a signal and show "Popular with your team".
    pub social_proof: bool,
    /// Let people send reels to colleagues.
    pub peer_sharing: bool,
    /// Offer "Keep going" practice after the daily minute.
    pub continuous_enabled: bool,
    /// Practice minutes per person per day (0 = no cap, up to 240).
    pub daily_minutes_cap: u16,
    /// Minutes per practice session (0 = no cap, up to 240).
    pub session_minutes_cap: u16,
    /// Suggest a pause every N minutes of practice (0 = never, up to 120).
    pub break_reminder_minutes: u16,
    /// Allow practice outside the company's delivery windows.
    pub practice_outside_work_hours: bool,
    /// Reminders a person may receive per day (0 to 6).
    pub max_nudges_per_day: u8,
    /// Send a reminder after this many hours away (0 = never, up to 72).
    pub reengage_after_hours: u16,
    /// Time reminders for each person's usual learning hour once the engine knows it.
    pub smart_send_time: bool,
    /// Ask "was this useful for your work?" after about one reel in this many (0 = never, up to 50).
    pub survey_every: u8,
    /// Start the next reel automatically after a question is answered.
    pub autoplay_next: bool,
    /// Items returned per request (3 to 20).
    pub batch_size: u8,
}

impl Default for EngineSettings {
    fn default() -> Self {
        EngineSettings::preset(Intensity::Balanced)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl EngineSettings {
    pub fn preset(intensity: Intensity) -> EngineSettings {
        match intensity {
            Intensity::Gentle => EngineSettings {
                intensity,
                weights: Weights {
                    completion: 1.0,
                    learning: 1.5,
                    save: 0.5,
                    share: 0.5,
                    interest: 0.8,
                    urgency: 2.0,
                    freshness: 0.3,
                    social: 0.0,
                    skip_penalty: 1.0,
                    not_relevant_penalty: 3.0,
                    repeat_penalty: 1.0,
                    session: 0.5,
                    similar: 0.3,
                    format: 0.3,
                    trending: 0.0,
                },
                exploration_rate: 0.05,
                interest_half_life_days: 21.0,
                max_same_topic_in_row: 1,
                topic_fatigue: 0.8,
                review_every: 0,
                review_by_forgetting: true,
                min_correct_rate: 0.7,
                target_correct_rate: 0.85,
                open_catalog: false,
                social_proof: false,
                peer_sharing: true,
                continuous_enabled: false,
                daily_minutes_cap: 0,
                session_minutes_cap: 0,
                break_reminder_minutes: 0,
                practice_outside_work_hours: false,
                max_nudges_per_day: 1,
                reengage_after_hours: 0,
                smart_send_time: false,
                survey_every: 0,
                autoplay_next: false,
                batch_size: 5,
            },
            Intensity::Balanced | Intensity::Custom => EngineSettings {
                intensity: Intensity::Balanced,
                weights: Weights {
                    completion: 1.2,
                    learning: 1.2,
                    save: 0.8,
                    share: 1.0,
                    interest: 1.0,
                    urgency: 1.5,
                    freshness: 0.5,
                    social: 0.5,
                    skip_penalty: 1.2,
                    not_relevant_penalty: 3.0,
                    repeat_penalty: 1.0,
                    session: 1.0,
                    similar: 0.6,
                    format: 0.5,
                    trending: 0.4,
                },
                exploration_rate: 0.1,
                interest_half_life_days: 14.0,
                max_same_topic_in_row: 2,
                topic_fatigue: 0.85,
                review_every: 4,
                review_by_forgetting: true,
                min_correct_rate: 0.7,
                target_correct_rate: 0.85,
                open_catalog: true,
                social_proof: true,
                peer_sharing: true,
                continuous_enabled: true,
                daily_minutes_cap: 15,
                session_minutes_cap: 10,
                break_reminder_minutes: 10,
                practice_outside_work_hours: false,
                max_nudges_per_day: 1,
                reengage_after_hours: 24,
                smart_send_time: true,
                survey_every: 12,
                autoplay_next: true,
                batch_size: 6,
            },
            Intensity::Intense => EngineSettings {
                intensity,
                weights: Weights {
                    completion: 1.6,
                    learning: 0.9,
                    save: 1.0,
                    share: 1.4,
                    interest: 1.4,
                    urgency: 1.2,
                    freshness: 0.7,
                    social: 0.8,
                    skip_penalty: 1.5,
                    not_relevant_penalty: 3.0,
                    repeat_penalty: 1.2,
                    session: 1.4,
                    similar: 0.9,
                    format: 0.7,
                    trending: 0.7,
                },
                exploration_rate: 0.12,
                interest_half_life_days: 10.0,
                max_same_topic_in_row: 2,
                topic_fatigue: 0.9,
                review_every: 5,
                review_by_forgetting: true,
                min_correct_rate: 0.7,
                target_correct_rate: 0.85,
                open_catalog: true,
                social_proof: true,
                peer_sharing: true,
                continuous_enabled: true,
                daily_minutes_cap: 45,
                session_minutes_cap: 20,
                break_reminder_minutes: 20,
                practice_outside_work_hours: true,
                max_nudges_per_day: 2,
                reengage_after_hours: 8,
                smart_send_time: true,
                survey_every: 10,
                autoplay_next: true,
                batch_size: 8,
            },
            Intensity::Maximum => EngineSettings {
                intensity,
                weights: Weights {
                    completion: 2.0,
                    learning: 0.6,
                    save: 1.2,
                    share: 1.8,
                    interest: 1.8,
                    urgency: 1.0,
                    freshness: 0.8,
                    social: 1.0,
                    skip_penalty: 1.8,
                    not_relevant_penalty: 3.0,
                    repeat_penalty: 1.5,
                    session: 1.8,
                    similar: 1.2,
                    format: 0.9,
                    trending: 1.0,
                },
                exploration_rate: 0.15,
                interest_half_life_days: 7.0,
                max_same_topic_in_row: 3,
                topic_fatigue: 0.95,
                review_every: 6,
                review_by_forgetting: true,
                min_correct_rate: 0.7,
                target_correct_rate: 0.85,
                open_catalog: true,
                social_proof: true,
                peer_sharing: true,
                continuous_enabled: true,
                daily_minutes_cap: 90,
                session_minutes_cap: 0,
                break_reminder_minutes: 30,
                practice_outside_work_hours: true,
                max_nudges_per_day: 3,
                reengage_after_hours: 4,
                smart_send_time: true,
                survey_every: 8,
                autoplay_next: true,
                batch_size: 10,
            },
        }
    }

    /// The preset these values match exactly, else `Custom`.
    pub fn matching_intensity(&self) -> Intensity {
        for p in Intensity::PRESETS {
            let mut candidate = EngineSettings::preset(p);
            candidate.intensity = self.intensity;
            if &candidate == self {
                return p;
            }
        }
        Intensity::Custom
    }

    /// Re-label after an edit so the stored intensity always tells the truth.
    pub fn relabelled(mut self) -> EngineSettings {
        self.intensity = self.matching_intensity();
        self
    }

    pub fn validate(&self) -> Result<(), Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut check = |ok: bool, field: &str, message: &str| {
            if !ok {
                errors.push(FieldError {
                    field: field.to_string(),
                    message: message.to_string(),
                });
            }
        };
        for (name, w) in self.weights.named() {
            let min = Weights::min_for(name);
            check(
                w.is_finite() && (min..=Weights::MAX).contains(&w),
                &format!("weights.{name}"),
                if min > 0.0 {
                    "must be between 1 and 5: people's own \"not for me\" and quick skips always count"
                } else {
                    "must be between 0 and 5"
                },
            );
        }
        check(
            (0.0..=0.5).contains(&self.exploration_rate),
            "exploration_rate",
            "must be between 0 and 0.5",
        );
        check(
            (1.0..=90.0).contains(&self.interest_half_life_days),
            "interest_half_life_days",
            "must be between 1 and 90",
        );
        check(
            (1..=5).contains(&self.max_same_topic_in_row),
            "max_same_topic_in_row",
            "must be between 1 and 5",
        );
        check(
            self.survey_every <= 50,
            "survey_every",
            "must be at most 50",
        );
        check(
            (0.5..=1.0).contains(&self.topic_fatigue),
            "topic_fatigue",
            "must be between 0.5 and 1",
        );
        check(
            self.review_every <= 10,
            "review_every",
            "must be at most 10",
        );
        check(
            (0.5..=0.95).contains(&self.target_correct_rate),
            "target_correct_rate",
            "must be between 0.5 and 0.95",
        );
        check(
            (0.5..=0.95).contains(&self.min_correct_rate)
                && self.min_correct_rate <= self.target_correct_rate,
            "min_correct_rate",
            "must be between 0.5 and the highest answer rate",
        );
        check(
            self.daily_minutes_cap <= 240,
            "daily_minutes_cap",
            "must be at most 240",
        );
        check(
            self.session_minutes_cap <= 240,
            "session_minutes_cap",
            "must be at most 240",
        );
        check(
            self.break_reminder_minutes <= 120,
            "break_reminder_minutes",
            "must be at most 120",
        );
        check(
            self.max_nudges_per_day <= 6,
            "max_nudges_per_day",
            "must be at most 6",
        );
        check(
            self.reengage_after_hours <= 72,
            "reengage_after_hours",
            "must be at most 72",
        );
        check(
            (3..=20).contains(&self.batch_size),
            "batch_size",
            "must be between 3 and 20",
        );
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Read stored settings. A company on a preset follows that preset, including later changes
    /// to it (Maximum gained a daily limit in December 2026). Custom settings are kept as saved,
    /// and a setting added since then starts from Balanced.
    pub fn from_stored(stored: &serde_json::Value) -> EngineSettings {
        let chosen = stored.get("intensity").and_then(|v| v.as_str());
        if let Some(p) = Intensity::PRESETS
            .into_iter()
            .find(|p| Some(p.as_str()) == chosen)
        {
            return EngineSettings::preset(p);
        }
        let preset = EngineSettings::preset(Intensity::Balanced);
        let filled = serde_json::to_value(&preset).ok().map(|mut v| {
            fill(&mut v, stored);
            v
        });
        filled
            .and_then(|v| serde_json::from_value::<EngineSettings>(v).ok())
            .unwrap_or(preset)
            .sanitized()
            .relabelled()
    }

    /// Clamp stored values into range, for settings written by an older version.
    pub fn sanitized(mut self) -> EngineSettings {
        let w = &mut self.weights;
        for v in [
            &mut w.completion,
            &mut w.learning,
            &mut w.save,
            &mut w.share,
            &mut w.interest,
            &mut w.urgency,
            &mut w.freshness,
            &mut w.social,
            &mut w.skip_penalty,
            &mut w.not_relevant_penalty,
            &mut w.repeat_penalty,
            &mut w.session,
            &mut w.similar,
            &mut w.format,
            &mut w.trending,
        ] {
            *v = if v.is_finite() {
                v.clamp(0.0, Weights::MAX)
            } else {
                1.0
            };
        }
        w.not_relevant_penalty = w
            .not_relevant_penalty
            .max(Weights::min_for("not_relevant_penalty"));
        w.skip_penalty = w.skip_penalty.max(Weights::min_for("skip_penalty"));
        self.exploration_rate = clamp_f(self.exploration_rate, 0.0, 0.5, 0.1);
        self.interest_half_life_days = clamp_f(self.interest_half_life_days, 1.0, 90.0, 14.0);
        self.max_same_topic_in_row = self.max_same_topic_in_row.clamp(1, 5);
        self.topic_fatigue = clamp_f(self.topic_fatigue, 0.5, 1.0, 0.85);
        self.survey_every = self.survey_every.min(50);
        self.review_every = self.review_every.min(10);
        self.target_correct_rate = clamp_f(self.target_correct_rate, 0.5, 0.95, 0.85);
        self.min_correct_rate = clamp_f(self.min_correct_rate, 0.5, self.target_correct_rate, 0.7);
        self.daily_minutes_cap = self.daily_minutes_cap.min(240);
        self.session_minutes_cap = self.session_minutes_cap.min(240);
        self.break_reminder_minutes = self.break_reminder_minutes.min(120);
        self.max_nudges_per_day = self.max_nudges_per_day.min(6);
        self.reengage_after_hours = self.reengage_after_hours.min(72);
        self.batch_size = self.batch_size.clamp(3, 20);
        self
    }
}

/// Lay the stored values over a preset, object by object.
fn fill(base: &mut serde_json::Value, stored: &serde_json::Value) {
    match (base.as_object_mut(), stored.as_object()) {
        (Some(b), Some(s)) => {
            for (k, v) in s.iter().filter(|(_, v)| !v.is_null()) {
                match b.get_mut(k) {
                    Some(inner) => fill(inner, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        _ => *base = stored.clone(),
    }
}

fn clamp_f(v: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_valid_and_recognised() {
        for p in Intensity::PRESETS {
            let s = EngineSettings::preset(p);
            assert!(s.validate().is_ok(), "{p:?}: {:?}", s.validate());
            assert_eq!(s.matching_intensity(), p);
        }
    }

    #[test]
    fn presets_grow_in_intensity() {
        let g = EngineSettings::preset(Intensity::Gentle);
        let b = EngineSettings::preset(Intensity::Balanced);
        let i = EngineSettings::preset(Intensity::Intense);
        let m = EngineSettings::preset(Intensity::Maximum);
        assert!(!g.continuous_enabled && b.continuous_enabled);
        assert!(b.daily_minutes_cap < i.daily_minutes_cap);
        assert!(i.daily_minutes_cap < m.daily_minutes_cap);
        for p in [&b, &i, &m] {
            assert!(p.daily_minutes_cap > 0, "every preset has a daily limit");
            assert!(
                p.break_reminder_minutes > 0,
                "every preset has a pause card"
            );
        }
        assert!(g.max_nudges_per_day <= b.max_nudges_per_day);
        assert!(i.max_nudges_per_day < m.max_nudges_per_day);
        assert!(b.weights.completion < m.weights.completion);
        assert!(b.weights.learning > m.weights.learning);
    }

    #[test]
    fn an_edit_relabels_as_custom() {
        let mut s = EngineSettings::preset(Intensity::Intense);
        s.daily_minutes_cap = 30;
        assert_eq!(s.relabelled().intensity, Intensity::Custom);
        let back = EngineSettings::preset(Intensity::Intense);
        assert_eq!(back.relabelled().intensity, Intensity::Intense);
    }

    #[test]
    fn validation_names_each_bad_field() {
        let mut s = EngineSettings::default();
        s.weights.share = 9.0;
        s.exploration_rate = 0.9;
        s.batch_size = 1;
        let errors = s.validate().expect_err("invalid");
        let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(
            fields,
            vec!["weights.share", "exploration_rate", "batch_size"]
        );
    }

    #[test]
    fn negative_feedback_cannot_be_switched_off() {
        let mut s = EngineSettings::default();
        s.weights.not_relevant_penalty = 0.0;
        s.weights.skip_penalty = 0.2;
        let errors = s.validate().expect_err("invalid");
        assert_eq!(errors.len(), 2);
        let clean = s.sanitized();
        assert_eq!(clean.weights.not_relevant_penalty, 1.0);
        assert_eq!(clean.weights.skip_penalty, 1.0);
    }

    #[test]
    fn settings_saved_before_an_update_take_new_values_from_their_preset() {
        for p in Intensity::PRESETS {
            let mut old = serde_json::to_value(EngineSettings::preset(p)).expect("json");
            old["weights"].as_object_mut().expect("w").remove("session");
            old.as_object_mut().expect("s").remove("min_correct_rate");
            assert_eq!(EngineSettings::from_stored(&old), EngineSettings::preset(p));
        }
        // Saved when Maximum had no limits: the limits apply now.
        let mut old =
            serde_json::to_value(EngineSettings::preset(Intensity::Maximum)).expect("json");
        old["daily_minutes_cap"] = 0.into();
        old["break_reminder_minutes"] = 0.into();
        let now = EngineSettings::from_stored(&old);
        assert_eq!(
            (now.daily_minutes_cap, now.break_reminder_minutes),
            (90, 30)
        );
        // A company that chose no limit by hand keeps it.
        old["intensity"] = "custom".into();
        assert_eq!(EngineSettings::from_stored(&old).daily_minutes_cap, 0);
        let edited = EngineSettings::from_stored(
            &serde_json::json!({ "intensity": "custom", "weights": { "save": 2.0, "session": 0.0 } }),
        );
        assert_eq!(edited.weights.save, 2.0);
        assert_eq!(edited.weights.session, 0.0, "a chosen zero stays zero");
        assert_eq!(edited.weights.similar, 0.6);
        assert_eq!(edited.intensity, Intensity::Custom);
    }

    #[test]
    fn missing_keys_fall_back_to_balanced_and_bad_values_are_clamped() {
        let s: EngineSettings =
            serde_json::from_value(serde_json::json!({ "daily_minutes_cap": 30 })).expect("json");
        assert_eq!(s.daily_minutes_cap, 30);
        assert_eq!(s.batch_size, 6);
        let mut wild = EngineSettings::default();
        wild.weights.save = f32::NAN;
        wild.batch_size = 99;
        let clean = wild.sanitized();
        assert_eq!(clean.weights.save, 1.0);
        assert_eq!(clean.batch_size, 20);
    }
}
