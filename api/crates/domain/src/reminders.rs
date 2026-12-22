//! Reminder wording. Each person gets the wording they saw longest ago, in their own language,
//! so a reminder does not turn into wallpaper (Duolingo, KDD 2020: repeating the last wording
//! did worse than picking one at random).
//!
//! House rules for new lines: say what is ready and how long it takes. No guilt, no invented
//! urgency, no mention of a streak about to be lost, no naming of colleagues.

/// `(id, English, Arabic, Urdu)`. `{name}` is the first name. Ids are stored with each
/// delivery: add lines freely, but never reuse an id for different words.
const LINES: [(&str, &str, &str, &str); 6] = [
    (
        "ready",
        "{name}, your minute for today is ready whenever you are.",
        "{name}، دقيقتك اليوم جاهزة متى ما ناسبك الوقت.",
        "{name}، آج کا آپ کا منٹ تیار ہے، جب بھی آپ چاہیں۔",
    ),
    (
        "short",
        "{name}, a few short reels and a question each. About a minute, then back to work.",
        "{name}، ريلات قصيرة وسؤال لكل منها. حوالي دقيقة ثم تعود إلى عملك.",
        "{name}، چند مختصر ریلز اور ہر ایک کے بعد ایک سوال۔ تقریباً ایک منٹ۔",
    ),
    (
        "new",
        "{name}, today's reels were picked for your job. Open them when you have a minute.",
        "{name}، ريلات اليوم مختارة لعملك. افتحها عندما تتوفر لك دقيقة.",
        "{name}، آج کی ریلز آپ کے کام کے مطابق چنی گئی ہیں۔ ایک منٹ ملے تو دیکھ لیں۔",
    ),
    (
        "break",
        "{name}, a quiet moment? Today's minute fits in it.",
        "{name}، لديك لحظة هادئة؟ دقيقة اليوم تكفيها.",
        "{name}، ایک فارغ لمحہ ہے؟ آج کا منٹ اسی میں ہو جائے گا۔",
    ),
    (
        "remember",
        "{name}, a quick look today makes last week's reels easier to remember.",
        "{name}، نظرة سريعة اليوم تسهّل تذكّر ريلات الأسبوع الماضي.",
        "{name}، آج ایک مختصر نظر پچھلے ہفتے کی ریلز یاد رکھنا آسان بناتی ہے۔",
    ),
    (
        "pace",
        "{name}, today's reels are here. Start with one if that is all the time you have.",
        "{name}، ريلات اليوم بانتظارك. ابدأ بواحد إن كان وقتك ضيقًا.",
        "{name}، آج کی ریلز موجود ہیں۔ وقت کم ہو تو ایک سے شروع کریں۔",
    ),
];

/// Sent once to someone back after a week or more. Of 53 programmes in a trial with 61,293
/// gym members, rewarding the return after a miss did best (Milkman et al., Nature 2021).
const WELCOME_BACK: (&str, &str, &str, &str) = (
    "welcome_back",
    "{name}, you can pick up right where you left off. One short reel is enough to start.",
    "{name}، يمكنك المتابعة من حيث توقفت. ريل قصير واحد يكفي للبداية.",
    "{name}، آپ وہیں سے شروع کر سکتے ہیں جہاں چھوڑا تھا۔ شروعات کے لیے ایک مختصر ریل کافی ہے۔",
);
/// Days away after which the welcome-back line is used.
pub const WELCOME_BACK_DAYS: i64 = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wording {
    pub id: &'static str,
    pub text: String,
}

/// The line to send next. `recent` holds the ids this person got before, newest first.
/// `days_away` is the time since they last opened the app. `salt` spreads people over the
/// unseen lines, so a team does not all get the same one.
pub fn pick(
    recent: &[String],
    language: &str,
    first_name: &str,
    days_away: i64,
    salt: u128,
) -> Wording {
    let n = LINES.len();
    let start = usize::try_from(salt % (n as u128)).unwrap_or(0);
    let age = |id: &str| recent.iter().position(|r| r == id).unwrap_or(usize::MAX);
    let mut best = &LINES[start];
    for k in 1..n {
        let line = &LINES[(start + k) % n];
        if age(line.0) > age(best.0) {
            best = line;
        }
    }
    if days_away >= WELCOME_BACK_DAYS && recent.first().map(String::as_str) != Some(WELCOME_BACK.0)
    {
        best = &WELCOME_BACK;
    }
    let text = match language {
        "ar" => best.2,
        "ur" => best.3,
        _ => best.1,
    };
    Wording {
        id: best.0,
        text: text.replace("{name}", first_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_line_is_used_before_one_repeats() {
        let mut recent: Vec<String> = vec![];
        for _ in 0..LINES.len() {
            recent.insert(0, pick(&recent, "en", "Sara", 0, 4).id.to_string());
        }
        assert_eq!(recent.iter().collect::<HashSet<_>>().len(), LINES.len());
        let oldest = recent.last().cloned();
        assert_eq!(
            Some(pick(&recent, "en", "Sara", 0, 1).id.to_string()),
            oldest
        );
    }

    #[test]
    fn each_language_has_its_own_words_and_the_name() {
        let all: HashSet<String> = ["en", "ar", "ur"]
            .iter()
            .map(|l| pick(&[], l, "Sara", 0, 0).text)
            .collect();
        assert_eq!(all.len(), 3);
        assert!(all.iter().all(|t| t.contains("Sara") && !t.contains('{')));
        assert_eq!(pick(&[], "hi", "Sara", 0, 0), pick(&[], "en", "Sara", 0, 0));
    }

    #[test]
    fn ids_are_unique_and_the_copy_keeps_the_house_rules() {
        assert_eq!(
            LINES.iter().map(|l| l.0).collect::<HashSet<_>>().len(),
            LINES.len()
        );
        for (_, en, ..) in LINES.into_iter().chain([WELCOME_BACK]) {
            for banned in [
                "scroll",
                "feed",
                "binge",
                "addictive",
                "streak",
                "lose",
                "miss",
                "last chance",
            ] {
                assert!(!en.to_lowercase().contains(banned), "{en}");
            }
        }
    }

    #[test]
    fn a_week_away_gets_one_welcome_back_then_the_usual_lines() {
        let first = pick(&["ready".into()], "en", "Sara", 9, 0);
        assert_eq!(first.id, "welcome_back");
        assert_ne!(
            pick(&["welcome_back".into()], "en", "Sara", 10, 0).id,
            "welcome_back"
        );
        assert_ne!(pick(&[], "en", "Sara", 6, 0).id, "welcome_back");
    }
}
