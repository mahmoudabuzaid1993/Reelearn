import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/l10n/gen/app_localizations.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/features/progress/presentation/progress_screen.dart';

Future<void> _pump(
  WidgetTester tester, {
  required bool reviewed,
  String? next,
  String lang = 'en',
}) =>
    tester.pumpWidget(
      MaterialApp(
        locale: Locale(lang),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: ProgressBody(
            progress: Progress.fromJson({
              'remembered_pct': 0,
              'reviewed': reviewed,
              'series': <Object>[],
              'by_topic': [
                {
                  'topic_id': 't',
                  'name': 'Safety',
                  'recall_pct': 0,
                  'reviewed': reviewed,
                  'next_review_on': next,
                },
              ],
              'milestones': <Object>[],
              'stats': <String, Object>{},
            }),
          ),
        ),
      ),
    );

void main() {
  testWidgets('before any review there is no 0%', (tester) async {
    await _pump(tester, reviewed: false, next: '2026-12-24');
    expect(find.text('Your first review is coming soon'), findsOneWidget);
    expect(find.text('Not reviewed yet'), findsOneWidget);
    expect(find.textContaining('Next review on'), findsNWidgets(2));
    expect(find.textContaining('0%'), findsNothing);
  });

  testWidgets('without a date it says why', (tester) async {
    await _pump(tester, reviewed: false);
    expect(find.textContaining('to see what stuck'), findsOneWidget);
  });

  testWidgets('a review that went wrong still shows 0%', (tester) async {
    await _pump(tester, reviewed: true);
    expect(find.text('You remember 0%'), findsOneWidget);
  });

  testWidgets('Arabic', (tester) async {
    await _pump(tester, reviewed: false, lang: 'ar');
    expect(find.text('مراجعتك الأولى قريبًا'), findsOneWidget);
  });
}
