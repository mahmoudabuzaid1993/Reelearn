import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/features/topics/presentation/my_profile_screen.dart';

import '../../helpers.dart';

Widget section(DecisionStyle? style, {bool visible = false, Locale? locale}) =>
    wrapApp(
      Scaffold(
        body: SingleChildScrollView(
          padding: const EdgeInsets.all(20),
          child: DecisionStyleSection(style: style, visibleToCompany: visible),
        ),
      ),
      locale: locale ?? const Locale('en'),
    );

double markerX(WidgetTester tester, String axis) {
  final marker = find.byKey(Key('decision-marker-$axis'));
  final direction = Directionality.of(tester.element(marker));
  return tester.widget<Align>(marker).alignment.resolve(direction).x;
}

void main() {
  testWidgets(
      'the profile shows how the person tends to decide, and that only they see it',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara);
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();

    expect(find.text('How you tend to decide'), findsOneWidget);
    expect(find.text('Based on 14 decisions'), findsOneWidget);
    expect(find.text('Your strongest lean: By the book'), findsOneWidget);
    // One two-pole line per axis, each with a marker.
    for (final a in ['rules', 'risk', 'pace', 'autonomy', 'voice', 'focus']) {
      expect(find.byKey(Key('decision-axis-$a')), findsOneWidget);
      expect(find.byKey(Key('decision-marker-$a')), findsOneWidget);
    }
    for (final pole in [
      'By the book',
      'Flexible',
      'Cautious',
      'Bold',
      'Thorough',
      'Fast',
      'Asks others',
      'Independent',
      'Diplomatic',
      'Direct',
      'Company first',
      'Customer first',
    ]) {
      expect(find.text(pole), findsOneWidget);
    }
    expect(find.text('Only you can see this'), findsOneWidget);
    expect(find.text("Your company's admins can see this"), findsNothing);
    expect(
      find.text(
        'This describes the choices you make in training scenarios. It is not a rating.',
      ),
      findsOneWidget,
    );
    expect(find.byKey(const Key('decision-style-empty')), findsNothing);
  });

  testWidgets('when admins can see the decision style, the person is told',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara)
      ..api.decisionStylesVisibleToCompany = true;
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(find.text("Your company's admins can see this"), findsOneWidget);
    expect(find.text('Only you can see this'), findsNothing);
    // The profile's own visibility is a separate switch and still says private.
    expect(find.text('Only you can see this profile.'), findsOneWidget);
  });

  testWidgets('too few decisions: an invitation, no bars, still honest',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara)
      ..api.decisionStyleReady = false;
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(find.text('How you tend to decide'), findsOneWidget);
    expect(
      find.text('Make a few more choices in decision reels to see this'),
      findsOneWidget,
    );
    expect(find.byKey(const Key('decision-axis-rules')), findsNothing);
    expect(find.byKey(const Key('decision-style-count')), findsNothing);
    expect(find.text('Only you can see this'), findsOneWidget);
    expect(find.byKey(const Key('decision-style-note')), findsOneWidget);
  });

  testWidgets('personalisation off: no decision style section at all',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara);
    await env.api.setPersonalization(enabled: false);
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('profile-opted-out')), findsOneWidget);
    expect(find.byKey(const Key('decision-style')), findsNothing);
  });

  testWidgets('the marker sits where the choices are, mirrored in Arabic',
      (tester) async {
    await tester.pumpWidget(section(Fixtures.decisionStyle));
    // rules: 22 of 100 towards "by the book" (the start edge).
    expect(markerX(tester, 'rules'), closeTo(-0.56, 0.001));
    expect(markerX(tester, 'pace'), closeTo(0, 0.001));
    expect(markerX(tester, 'focus'), closeTo(0.42, 0.001));

    await tester.pumpWidget(
      section(Fixtures.decisionStyle, locale: const Locale('ar')),
    );
    await tester.pumpAndSettle();
    expect(markerX(tester, 'rules'), closeTo(0.56, 0.001));
    expect(find.text('ملتزم بالقواعد'), findsOneWidget);
    expect(find.text('أنت وحدك ترى هذا'), findsOneWidget);
  });

  test('the decision style parses, and is absent on an older API', () {
    Json profile([Json extra = const {}]) => {
          'visible_to_company': false,
          'personalized': true,
          'evidence': {'signals': 40, 'confidence': 'medium'},
          ...extra,
        };
    final old = LearnerProfile.fromJson(profile());
    expect(old.decisionStyle, isNull);
    expect(old.decisionStyleVisibleToCompany, isFalse);

    final p = LearnerProfile.fromJson(
      profile({
        'decision_style_visible_to_company': true,
        'decision_style': {
          'decisions': 9,
          'style': null,
          'axes': [
            {
              'axis': 'risk',
              'low': 'cautious',
              'high': 'bold',
              'position': 130,
              'lean': 'high',
              'choices': 4,
            },
            {'axis': 'pace', 'low': 'thorough', 'high': 'fast'},
            {'axis': 'broken'},
            'noise',
          ],
        },
      }),
    );
    expect(p.decisionStyleVisibleToCompany, isTrue);
    final style = p.decisionStyle!;
    expect(style.decisions, 9);
    expect(style.style, isNull);
    expect(style.axes.map((a) => a.axis), ['risk', 'pace']);
    expect(style.axes.first.position, 100);
    expect(style.axes.last.position, 50);
    expect(style.axes.last.lean, 'balanced');

    expect(
      LearnerProfile.fromJson(profile({'decision_style': null})).decisionStyle,
      isNull,
    );
  });
}
