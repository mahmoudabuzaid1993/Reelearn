//! Decision reels: the grade of an option, how colleagues chose, and the decision-style
//! profile read from a person's choices. Pure rules; nothing here infers emotion or attention.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// `lesson`: a reel followed by a recall question. `decision`: a scene that stops at a hard
/// moment, a choice, its consequence and what the company's policy says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReelFormat {
    #[default]
    Lesson,
    Decision,
}

impl ReelFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReelFormat::Lesson => "lesson",
            ReelFormat::Decision => "decision",
        }
    }

    pub fn parse(s: &str) -> Option<ReelFormat> {
        match s {
            "lesson" => Some(ReelFormat::Lesson),
            "decision" => Some(ReelFormat::Decision),
            _ => None,
        }
    }
}

pub const GRADES: [&str; 3] = ["best", "acceptable", "poor"];

/// Six ways two sensible people differ when they decide: (axis, low pole, high pole).
/// An option of a decision reel may be tagged with poles; neither pole is the "good" one.
pub const AXES: [(&str, &str, &str); 6] = [
    ("rules", "by_the_book", "flexible"),
    ("risk", "cautious", "bold"),
    ("pace", "thorough", "fast"),
    ("autonomy", "consults", "independent"),
    ("voice", "diplomatic", "direct"),
    ("focus", "company_first", "customer_first"),
];

pub fn is_trait(t: &str) -> bool {
    AXES.iter().any(|(_, low, high)| *low == t || *high == t)
}

