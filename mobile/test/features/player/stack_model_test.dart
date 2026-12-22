import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/features/player/domain/stack_model.dart';

void main() {
  final cards = buildStackCards(Fixtures.planItems);

  test('builds reel+question per reel item, one card per review, done last',
      () {
    expect(cards.length, 6);
    expect(cards[0], isA<ReelStackCard>());
    expect(cards[1], isA<QuestionStackCard>());
    expect(cards[2], isA<ReelStackCard>());
    expect(cards[3], isA<QuestionStackCard>());
    expect(cards[4], isA<QuestionStackCard>());
    expect((cards[4] as QuestionStackCard).isReview, isTrue);
    expect(cards.last, isA<DoneStackCard>());
    expect(unitCount(cards), 3);
  });

  test('forward is gated on an unanswered question, never on the done card',
      () {
    expect(canGoForward(cards: cards, index: 0, answers: const {}), isTrue);
    expect(canGoForward(cards: cards, index: 1, answers: const {}), isFalse);
    expect(
      isGatedByQuestion(cards: cards, index: 1, answers: const {}),
      isTrue,
    );
    final answered = {Fixtures.item1Id: const StackAnswer(chosenKey: 'B')};
    expect(canGoForward(cards: cards, index: 1, answers: answered), isTrue);
    expect(canGoForward(cards: cards, index: 5, answers: answered), isFalse);
    expect(canGoBackward(0), isFalse);
    expect(canGoBackward(1), isTrue);
  });

  test('segments: upcoming / active / remembered / answered', () {
    expect(
      computeSegments(cards: cards, answers: const {}, currentIndex: 0),
      [SegmentState.active, SegmentState.upcoming, SegmentState.upcoming],
    );
    const right = AnswerOutcome(
      isCorrect: true,
      correctKey: 'B',
      nextDueOn: '2026-11-02',
      planStatus: PlanStatus.open,
    );
    const wrong = AnswerOutcome(
      isCorrect: false,
      correctKey: 'B',
      nextDueOn: '2026-11-02',
      planStatus: PlanStatus.open,
    );
    final answers = {
      Fixtures.item1Id: const StackAnswer(chosenKey: 'B', outcome: right),
      Fixtures.item2Id: const StackAnswer(chosenKey: 'A', outcome: wrong),
    };
    expect(
      computeSegments(cards: cards, answers: answers, currentIndex: 4),
      [SegmentState.remembered, SegmentState.answered, SegmentState.active],
    );
    expect(rememberedTally(cards, answers), (remembered: 1, total: 3));
  });

  test('seedAnswers marks items the API already answered', () {
    final items = [
      Fixtures.planItems[0].copyWith(state: PlanItemState.answered),
      Fixtures.planItems[1],
    ];
    expect(seedAnswers(items).keys, [Fixtures.item1Id]);
  });

  test(
      'content cards continue unit numbering and "not for me" skips a whole unit',
      () {
    final first = contentCards(Fixtures.planItems);
    expect(unitCount(first), 3);
    final more = contentCards(Fixtures.planItems, firstUnit: 3);
    expect(more.first.unitIndex, 3);
    final cards = [...first, const LoadingStackCard()];
    // Reel 1 (unit 0) and its question: the next unit starts at index 2.
    expect(nextUnitStart(cards, 0), 2);
    expect(nextUnitStart(cards, 1), 2);
    expect(cards.last.unitIndex, isNull);
    expect(nextUnitStart(cards, cards.length - 1), isNull);
  });

  test('a review with its reel plays the reel, then asks the question', () {
    final review = Fixtures.planItems
        .firstWhere((i) => i.kind == PlanItemKind.questionOnly)
        .copyWith(reel: Fixtures.reel1);
    final cards = contentCards([review]);
    expect(cards, hasLength(2));
    expect(cards[0], isA<ReelStackCard>());
    final question = cards[1] as QuestionStackCard;
    expect(question.isReview, isTrue);
    expect(question.unitIndex, (cards[0] as ReelStackCard).unitIndex);
    expect((cards[0] as ReelStackCard).hasQuestion, isTrue);
  });

  group('steering the loaded queue away from a topic', () {
    PlanItem item(String id, String topic, {String reason = 'interest'}) =>
        PlanItem(
          id: id,
          position: 0,
          kind: reason == 'review'
              ? PlanItemKind.questionOnly
              : PlanItemKind.reel,
          reason: PlanItemReason.isNew,
          state: PlanItemState.pending,
          question: Fixtures.question1,
          practiceReason: reason,
          inPlan: false,
          reel: ReelPlayable(
            id: id,
            title: id,
            topicName: topic,
            language: 'en',
            durationMs: 30000,
            videoUrl: '',
            captionsOnByDefault: true,
          ),
        );

    List<String> order(List<StackCard> cards) =>
        [for (final c in cards.whereType<ReelStackCard>()) c.item.id];

    test('moves its reels, with their questions, behind the others', () {
      final cards = contentCards([
        item('now', 'Safety'),
        item('a', 'Safety'),
        item('b', 'Service'),
        item('c', 'Safety'),
        item('d', 'Sales'),
      ]);
      final after = deferTopic(cards, from: 2, topicName: 'Safety');
      expect(order(after), ['now', 'b', 'd', 'a', 'c']);
      expect(after, hasLength(cards.length));
      for (final (i, c) in after.indexed) {
        if (c is ReelStackCard) {
          expect((after[i + 1] as QuestionStackCard).item.id, c.item.id);
        }
      }
    });

    test('shares, mandatory reels, reviews and the last card stay put', () {
      final cards = [
        ...contentCards([
          item('now', 'Safety'),
          item('sent', 'Safety', reason: 'shared'),
          item('must', 'Safety', reason: 'mandatory'),
          item('a', 'Safety'),
          item('due', 'Safety', reason: 'review'),
          item('b', 'Service'),
        ]),
        const LoadingStackCard(),
      ];
      final after = deferTopic(cards, from: 2, topicName: 'Safety');
      expect(order(after), ['now', 'sent', 'must', 'b', 'due', 'a']);
      expect(after.last, isA<LoadingStackCard>());
    });
  });
}
