import '../../../core/api/models/models.dart';

/// One full-screen card of the swipe stack.
sealed class StackCard {
  const StackCard();

  /// Stable key for widget identity and tests.
  String get key;

  /// Index of the unit this card belongs to (reel + its question = one unit,
  /// a review = one unit). The done card has none.
  int? get unitIndex;
}

class ReelStackCard extends StackCard {
  const ReelStackCard({
    required this.item,
    required this.reel,
    required this.unitIndex,
    required this.hasQuestion,
  });

  final PlanItem item;
  final ReelPlayable reel;
  @override
  final int unitIndex;
  final bool hasQuestion;

  @override
  String get key => 'reel:${item.id}';
}

class QuestionStackCard extends StackCard {
  const QuestionStackCard({
    required this.item,
    required this.question,
    required this.unitIndex,
    required this.isReview,
    this.reviewNote,
  });

  final PlanItem item;
  final Question question;
  @override
  final int unitIndex;
  final bool isReview;
  final String? reviewNote;

  /// The question of a decision reel: the card is the decision, and the
  /// reveal is consequence, then policy. A review without its reel only learns
  /// this from the answer's outcome.
  bool get isDecision => item.reel?.isDecision ?? false;

  @override
  String get key => 'question:${item.id}';
}

class DoneStackCard extends StackCard {
  const DoneStackCard();

  @override
  String get key => 'done';

  @override
  int? get unitIndex => null;
}

/// A pause suggestion inside practice, after the company's break interval.
class BreakStackCard extends StackCard {
  const BreakStackCard(this.n);

  final int n;

  @override
  String get key => 'break:$n';

  @override
  int? get unitIndex => null;
}

/// Shown at the end of the loaded practice cards while the next batch loads.
class LoadingStackCard extends StackCard {
  const LoadingStackCard();

  @override
  String get key => 'loading';

  @override
  int? get unitIndex => null;
}

/// The end of practice: a cap, work hours, a pause, or nothing left to show.
class PracticeEndStackCard extends StackCard {
  const PracticeEndStackCard(this.stop);

  final PracticeStop? stop;

  @override
  String get key => 'practice-end';

  @override
  int? get unitIndex => null;
}

/// The end of a series run: every reel was offered once. The screen asks the
/// API whether the series is complete and says so; nothing follows this card.
class SeriesEndStackCard extends StackCard {
  const SeriesEndStackCard();

  @override
  String get key => 'series-end';

  @override
  int? get unitIndex => null;
}

/// What the learner picked on a question card and what the API said.
class StackAnswer {
  const StackAnswer({
    required this.chosenKey,
    this.outcome,
    this.pendingOffline = false,
  });

  final String chosenKey;
  final AnswerOutcome? outcome;

  /// Picked while offline: queued, no reveal until the API answers.
  final bool pendingOffline;

  bool get isRemembered => outcome?.isCorrect ?? false;

  /// The API graded this as a choice in a decision reel.
  bool get isDecision => outcome?.isDecision ?? false;

  StackAnswer copyWith({AnswerOutcome? outcome, bool? pendingOffline}) =>
      StackAnswer(
        chosenKey: chosenKey,
        outcome: outcome ?? this.outcome,
        pendingOffline: pendingOffline ?? this.pendingOffline,
      );
}

enum SegmentState { upcoming, active, answered, remembered }

/// Builds the card list for a plan. Always ends with the done card.
List<StackCard> buildStackCards(List<PlanItem> items) {
  final cards = contentCards(items)..add(const DoneStackCard());
  return List.unmodifiable(cards);
}

/// Reel and question cards for items, units numbered from [firstUnit].
/// Practice appends batches with this, then its own trailing card.
List<StackCard> contentCards(List<PlanItem> items, {int firstUnit = 0}) {
  final sorted = List<PlanItem>.of(items)
    ..sort((a, b) => a.position.compareTo(b.position));
  final cards = <StackCard>[];
  var unit = firstUnit;
  for (final item in sorted) {
    switch (item.kind) {
      case PlanItemKind.reel:
        final reel = item.reel;
        if (reel == null) continue;
        final q = item.effectiveQuestion;
        cards.add(
          ReelStackCard(
            item: item,
            reel: reel,
            unitIndex: unit,
            hasQuestion: q != null,
          ),
        );
        if (q != null) {
          cards.add(
            QuestionStackCard(
              item: item,
              question: q,
              unitIndex: unit,
              isReview: item.reason == PlanItemReason.review,
            ),
          );
        }
        unit++;
      case PlanItemKind.questionOnly:
        final q = item.effectiveQuestion;
        if (q == null) continue;
        // A review plays its reel again before the question, so the stack
        // always moves reel to question. Without a reel it is the question alone.
        final reviewReel = item.reel;
        if (reviewReel != null) {
          cards.add(
            ReelStackCard(
              item: item,
              reel: reviewReel,
              unitIndex: unit,
              hasQuestion: true,
            ),
          );
        }
        cards.add(
          QuestionStackCard(
            item: item,
            question: q,
            unitIndex: unit,
            isReview: true,
            reviewNote: item.reviewNote,
          ),
        );
        unit++;
    }
  }
  return cards;
}

