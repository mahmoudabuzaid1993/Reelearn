import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/l10n/gen/app_localizations.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/features/player/domain/stack_model.dart';
import 'package:reelearn_mobile/features/player/presentation/reel_card_view.dart';
import 'package:reelearn_mobile/features/series/application/series_play_controller.dart';
import 'package:reelearn_mobile/features/series/presentation/series_play_screen.dart';
import 'package:reelearn_mobile/features/series/presentation/series_screen.dart';
import 'package:reelearn_mobile/features/today/presentation/today_screen.dart';

import '../../helpers.dart';

MySeries seriesWith({required Set<String> done}) {
  final reels = [
    for (final r in Fixtures.series.reels)
      r.copyWith(done: done.contains(r.reelId)),
  ];
  return MySeries(
    id: Fixtures.series.id,
    title: Fixtures.series.title,
    titleAr: Fixtures.series.titleAr,
    description: Fixtures.series.description,
    total: reels.length,
    done: reels.where((r) => r.done).length,
    nextReelId: reels.where((r) => !r.done).firstOrNull?.reelId,
    minutes: 2,
    reels: reels,
  );
}

Widget body(MySeries s, {VoidCallback? onPlay, Locale? locale}) => wrapApp(
      Scaffold(body: SeriesBody(series: s, onPlay: onPlay ?? () {})),
      locale: locale ?? const Locale('en'),
    );

Widget today({List<MySeries> series = const [], Locale? locale}) => wrapApp(
      Scaffold(
        body: TodayBody(
          plan: Fixtures.plan,
          name: 'Sara',
          onStart: () {},
          onOpenSaved: () {},
          onOpenDone: () {},
          series: series,
        ),
      ),
      locale: locale ?? const Locale('en'),
    );

