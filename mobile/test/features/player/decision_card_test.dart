import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/theme.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/core/api/reelearn_api.dart';
import 'package:reelearn_mobile/features/player/domain/stack_model.dart';
import 'package:reelearn_mobile/features/player/presentation/question_card_view.dart';
import 'package:reelearn_mobile/features/player/presentation/reel_card_view.dart';
import 'package:reelearn_mobile/features/player/presentation/swipe_stack.dart';

import '../../helpers.dart';

const decisionItem = PlanItem(
  id: 'decision-item',
  position: 1,
  kind: PlanItemKind.reel,
  reason: PlanItemReason.isNew,
  state: PlanItemState.pending,
  reel: Fixtures.reelDecision,
);

const decisionCard = QuestionStackCard(
  item: decisionItem,
  question: Fixtures.question4,
  unitIndex: 0,
  isReview: false,
);

const lessonCard = QuestionStackCard(
  item: PlanItem(
    id: 'lesson-item',
    position: 1,
    kind: PlanItemKind.reel,
    reason: PlanItemReason.isNew,
    state: PlanItemState.pending,
    reel: Fixtures.reel2,
  ),
  question: Fixtures.question2,
  unitIndex: 0,
  isReview: false,
);

/// What the API answers for the decision question, as the fake API builds it.
AnswerOutcome decisionOutcome(
  String key, {
  bool shares = true,
  bool clip = true,
}) {
  final o = Fixtures.decisionOutcomes[Fixtures.question4Id]![key]!;
  return AnswerOutcome(
    isCorrect: key == 'B',
    correctKey: 'B',
    explanation: Fixtures.explanations[Fixtures.question4Id],
    nextDueOn: '2026-11-02',
    planStatus: PlanStatus.open,
    grade: o.grade,
    consequence: o.consequence,
    outcomeVideoUrl: clip ? 'https://media.example/outcome.mp4' : null,
    outcomeDurationMs: clip ? 20000 : null,
    choiceShares: shares ? Fixtures.choiceShares[Fixtures.question4Id] : null,
  );
}

class _Host extends StatefulWidget {
  const _Host({
    required this.card,
    required this.outcomeFor,
    this.mediaBuilder,
    this.onNext,
    this.onPrevious,
    super.key,
  });

  final QuestionStackCard card;
  final AnswerOutcome Function(String key) outcomeFor;
  final ReelMediaBuilder? mediaBuilder;
  final VoidCallback? onNext;
  final VoidCallback? onPrevious;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  StackAnswer? answer;

  @override
  Widget build(BuildContext context) => Scaffold(
        body: QuestionCardView(
          card: widget.card,
          answer: answer,
          mediaBuilder: widget.mediaBuilder,
          onNext: widget.onNext,
          onPrevious: widget.onPrevious,
          onPick: (key) => setState(
            () => answer = StackAnswer(
              chosenKey: key,
              outcome: widget.outcomeFor(key),
            ),
          ),
        ),
      );
}

Color materialColorOf(WidgetTester tester, Key key) => tester
    .widget<Material>(
      find.descendant(of: find.byKey(key), matching: find.byType(Material)),
    )
    .color!;

const policy =
    'Without a receipt, offer an exchange or store credit. A cash refund needs a supervisor.';

