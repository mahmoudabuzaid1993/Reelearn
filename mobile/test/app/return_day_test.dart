import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/format.dart';
import 'package:reelearn_mobile/app/l10n/gen/app_localizations.dart';

/// Renders [returnDayLine] for [iso] in [locale] as if today were [now].
Future<String> line(
  WidgetTester tester,
  String locale,
  String iso,
  DateTime now,
) async {
  late String out;
  await tester.pumpWidget(
    MaterialApp(
      locale: Locale(locale),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Builder(
        builder: (context) {
          out = returnDayLine(
            context,
            AppLocalizations.of(context),
            iso,
            now: now,
          );
          return const SizedBox();
        },
      ),
    ),
  );
  await tester.pumpAndSettle();
  return out;
}

void main() {
  // A Saturday, late in the evening: days are counted on the calendar, not
  // in 24-hour blocks.
  final now = DateTime(2026, 12, 26, 23, 30);

  testWidgets('says tomorrow, then the weekday, then the date', (tester) async {
    expect(await line(tester, 'en', '2026-12-27', now), 'Comes back tomorrow');
    expect(
      await line(tester, 'en', '2026-12-29', now),
      'Comes back on Tuesday',
    );
    expect(
      await line(tester, 'en', '2027-01-01', now),
      'Comes back on Friday',
    );
    expect(
      await line(tester, 'en', '2027-01-09', now),
      'Comes back on Jan 9, 2027',
    );
  });

  testWidgets('speaks Arabic and Urdu', (tester) async {
    expect(await line(tester, 'ar', '2026-12-27', now), 'يعود غدًا');
    expect(await line(tester, 'ar', '2026-12-29', now), 'يعود يوم الثلاثاء');
    expect(await line(tester, 'ur', '2026-12-27', now), 'کل واپس آئے گا');
  });

  testWidgets('falls back to the date for today, the past and bad input',
      (tester) async {
    expect(
      await line(tester, 'en', '2026-12-26', now),
      'Comes back on Dec 26, 2026',
    );
    expect(await line(tester, 'en', 'soon', now), 'Comes back on soon');
    expect(await line(tester, 'en', '', now), '');
  });
}