Future<void> settle() async {
  for (var i = 0; i < 8; i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

const allReels = {
  Fixtures.reel1Id,
  Fixtures.reelDecisionId,
  Fixtures.reel2Id,
};

void main() {
  group('series screen', () {
    testWidgets('shows progress, the reels in order with ticks, and Continue',
        (tester) async {
      tallViewport(tester);
      var played = 0;
      await tester.pumpWidget(
        body(Fixtures.series, onPlay: () => played++),
      );
      expect(find.text('Returns with confidence'), findsOneWidget);
      expect(find.text('1 of 3 · about 2 minutes'), findsOneWidget);
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.descendant(
                of: find.byKey(const Key('series-progress')),
                matching: find.byType(LinearProgressIndicator),
              ),
            )
            .value,
        closeTo(1 / 3, 0.001),
      );
      // Ordered list, one tick for the finished reel.
      final titles = [for (final r in Fixtures.series.reels) r.title];
      final ys = [
        for (final t in titles) tester.getTopLeft(find.text(t)).dy,
      ];
      expect(ys, orderedEquals([...ys]..sort()));
      expect(find.byKey(const Key('series-reel-done')), findsOneWidget);
      // The decision reel is labelled in the list.
      expect(
        find.descendant(
          of: find.byKey(const Key('series-reel-${Fixtures.reelDecisionId}')),
          matching: find.text('Your call'),
        ),
        findsOneWidget,
      );
      expect(find.text('Your call'), findsOneWidget);

      expect(find.text('Continue'), findsOneWidget);
      await tester.tap(find.byKey(const Key('series-start')));
      expect(played, 1);
      expect(find.byKey(const Key('series-complete')), findsNothing);
    });

    testWidgets('says Start before the first reel', (tester) async {
      tallViewport(tester);
      await tester.pumpWidget(body(seriesWith(done: {})));
      expect(find.text('Start'), findsOneWidget);
      expect(find.text('0 of 3 · about 2 minutes'), findsOneWidget);
      expect(find.byKey(const Key('series-reel-done')), findsNothing);
    });

    testWidgets('a finished series says so and offers nothing to start',
        (tester) async {
      tallViewport(tester);
      await tester.pumpWidget(body(seriesWith(done: allReels)));
      expect(find.byKey(const Key('series-complete')), findsOneWidget);
      expect(find.text('Series complete'), findsOneWidget);
      expect(find.text('3 of 3 · about 2 minutes'), findsOneWidget);
      expect(find.byKey(const Key('series-start')), findsNothing);
      expect(find.text('Continue'), findsNothing);
      expect(find.byKey(const Key('series-reel-done')), findsNWidgets(3));
    });

    testWidgets('an Arabic app shows the Arabic title when there is one',
        (tester) async {
      tallViewport(tester);
      await tester
          .pumpWidget(body(Fixtures.series, locale: const Locale('ar')));
      expect(find.text('المرتجعات بثقة'), findsOneWidget);
      expect(find.text('Returns with confidence'), findsNothing);
      expect(find.text('1 من 3 · نحو دقيقتين'), findsOneWidget);

      const untranslated =
          MySeries(id: 's', title: 'Only English', total: 1, done: 0);
      expect(untranslated.titleFor('ar'), 'Only English');
      expect(Fixtures.series.titleFor('ur'), 'Returns with confidence');
    });

    testWidgets('loads from the API', (tester) async {
      tallViewport(tester);
      final env = TestEnv(signedInAs: Fixtures.sara);
      await tester.pumpWidget(
        env.wrap(SeriesScreen(seriesId: Fixtures.seriesId, onPlay: () {})),
      );
      await tester.pumpAndSettle();
      expect(find.text('1 of 3 · about 2 minutes'), findsOneWidget);
      expect(find.byKey(const Key('series-start')), findsOneWidget);
    });
  });

  group('Today', () {
    testWidgets('has no Series section when there are none', (tester) async {
      tallViewport(tester);
      await tester.pumpWidget(today());
      expect(find.byKey(const Key('today-series')), findsNothing);
      expect(find.text('Series'), findsNothing);
    });

    testWidgets('lists series with their progress', (tester) async {
      tallViewport(tester);
      await tester.pumpWidget(today(series: [Fixtures.series]));
      expect(find.byKey(const Key('today-series')), findsOneWidget);
      expect(find.text('Series'), findsOneWidget);
      expect(find.text('Returns with confidence'), findsOneWidget);
      expect(find.text('1 of 3 · about 2 minutes'), findsOneWidget);
    });

    testWidgets('the screen asks the API, and hides the section without series',
        (tester) async {
      tallViewport(tester);
      final env = TestEnv(signedInAs: Fixtures.sara);
      await tester.pumpWidget(env.wrap(const TodayScreen()));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const Key('series-card-${Fixtures.seriesId}')),
        findsOneWidget,
      );

      final none = TestEnv(signedInAs: Fixtures.sara)..api.hasSeries = false;
      await tester.pumpWidget(
        ProviderScope(
          key: UniqueKey(),
          overrides: none.overrides,
          child: wrapApp(const TodayScreen()),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('today-plan')), findsOneWidget);
      expect(find.byKey(const Key('today-series')), findsNothing);
    });
  });

  group('series run', () {
    test('starts on the next unfinished reel and offers each one once',
        () async {
      final env = TestEnv(signedInAs: Fixtures.sara);
      final c = ProviderContainer(overrides: env.overrides);
      addTearDown(c.dispose);
      final provider = seriesPlayProvider(Fixtures.seriesId);
      final sub = c.listen(provider, (_, __) {});
      addTearDown(sub.close);
      final ctrl = c.read(provider.notifier);

      await ctrl.start();
      var s = c.read(provider);
      // The finished first reel is not played again.
      final first = s.cards.first as ReelStackCard;
      expect(first.reel.id, Fixtures.reelDecisionId);
      expect(first.item.practiceReason, 'series');
      expect(first.item.planItemId, isNull);
      expect(s.cards[1], isA<QuestionStackCard>());
      expect(s.cards.last, isA<LoadingStackCard>());

      // Keep asking for more: two unfinished reels, then the end. No loop.
      for (var i = 0; i < 6; i++) {
        await ctrl.loadNext();
      }
      s = c.read(provider);
      expect(
        [for (final r in s.cards.whereType<ReelStackCard>()) r.reel.id],
        [Fixtures.reelDecisionId, Fixtures.reel2Id],
      );
      expect(s.cards.last, isA<SeriesEndStackCard>());
      expect(s.cards.whereType<SeriesEndStackCard>().length, 1);
      expect(s.ended, isTrue);
      // Nothing follows the end card.
      expect(
        canGoForward(
          cards: s.cards,
          index: s.cards.length - 1,
          answers: const {},
        ),
        isFalse,
      );
    });

    test('the queue follows the API\'s next reel', () {
      expect(
        SeriesPlayController.queueFor(Fixtures.series),
        [Fixtures.reelDecisionId, Fixtures.reel2Id],
      );
      expect(
        SeriesPlayController.queueFor(seriesWith(done: allReels)),
        isEmpty,
      );
      // List and next disagree: next still leads, nothing is offered twice.
      const odd = MySeries(
        id: 's',
        title: 't',
        total: 2,
        done: 1,
        nextReelId: 'x',
        reels: [
          SeriesReel(reelId: 'a', position: 1, title: 'a', done: true),
          SeriesReel(reelId: 'b', position: 2, title: 'b', done: false),
        ],
      );
      expect(SeriesPlayController.queueFor(odd), ['x', 'b']);
    });

    Future<void> swipeUp(WidgetTester tester) async {
      await tester.drag(
        find.byKey(const Key('swipe-stack')),
        const Offset(0, -900),
      );
      await tester.pumpAndSettle();
    }

    Finder onCard(String key, Key child) => find.descendant(
          of: find.byKey(Key('stack-card-$key')),
          matching: find.byKey(child),
        );

    Future<void> playThrough(WidgetTester tester, TestEnv env) async {
      tallViewport(tester, height: 1600);
      await tester.pumpWidget(
        env.wrap(
          SeriesPlayScreen(
            seriesId: Fixtures.seriesId,
            mediaBuilder: placeholderReelMedia,
            onExit: () {},
          ),
        ),
      );
      await tester.pumpAndSettle();
      // The decision reel, labelled as the next in the series.
      expect(find.text('Next in your series'), findsOneWidget);
      expect(find.byKey(const Key('reel-decision-chip')), findsOneWidget);
      await swipeUp(tester);
      await tester.tap(
        onCard('question:${Fixtures.reelDecisionId}', const Key('option-B')),
      );
      await tester.pumpAndSettle();
      expect(find.text('What happens next'), findsOneWidget);
      // On to the next unfinished reel of the series, then its question.
      await swipeUp(tester);
      expect(find.text(Fixtures.reel2.title), findsOneWidget);
      await swipeUp(tester);
      await tester.tap(
        onCard('question:${Fixtures.reel2Id}', const Key('option-B')),
      );
      await tester.pumpAndSettle();
      await swipeUp(tester);
    }

    testWidgets(
        'plays the unfinished reels in order and ends on "Series complete"',
        (tester) async {
      final env = TestEnv(signedInAs: Fixtures.sara);
      await playThrough(tester, env);

      expect(find.byKey(const Key('series-end-complete')), findsOneWidget);
      expect(find.text('Series complete'), findsOneWidget);
      expect(find.text('3 of 3'), findsOneWidget);
      expect(env.api.seriesDone, allReels);
      expect(
        env.api.answerEvents.map((e) => e.questionId),
        [Fixtures.question4Id, Fixtures.question2Id],
      );
      expect(env.api.answerEvents.every((e) => e.planItemId == null), isTrue);

      // It ends there: another swipe goes nowhere, and no reel starts again.
      await swipeUp(tester);
      await swipeUp(tester);
      expect(find.byKey(const Key('series-end-complete')), findsOneWidget);
      final s = containerOf(tester).read(seriesPlayProvider(Fixtures.seriesId));
      expect(s.cards.last, isA<SeriesEndStackCard>());
      expect(s.cards.whereType<ReelStackCard>().length, 2);
    });

    testWidgets(
        'does not claim the series is complete when the API says it is not',
        (tester) async {
      final env = TestEnv(signedInAs: Fixtures.sara)
        ..api.seriesCountsAnswers = false;
      await playThrough(tester, env);

      expect(find.byKey(const Key('series-end-paused')), findsOneWidget);
      expect(find.text('Series complete'), findsNothing);
      expect(
        find.text('1 of 3 finished. Come back any time for the rest.'),
        findsOneWidget,
      );
      await swipeUp(tester);
      expect(find.byKey(const Key('series-end-paused')), findsOneWidget);
    });

    testWidgets('a finished series opens straight on the end card',
        (tester) async {
      final env = TestEnv(signedInAs: Fixtures.sara);
      env.api.seriesDone.addAll(allReels);
      var exits = 0;
      await tester.pumpWidget(
        env.wrap(
          SeriesPlayScreen(
            seriesId: Fixtures.seriesId,
            mediaBuilder: placeholderReelMedia,
            onExit: () => exits++,
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Series complete'), findsOneWidget);
      await tester.tap(find.byKey(const Key('series-back')));
      expect(exits, 1);
    });
  });

  group('contract', () {
    test('a series parses, in order, and tolerates missing fields', () {
      final s = MySeries.fromJson({
        'id': 's1',
        'title': 'Returns',
        'title_ar': null,
        'total': 2,
        'done': 1,
        'minutes': 3,
        'next_reel_id': 'b',
        'reels': [
          {
            'reel_id': 'b',
            'position': 2,
            'title': 'B',
            'format': 'decision',
            'duration_ms': 30000,
            'done': false,
          },
          {'reel_id': 'a', 'position': 1, 'title': 'A', 'done': true},
        ],
      });
      expect(s.reels.map((r) => r.reelId), ['a', 'b']);
      expect(s.reels.first.format, ReelFormat.lesson);
      expect(s.reels.last.format, ReelFormat.decision);
      expect(s.isComplete, isFalse);
      expect(s.fraction, 0.5);
      expect(s.titleFor('ar'), 'Returns');

      final listItem = MySeries.fromJson({'id': 's2', 'title': 'Done'});
      expect(listItem.reels, isEmpty);
      expect(listItem.isComplete, isTrue);
      expect(listItem.fraction, 0);
    });

    testWidgets('"series" has its own reason line; an unknown reason is safe',
        (tester) async {
      late AppLocalizations l;
      await tester.pumpWidget(
        wrapApp(
          Builder(
            builder: (context) {
              l = AppLocalizations.of(context);
              return const SizedBox();
            },
          ),
        ),
      );
      Json item(String reason) => {
            'id': 'i',
            'position': 1,
            'kind': 'reel',
            'reason': reason,
            'reason_detail': 'AML',
          };
      final series = NextItem.fromJson(item('series'));
      expect(series.reason, 'series');
      expect(reasonLine(l, series.reason, 'AML'), 'Next in your series');
      expect(series.toPlanItem().practiceReason, 'series');

      final unknown = NextItem.fromJson(item('something_new_next_year'));
      expect(unknown.reason, 'something_new_next_year');
      expect(reasonLine(l, unknown.reason, 'AML'), 'From AML');
      expect(unknown.toPlanItem().reason, PlanItemReason.isNew);
      // Not even a string: still no crash.
      final broken = NextItem.fromJson({'id': 'i', 'reason': 7});
      expect(reasonLine(l, broken.reason, 'AML'), 'From AML');
    });
  });
}