/// An axis is shown once this many of the person's choices were tagged on it.
pub const MIN_AXIS_CHOICES: u32 = 4;
/// A style name needs this many decisions in all.
pub const MIN_STYLE_DECISIONS: u32 = 8;
/// A pole "leans" from this share of the axis's tagged choices.
pub const LEAN_SHARE: f32 = 0.65;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AxisLine {
    pub axis: &'static str,
    pub low: &'static str,
    pub high: &'static str,
    /// 0 (always the low pole) to 100 (always the high pole).
    pub position: u8,
    /// `low`, `high` or `balanced`.
    pub lean: &'static str,
    pub choices: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DecisionStyle {
    /// First answers to decision reels.
    pub decisions: u32,
    /// The pole the person leans to most strongly, once there is enough to say so.
    pub style: Option<&'static str>,
    pub axes: Vec<AxisLine>,
}

/// `counts`: how often the person's chosen option carried each trait. Returns `None` until
/// at least one axis has enough tagged choices.
pub fn decision_style(counts: &HashMap<String, u32>, decisions: u32) -> Option<DecisionStyle> {
    let mut axes = Vec::new();
    let mut strongest: Option<(&'static str, f32, u32)> = None;
    for (axis, low, high) in AXES {
        let l = counts.get(low).copied().unwrap_or(0);
        let h = counts.get(high).copied().unwrap_or(0);
        let n = l + h;
        if n < MIN_AXIS_CHOICES {
            continue;
        }
        let share_high = h as f32 / n as f32;
        let lean = if share_high >= LEAN_SHARE {
            "high"
        } else if 1.0 - share_high >= LEAN_SHARE {
            "low"
        } else {
            "balanced"
        };
        if lean != "balanced" {
            let (pole, share) = if lean == "high" {
                (high, share_high)
            } else {
                (low, 1.0 - share_high)
            };
            // Strongest share wins; more choices break a tie.
            let better = match strongest {
                Some((_, s, c)) => share > s || (share == s && n > c),
                None => true,
            };
            if better {
                strongest = Some((pole, share, n));
            }
        }
        axes.push(AxisLine {
            axis,
            low,
            high,
            position: (share_high * 100.0).round().clamp(0.0, 100.0) as u8,
            lean,
            choices: n,
        });
    }
    if axes.is_empty() {
        return None;
    }
    Some(DecisionStyle {
        decisions,
        style: strongest
            .filter(|_| decisions >= MIN_STYLE_DECISIONS)
            .map(|(pole, _, _)| pole),
        axes,
    })
}

/// "How colleagues chose" is hidden until this many people have answered.
pub const MIN_CHOICE_PEOPLE: i64 = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceShare {
    pub key: String,
    pub pct: u8,
}

/// Percentages per option key that add up to 100 (largest remainder), in the order of
/// `keys`. `None` below `MIN_CHOICE_PEOPLE` answers, so one person's choice cannot be read off.
pub fn choice_shares(counts: &[(String, i64)], keys: &[String]) -> Option<Vec<ChoiceShare>> {
    let by_key: HashMap<&str, i64> = counts
        .iter()
        .filter(|(k, _)| keys.contains(k))
        .map(|(k, n)| (k.as_str(), (*n).max(0)))
        .collect();
    let total: i64 = by_key.values().sum();
    if total < MIN_CHOICE_PEOPLE {
        return None;
    }
    let mut rows: Vec<(usize, i64, i64)> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let n = by_key.get(k.as_str()).copied().unwrap_or(0);
            (i, n * 100 / total, n * 100 % total)
        })
        .collect();
    let mut left = 100 - rows.iter().map(|r| r.1).sum::<i64>();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| rows[*b].2.cmp(&rows[*a].2).then(a.cmp(b)));
    for i in order {
        if left <= 0 {
            break;
        }
        rows[i].1 += 1;
        left -= 1;
    }
    Some(
        rows.into_iter()
            .map(|(i, pct, _)| ChoiceShare {
                key: keys[i].clone(),
                pct: u8::try_from(pct.clamp(0, 100)).unwrap_or(0),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(pairs: &[(&str, u32)]) -> HashMap<String, u32> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    #[test]
    fn every_trait_belongs_to_one_axis() {
        let mut all: Vec<&str> = AXES.iter().flat_map(|(_, l, h)| [*l, *h]).collect();
        all.sort_unstable();
        let n = all.len();
        all.dedup();
        assert_eq!(all.len(), n);
        assert!(is_trait("cautious") && !is_trait("anxious"));
    }

    #[test]
    fn nothing_is_said_from_a_few_choices() {
        assert_eq!(decision_style(&counts(&[("cautious", 3)]), 3), None);
    }

    #[test]
    fn an_axis_leans_only_from_a_clear_majority() {
        let s = decision_style(&counts(&[("cautious", 3), ("bold", 3)]), 6).unwrap();
        assert_eq!(s.axes[0].lean, "balanced");
        assert_eq!(s.axes[0].position, 50);
        assert_eq!(s.style, None);
        let s = decision_style(&counts(&[("cautious", 5), ("bold", 1)]), 6).unwrap();
        assert_eq!(s.axes[0].lean, "low");
        assert_eq!(s.axes[0].position, 17);
    }

    #[test]
    fn the_style_is_the_strongest_lean_and_needs_enough_decisions() {
        let c = counts(&[
            ("cautious", 5),
            ("bold", 2),
            ("customer_first", 6),
            ("company_first", 0),
        ]);
        assert_eq!(decision_style(&c, 7).unwrap().style, None);
        assert_eq!(decision_style(&c, 9).unwrap().style, Some("customer_first"));
    }

    #[test]
    fn shares_add_up_to_100_and_hide_small_groups() {
        let keys: Vec<String> = ["A", "B", "C"].iter().map(|s| s.to_string()).collect();
        let few = vec![("A".to_string(), 5), ("B".to_string(), 4)];
        assert_eq!(choice_shares(&few, &keys), None);
        let rows = vec![
            ("A".to_string(), 1),
            ("B".to_string(), 1),
            ("C".to_string(), 1),
        ];
        assert_eq!(choice_shares(&rows, &keys), None);
        let rows = vec![
            ("A".to_string(), 4),
            ("B".to_string(), 4),
            ("C".to_string(), 4),
        ];
        let out = choice_shares(&rows, &keys).unwrap();
        assert_eq!(out.iter().map(|s| u32::from(s.pct)).sum::<u32>(), 100);
        assert_eq!(out[0].pct, 34);
        // A key that is no longer an option is ignored.
        let rows = vec![
            ("A".to_string(), 8),
            ("Z".to_string(), 50),
            ("B".to_string(), 2),
        ];
        let out = choice_shares(&rows, &keys).unwrap();
        assert_eq!((out[0].pct, out[1].pct, out[2].pct), (80, 20, 0));
    }
}
