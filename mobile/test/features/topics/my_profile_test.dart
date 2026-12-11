import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/l10n/gen/app_localizations.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/features/player/presentation/reel_card_view.dart';
import 'package:reelearn_mobile/features/topics/presentation/my_profile_screen.dart';

import '../../helpers.dart';

void main() {
  testWidgets('the profile says who can see it and what it rests on',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara);
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(find.text('Only you can see this profile.'), findsOneWidget);
    expect(
      find.text('Based on 64 signals from the last 90 days.'),
      findsOneWidget,
    );
    expect(find.text('Customer service'), findsWidgets);
    expect(
      find.text('You finish short reels most often: under 20 seconds.'),
      findsOneWidget,
    );
    expect(
      find.text('You usually learn in the morning, around 08:00.'),
      findsOneWidget,
    );
    expect(find.text('You finish most reels you start.'), findsOneWidget);
    expect(find.byKey(const Key('profile-manage')), findsOneWidget);
  });

  testWidgets('when the company can see it, the person is told so',
      (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara);
    env.api.profilesVisibleToCompany = true;
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(
      find.textContaining("Your company's admins can see this profile."),
      findsOneWidget,
    );
    expect(find.textContaining('They never see your answers.'), findsOneWidget);
  });

  testWidgets('personalisation off means no profile', (tester) async {
    tallViewport(tester);
    final env = TestEnv(signedInAs: Fixtures.sara);
    await env.api.setPersonalization(enabled: false);
    await tester.pumpWidget(env.wrap(const MyProfileScreen()));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('profile-opted-out')), findsOneWidget);
    expect(find.text('Customer service'), findsNothing);
  });

  test('a profile parses from the API and knows when it is too early', () {
    final p = LearnerProfile.fromJson({
      'visible_to_company': true,
      'personalized': true,
      'evidence': {'signals': 4, 'confidence': 'none', 'window_days': 90},
      'engagement': {'level': 'new'},
      'interests': <dynamic>[],
      'traits': <dynamic>['finisher', 7],
      'mastery': <dynamic>[
        {'topic_id': 't', 'name': 'AML', 'level': 'building'},
      ],
      'length': {'preferred': null, 'buckets': <dynamic>[]},
      'style': {'preferred': 'ai_avatar', 'buckets': <dynamic>[]},
      'rhythm': {'daypart': 'evening', 'best_hour': 19},
    });
    expect(p.visibleToCompany, isTrue);
    expect(p.hasEvidence, isFalse);
    expect(p.traits, ['finisher']);
    expect(p.mastery.single.level, 'building');
    expect(p.daypart, 'evening');
    expect(p.bestHour, 19);
    expect(p.preferredStyle, 'ai_avatar');
    final item = NextItem.fromJson({
      'id': 'i',
      'position': 3,
      'kind': 'reel',
      'reason': 'similar',
      'ask_useful': true,
    });
    expect(item.askUseful, isTrue);
  });

  testWidgets('the new reasons have their own lines', (tester) async {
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
    expect(
      reasonLine(l, 'similar', 'AML'),
      'People who finished what you finished liked this',
    );
    expect(
      reasonLine(l, 'trending', 'AML'),
      'Colleagues are learning this today',
    );
  });
}