/// The index of the first card after [index] that belongs to another unit
/// (used by "not for me" to skip a reel and its question), or null.
int? nextUnitStart(List<StackCard> cards, int index) {
  if (index < 0 || index >= cards.length) return null;
  final unit = cards[index].unitIndex;
  for (var j = index + 1; j < cards.length; j++) {
    if (unit == null || cards[j].unitIndex != unit) return j;
  }
  return null;
}

/// The loaded queue after a skip: reels of [topicName] from [from] onwards move
/// behind the others, so the next reel is about something else. Colleague
/// shares, mandatory reels, reviews and pause cards keep their places.
List<StackCard> deferTopic(
  List<StackCard> cards, {
  required int from,
  required String topicName,
}) {
  if (from < 0 || from >= cards.length) return cards;
  final groups = <List<StackCard>>[];
  for (final c in cards.skip(from)) {
    final u = c.unitIndex;
    if (u != null && groups.isNotEmpty && groups.last.first.unitIndex == u) {
      groups.last.add(c);
    } else {
      groups.add([c]);
    }
  }
  bool movable(List<StackCard> g) {
    final c = g.first;
    return c is ReelStackCard &&
        c.item.kind == PlanItemKind.reel &&
        !const {'shared', 'mandatory'}.contains(c.item.practiceReason);
  }

  bool sameTopic(List<StackCard> g) =>
      (g.first as ReelStackCard).reel.topicName == topicName;
  final pool = groups.where(movable).toList();
  final ordered = [
    ...pool.where((g) => !sameTopic(g)),
    ...pool.where(sameTopic),
  ].iterator;
  return List.unmodifiable([
    ...cards.take(from),
    for (final g in groups)
      if (movable(g)) ...(ordered..moveNext()).current else ...g,
  ]);
}

int unitCount(List<StackCard> cards) {
  var max = -1;
  for (final c in cards) {
    final u = c.unitIndex;
    if (u != null && u > max) max = u;
  }
  return max + 1;
}

/// Items the API already marked answered (resumed mid-day) count as answered
/// even though the phone never saw the outcome.
Map<String, StackAnswer> seedAnswers(List<PlanItem> items) => {
      for (final i in items)
        if (i.state == PlanItemState.answered)
          i.id: const StackAnswer(chosenKey: ''),
    };

/// Forward is refused on an unanswered question and on the done card.
bool canGoForward({
  required List<StackCard> cards,
  required int index,
  required Map<String, StackAnswer> answers,
}) {
  if (index < 0 || index >= cards.length - 1) return false;
  final card = cards[index];
  if (card is QuestionStackCard && !answers.containsKey(card.item.id)) {
    return false;
  }
  return true;
}

/// The reason forward was refused, for the toast.
bool isGatedByQuestion({
  required List<StackCard> cards,
  required int index,
  required Map<String, StackAnswer> answers,
}) {
  if (index < 0 || index >= cards.length) return false;
  final card = cards[index];
  return card is QuestionStackCard && !answers.containsKey(card.item.id);
}

bool canGoBackward(int index) => index > 0;

/// One segment per unit: upcoming / active / answered / remembered.
List<SegmentState> computeSegments({
  required List<StackCard> cards,
  required Map<String, StackAnswer> answers,
  required int currentIndex,
}) {
  final units = unitCount(cards);
  final current = currentIndex >= 0 && currentIndex < cards.length
      ? cards[currentIndex].unitIndex
      : null;
  final onDone = currentIndex == cards.length - 1;

  return List.generate(units, (u) {
    final unitCards = cards.where((c) => c.unitIndex == u).toList();
    final question = unitCards.whereType<QuestionStackCard>().firstOrNull;
    if (question != null) {
      final a = answers[question.item.id];
      if (a != null) {
        return a.isRemembered ? SegmentState.remembered : SegmentState.answered;
      }
    } else {
      // A reel without a question is done once the learner has moved past it.
      final lastIndex = cards.lastIndexWhere((c) => c.unitIndex == u);
      if (onDone || currentIndex > lastIndex) return SegmentState.answered;
    }
    if (current == u) return SegmentState.active;
    return SegmentState.upcoming;
  });
}

/// Count of remembered units and total units with a question.
({int remembered, int total}) rememberedTally(
  List<StackCard> cards,
  Map<String, StackAnswer> answers,
) {
  var total = 0;
  var remembered = 0;
  for (final c in cards.whereType<QuestionStackCard>()) {
    total++;
    if (answers[c.item.id]?.isRemembered ?? false) remembered++;
  }
  return (remembered: remembered, total: total);
}
