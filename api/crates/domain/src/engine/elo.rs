//! Question difficulty and personal ability as Elo ratings, corrected for guessing.
//!
//! The engine picks questions by predicted answer rate, so the people who see a question are
//! not a random sample and its plain answer rate is biased (Pelánek, *Computers & Education*
//! 2016). Elo compares each answer with what was expected of that person, so it stays usable.
//!
//! `P(correct) = g + (1 − g) · σ(ability − difficulty)`, with `g = 1 / options`. Only a person's
//! first answer to a question moves the ratings: later ones measure memory, not difficulty.

/// Ability of someone the engine knows nothing about.
pub const START_ABILITY: f32 = 0.0;
/// Ratings stay in this range, so one odd streak cannot run away.
pub const RATING_LIMIT: f32 = 5.0;
/// Answer rate assumed for a question nobody has answered or rated.
pub const PRIOR_CORRECT: f32 = 0.7;

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// Chance of a right answer by picking at random. A question has 2 to 5 options.
pub fn guess_rate(options: u8) -> f32 {
    1.0 / f32::from(options.clamp(2, 5))
}

pub fn p_correct(ability: f32, difficulty: f32, options: u8) -> f32 {
    let g = guess_rate(options);
    g + (1.0 - g) * sigmoid(ability - difficulty)
}

/// The rating at which someone of starting ability is right this often.
pub fn difficulty_for_rate(rate: f32, options: u8) -> f32 {
    let g = guess_rate(options);
    let known = ((rate - g) / (1.0 - g)).clamp(0.02, 0.98);
    -(known / (1.0 - known)).ln()
}

/// The ability at which a question of prior difficulty is answered right this often.
pub fn ability_for_rate(rate: f32, options: u8) -> f32 {
    difficulty_for_rate(PRIOR_CORRECT, options) - difficulty_for_rate(rate, options)
}

fn smoothed(correct: u32, answers: u32, prior: f32, weight: f32) -> f32 {
    (correct as f32 + prior * weight) / (answers as f32 + weight)
}

/// Where a question's rating starts: the answer rate so far, pulled toward the studio's
/// difficulty (1 easy to 5 hard) until about eight answers exist.
pub fn start_difficulty(answers: u32, correct: u32, studio: Option<i16>, options: u8) -> f32 {
    let prior = match studio {
        Some(d) => (0.9 - 0.08 * f32::from(d.clamp(1, 5))).clamp(0.3, 0.95),
        None => PRIOR_CORRECT,
    };
    difficulty_for_rate(smoothed(correct, answers, prior, 8.0), options)
}

/// Where a person's rating starts: their answer rate so far, pulled toward 70 %.
pub fn start_ability(answers: u32, correct: u32) -> f32 {
    ability_for_rate(smoothed(correct, answers, PRIOR_CORRECT, 10.0), 4)
}

/// Step size: large for the first answers, then settling (`1 / (1 + 0.05·n)`).
pub fn step(answers: u32) -> f32 {
    1.0 / (1.0 + 0.05 * answers as f32)
}

/// New `(ability, difficulty)` after one first answer.
pub fn update(
    ability: f32,
    ability_answers: u32,
    difficulty: f32,
    difficulty_answers: u32,
    options: u8,
    correct: bool,
) -> (f32, f32) {
    let surprise = f32::from(u8::from(correct)) - p_correct(ability, difficulty, options);
    (
        (ability + step(ability_answers) * surprise).clamp(-RATING_LIMIT, RATING_LIMIT),
        (difficulty - step(difficulty_answers) * surprise).clamp(-RATING_LIMIT, RATING_LIMIT),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rng::SplitMix64;

    #[test]
    fn rates_and_ratings_convert_both_ways() {
        for options in 2..=5 {
            for rate in [0.6, 0.7, 0.85] {
                let d = difficulty_for_rate(rate, options);
                assert!((p_correct(START_ABILITY, d, options) - rate).abs() < 0.001);
            }
        }
        assert!(ability_for_rate(0.9, 4) > 0.0 && ability_for_rate(0.5, 4) < 0.0);
    }

    #[test]
    fn nobody_is_predicted_below_chance() {
        assert!(p_correct(-5.0, 5.0, 4) >= 0.25);
        assert!(p_correct(-5.0, 5.0, 2) >= 0.5);
    }

    #[test]
    fn an_expected_answer_moves_less_than_a_surprise() {
        let d = difficulty_for_rate(0.9, 4);
        let (up, _) = update(0.0, 0, d, 0, 4, true);
        let (down, harder) = update(0.0, 0, d, 0, 4, false);
        assert!(up > 0.0 && up < -down);
        assert!(harder > d);
        assert!(step(100) < step(0) / 5.0);
    }

    /// Two equally hard questions, one shown mostly to strong people and one to weak people:
    /// the plain answer rate calls the second much harder, Elo does not.
    #[test]
    fn difficulty_does_not_depend_on_who_was_asked() {
        let mut rng = SplitMix64::from_parts(&[7, 11]);
        let truth = 0.0;
        let mut abilities = [0.0f32; 200];
        let mut seen = [0u32; 200];
        let real = |i: usize| if i < 100 { 1.5 } else { -1.5 };
        // Everyone first answers thirty other questions of known, average difficulty.
        for _ in 0..30 {
            for i in 0..200 {
                let ok = rng.next_f32() < p_correct(real(i), 0.0, 4);
                abilities[i] = update(abilities[i], seen[i], 0.0, 1_000_000, 4, ok).0;
                seen[i] += 1;
            }
        }
        let mut ratings = [0.0f32; 2];
        let mut right = [0u32; 2];
        for (q, people) in [(0usize, 0..100usize), (1, 100..200)] {
            for (n, i) in people.enumerate() {
                let ok = rng.next_f32() < p_correct(real(i), truth, 4);
                right[q] += u32::from(ok);
                ratings[q] = update(
                    abilities[i],
                    seen[i],
                    ratings[q],
                    u32::try_from(n).unwrap(),
                    4,
                    ok,
                )
                .1;
            }
        }
        assert!(
            right[0] > right[1] + 20,
            "answer rates look very different: {right:?}"
        );
        assert!((ratings[0] - ratings[1]).abs() < 1.2, "{ratings:?}");
    }
}