void main() {
  testWidgets(
      'decision flow: choose, what happens next, what policy says, how colleagues chose',
      (tester) async {
    tallViewport(tester, height: 1600);
    await tester.pumpWidget(
      wrapApp(const _Host(card: decisionCard, outcomeFor: decisionOutcome)),
    );
    // Before the choice: the decision, labelled, with nothing given away.
    expect(find.byKey(const Key('decision-chip')), findsOneWidget);
    expect(find.text('Your call'), findsOneWidget);
    expect(find.text(Fixtures.question4.prompt), findsOneWidget);
    expect(find.byKey(const Key('decision-panel')), findsNothing);
    expect(find.byKey(const Key('choice-shares')), findsNothing);

    await tester.tap(find.byKey(const Key('option-A')));
    await tester.pumpAndSettle();

    // What happens next, and a gentle line about the choice.
    expect(find.text('What happens next'), findsOneWidget);
    expect(
      find.textContaining('The customer leaves without the item sorted'),
      findsOneWidget,
    );
    expect(
      find.text("A reasonable choice — there's a stronger one"),
      findsOneWidget,
    );
    // The strongest option is marked; the person's own is named, not judged.
    expect(materialColorOf(tester, const Key('option-B')), Brand.mint);
    expect(find.text('Strongest choice'), findsOneWidget);
    expect(materialColorOf(tester, const Key('option-A')), Brand.white);
    expect(find.text('Your choice'), findsOneWidget);
    // Policy comes next, not yet.
    expect(find.text(policy), findsNothing);
    expect(find.byKey(const Key('decision-outcome')), findsNothing);
    expect(find.text('Remembered.'), findsNothing);
    expect(find.text('Not quite.'), findsNothing);
    expect(visibleColors(tester).where(isReddish), isEmpty);

    await tester.tap(find.byKey(const Key('decision-show-policy')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('decision-policy-title')), findsOneWidget);
    expect(find.text(policy), findsOneWidget);
    expect(find.textContaining('Comes back on'), findsOneWidget);
    expect(find.byKey(const Key('decision-outcome')), findsOneWidget);
    expect(find.text('See it done well'), findsOneWidget);

    // How colleagues chose: a bar per option, the full line on their own.
    expect(find.text('How colleagues chose'), findsOneWidget);
    for (final k in ['A', 'B', 'C']) {
      expect(find.byKey(Key('share-bar-$k')), findsOneWidget);
    }
    expect(find.text('24% of colleagues chose this'), findsOneWidget);
    expect(find.text('62%'), findsOneWidget);
    expect(find.text('14%'), findsOneWidget);
    expect(
      tester
          .widget<LinearProgressIndicator>(
            find.byKey(const Key('share-bar-B')),
          )
          .value,
      closeTo(0.62, 0.001),
    );
    expect(visibleColors(tester).where(isReddish), isEmpty);
  });

  testWidgets(
      'a reveal taller than the screen scrolls, and a pull past either end moves on or back',
      (tester) async {
    tester.view.physicalSize = const Size(390, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final moves = <String>[];
    await tester.pumpWidget(
      wrapApp(
        _Host(
          card: decisionCard,
          outcomeFor: decisionOutcome,
          onNext: () => moves.add('next'),
          onPrevious: () => moves.add('previous'),
        ),
      ),
    );
    final list = find.byType(Scrollable);
    ScrollPosition position() => tester.state<ScrollableState>(list).position;

    // Before the choice nothing scrolls: the swipe belongs to the stack.
    expect(position().physics, isA<NeverScrollableScrollPhysics>());
    await tester.tap(find.byKey(const Key('option-A')));
    await tester.pumpAndSettle();
    expect(position().maxScrollExtent, greaterThan(0));

    // A short drag only scrolls.
    await tester.drag(list, const Offset(0, -60));
    await tester.pumpAndSettle();
    expect(position().pixels, greaterThan(0));
    expect(moves, isEmpty);

    // To the end and past it: on to the next card.
    await tester.drag(list, const Offset(0, -900));
    await tester.pumpAndSettle();
    expect(position().pixels, position().maxScrollExtent);
    expect(moves, ['next']);

    // Back to the top and past it: back to the reel.
    await tester.drag(list, const Offset(0, 900));
    await tester.pumpAndSettle();
    expect(position().pixels, 0);
    expect(moves, ['next', 'previous']);
  });

  testWidgets('the grade line is gentle for every grade', (tester) async {
    tallViewport(tester, height: 1600);
    for (final (key, line) in [
      ('B', "That's the strongest choice"),
      ('C', "There's a better way"),
    ]) {
      await tester.pumpWidget(
        wrapApp(
          _Host(
            key: ValueKey(key),
            card: decisionCard,
            outcomeFor: decisionOutcome,
          ),
        ),
      );
      await tester.tap(find.byKey(Key('option-$key')));
      await tester.pumpAndSettle();
      expect(find.text(line), findsOneWidget);
      expect(materialColorOf(tester, const Key('option-B')), Brand.mint);
      expect(visibleColors(tester).where(isReddish), isEmpty);
    }
  });

  testWidgets(
      '"See it done well" plays the clip over the card and returns when it ends or is closed',
      (tester) async {
    tallViewport(tester, height: 1600);
    ReelMediaRequest? playing;
    await tester.pumpWidget(
      wrapApp(
        _Host(
          card: decisionCard,
          outcomeFor: decisionOutcome,
          mediaBuilder: (context, req) {
            playing = req;
            return const SizedBox.expand();
          },
        ),
      ),
    );
    await tester.tap(find.byKey(const Key('option-C')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('decision-show-policy')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outcome-clip')), findsNothing);

    await tester.tap(find.byKey(const Key('decision-outcome')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outcome-clip')), findsOneWidget);
    expect(playing!.reel.videoUrl, 'https://media.example/outcome.mp4');
    expect(playing!.isActive, isTrue);

    // Half-way: still playing. At the end: back on the card.
    playing!.onProgress(10000, 20000);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outcome-clip')), findsOneWidget);
    playing!.onProgress(20000, 20000);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outcome-clip')), findsNothing);
    expect(find.text(policy), findsOneWidget);

    // Open again and close by hand.
    await tester.tap(find.byKey(const Key('decision-outcome')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('outcome-close')));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('outcome-clip')), findsNothing);
    expect(find.text(policy), findsOneWidget);
  });

  testWidgets('no clip, no button; shares withheld, no block', (tester) async {
    tallViewport(tester, height: 1600);
    await tester.pumpWidget(
      wrapApp(
        _Host(
          card: decisionCard,
          outcomeFor: (k) => decisionOutcome(k, shares: false, clip: false),
        ),
      ),
    );
    await tester.tap(find.byKey(const Key('option-A')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('decision-show-policy')));
    await tester.pumpAndSettle();
    expect(find.text(policy), findsOneWidget);
    expect(find.byKey(const Key('decision-outcome')), findsNothing);
    expect(find.byKey(const Key('choice-shares')), findsNothing);
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(find.textContaining('of colleagues chose this'), findsNothing);
  });

  group('how colleagues chose on a lesson reel', () {
    AnswerOutcome lessonOutcome(String key, {required bool shares}) =>
        AnswerOutcome(
          isCorrect: key == 'B',
          correctKey: 'B',
          explanation: Fixtures.explanations[Fixtures.question2Id],
          nextDueOn: '2026-11-02',
          planStatus: PlanStatus.open,
          choiceShares:
              shares ? Fixtures.choiceShares[Fixtures.question2Id] : null,
        );

    testWidgets('shown after answering, with the usual lesson feedback',
        (tester) async {
      await tester.pumpWidget(
        wrapApp(
          _Host(
            card: lessonCard,
            outcomeFor: (k) => lessonOutcome(k, shares: true),
          ),
        ),
      );
      expect(find.byType(LinearProgressIndicator), findsNothing);
      await tester.tap(find.byKey(const Key('option-B')));
      await tester.pumpAndSettle();
      expect(find.text('Remembered.'), findsOneWidget);
      expect(find.byKey(const Key('feedback-box')), findsOneWidget);
      expect(find.byKey(const Key('decision-panel')), findsNothing);
      expect(find.byKey(const Key('decision-chip')), findsNothing);
      expect(find.text('How colleagues chose'), findsOneWidget);
      expect(find.text('58% of colleagues chose this'), findsOneWidget);
      expect(find.text('31%'), findsOneWidget);
      expect(find.text('11%'), findsOneWidget);
      expect(visibleColors(tester).where(isReddish), isEmpty);
    });

    testWidgets('hidden entirely when the API sends none', (tester) async {
      await tester.pumpWidget(
        wrapApp(
          _Host(
            card: lessonCard,
            outcomeFor: (k) => lessonOutcome(k, shares: false),
          ),
        ),
      );
      await tester.tap(find.byKey(const Key('option-A')));
      await tester.pumpAndSettle();
      expect(find.text('Not quite.'), findsOneWidget);
      expect(find.byKey(const Key('choice-shares')), findsNothing);
      expect(find.text('How colleagues chose'), findsNothing);
      expect(find.byType(LinearProgressIndicator), findsNothing);
      expect(find.textContaining('of colleagues chose this'), findsNothing);
    });
  });

  group('in the player', () {
    Widget stack({
      required Future<AnswerOutcome?> Function(QuestionStackCard, String)
          onPick,
      Duration? autoAdvance,
      void Function(int)? onIndex,
    }) =>
        wrapApp(
          Scaffold(
            body: SwipeStack(
              cards: buildStackCards(const [decisionItem]),
              reducedMotion: true,
              autoAdvanceAfterAnswer: autoAdvance,
              onIndexChanged: onIndex,
              onPick: onPick,
              onClose: () {},
              onBackToWork: () {},
              onOpenSaved: () {},
            ),
          ),
        );

    testWidgets(
        'a decision reel is labelled, never moves on by itself, and has a next button',
        (tester) async {
      tallViewport(tester, height: 1600);
      var index = 0;
      await tester.pumpWidget(
        stack(
          onIndex: (i) => index = i,
          autoAdvance: const Duration(milliseconds: 100),
          onPick: (_, key) async => decisionOutcome(key),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('reel-decision-chip')), findsOneWidget);
      expect(find.text('Swipe up to make your call'), findsOneWidget);

      await tester.drag(
        find.byKey(const Key('swipe-stack')),
        const Offset(0, -700),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('option-B')).first);
      await tester.pumpAndSettle(const Duration(seconds: 1));
      // Still on the decision: the person reads at their own pace.
      expect(find.text('What happens next'), findsOneWidget);
      expect(find.text("That's the strongest choice"), findsOneWidget);
      expect(index, 1);

      await tester.tap(find.byKey(const Key('question-next')));
      await tester.pumpAndSettle();
      expect(index, 2);
    });
  });

  group('parsing', () {
    test('an answer from an older API has no decision fields and no shares',
        () {
      final o = AnswerOutcome.fromJson({
        'is_correct': true,
        'correct_key': 'B',
        'explanation': 'Because.',
        'next_due_on': '2026-11-02',
        'plan_status': 'open',
      });
      expect(o.grade, isNull);
      expect(o.consequence, isNull);
      expect(o.outcomeVideoUrl, isNull);
      expect(o.choiceShares, isNull);
      expect(o.isDecision, isFalse);
    });

    test('a decision answer parses, and survives values it does not know', () {
      final o = AnswerOutcome.fromJson({
        'is_correct': false,
        'correct_key': 'B',
        'explanation': 'Policy.',
        'next_due_on': '2026-11-02',
        'plan_status': 'open',
        'grade': 'acceptable',
        'consequence': 'The line grows.',
        'outcome_video_url': 'https://media.example/o.mp4',
        'outcome_duration_ms': 18000,
        'choice_shares': [
          {'key': 'A', 'pct': 40},
          {'key': 'B', 'pct': 60},
          'noise',
        ],
      });
      expect(o.grade, DecisionGrade.acceptable);
      expect(o.isDecision, isTrue);
      expect(o.consequence, 'The line grows.');
      expect(o.outcomeDurationMs, 18000);
      expect(o.choiceShares!.map((s) => '${s.key}:${s.pct}'), ['A:40', 'B:60']);
      // Round trip, as the fake API's idempotent replay does.
      expect(AnswerOutcome.fromJson(o.toJson()).choiceShares!.length, 2);

      final odd = AnswerOutcome.fromJson({
        'is_correct': false,
        'correct_key': 'B',
        'next_due_on': '2026-11-02',
        'plan_status': 'open',
        'grade': 'excellent',
        'consequence': 'Something.',
        'outcome_video_url': null,
        'choice_shares': null,
      });
      expect(odd.grade, isNull);
      expect(odd.shownGrade, DecisionGrade.poor);
      expect(odd.isDecision, isTrue);
      expect(odd.choiceShares, isNull);
    });

    test('a reel is a lesson unless the API says decision', () {
      Json reel([Object? format]) => {
            'id': 'r',
            'title': 't',
            'topic_name': 'x',
            'language': 'en',
            'duration_ms': 1000,
            'video_url': 'https://media.example/r.mp4',
            'captions_on_by_default': true,
            if (format != null) 'format': format,
          };
      expect(ReelPlayable.fromJson(reel()).format, ReelFormat.lesson);
      expect(ReelPlayable.fromJson(reel('decision')).isDecision, isTrue);
      expect(
        ReelPlayable.fromJson(reel('quiz_show')).format,
        ReelFormat.lesson,
      );
      expect(Fixtures.reelDecision.copyWith(saved: true).isDecision, isTrue);
    });

    test('the fake API grades a decision and shares how colleagues chose',
        () async {
      final env = TestEnv(signedInAs: Fixtures.sara);
      final o = await env.api.postAnswer(
        const AnswerEvent(questionId: Fixtures.question4Id, chosenKey: 'C'),
        idempotencyKey: 'k1',
      );
      expect(o.grade, DecisionGrade.poor);
      expect(o.correctKey, 'B');
      expect(o.consequence, contains('till is short'));
      expect(o.outcomeVideoUrl, isNotNull);
      expect(o.choiceShares!.fold<int>(0, (a, s) => a + s.pct), 100);

      env.api.shareChoices = false;
      final quiet = await env.api.postAnswer(
        const AnswerEvent(questionId: Fixtures.question4Id, chosenKey: 'B'),
        idempotencyKey: 'k2',
      );
      expect(quiet.grade, DecisionGrade.best);
      expect(quiet.choiceShares, isNull);
    });
  });
}
