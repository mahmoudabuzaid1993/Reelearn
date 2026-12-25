import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/l10n/gen/app_localizations.dart';
import 'package:reelearn_mobile/app/locale.dart';
import 'package:reelearn_mobile/core/config.dart';

import '../helpers.dart';

void main() {
  test('RTL resolution: ar and ur mirror, en does not, bn falls back to en',
      () {
    expect(textDirectionFor(const Locale('ar')), TextDirection.rtl);
    expect(textDirectionFor(const Locale('ur')), TextDirection.rtl);
    expect(textDirectionFor(const Locale('en')), TextDirection.ltr);
    expect(resolveUiLocale('ar'), const Locale('ar'));
    expect(resolveUiLocale('ur'), const Locale('ur'));
    expect(resolveUiLocale('bn'), const Locale('en'));
    expect(resolveUiLocale(null), const Locale('en'));
    expect(
      resolveDeviceLocale(const Locale('ar', 'SA'), supportedUiLocales),
      const Locale('ar'),
    );
    expect(
      resolveDeviceLocale(const Locale('fr'), supportedUiLocales),
      const Locale('en'),
    );
  });

  test('every supported locale has the toast and no banned words', () async {
    for (final locale in supportedUiLocales) {
      final l = await AppLocalizations.delegate.load(locale);
      expect(l.answerFirstToast, isNotEmpty);
      expect(l.startMinute, isNotEmpty);
      for (final banned in ['scroll', 'feed', 'binge', 'addictive']) {
        expect(l.startMinute.toLowerCase(), isNot(contains(banned)));
        expect(l.swipeHint.toLowerCase(), isNot(contains(banned)));
        expect(l.todayTitle.toLowerCase(), isNot(contains(banned)));
      }
    }
    final ar = await AppLocalizations.delegate.load(const Locale('ar'));
    expect(ar.answerFirstToast, 'أجب أولًا، ثم اسحب للأعلى');
    expect(ar.newReelsCount(2), 'مقطعان جديدان');
  });

  test('decisions, series and decision style exist in all three languages',
      () async {
    final en = await AppLocalizations.delegate.load(const Locale('en'));
    List<String> strings(AppLocalizations l) => [
          l.decisionChip,
          l.swipeHintDecision,
          l.whatHappensNext,
          l.gradeBest,
          l.gradeAcceptable,
          l.gradePoor,
          l.yourChoiceTag,
          l.strongestChoiceTag,
          l.whatPolicySays,
          l.seeItDoneWell,
          l.backToYourChoice,
          l.nextReelButton,
          l.colleaguesChoseTitle,
          l.colleaguesChoseThis(62),
          l.seriesTitle,
          l.seriesProgress(3, 7),
          l.seriesMinutes(4),
          l.seriesStart,
          l.seriesContinue,
          l.seriesReelsTitle,
          l.seriesComplete,
          l.seriesCompleteBody,
          l.seriesPausedTitle,
          l.seriesPausedBody(3, 7),
          l.seriesBack,
          l.reasonSeries,
          l.decisionStyleTitle,
          l.decisionStyleBasedOn(14),
          l.decisionStyleEmpty,
          l.decisionStyleVisible,
          l.decisionStyleHidden,
          l.decisionStyleNote,
          l.decisionStyleLean(l.decideCautious),
          l.decideByTheBook,
          l.decideFlexible,
          l.decideCautious,
          l.decideBold,
          l.decideThorough,
          l.decideFast,
          l.decideConsults,
          l.decideIndependent,
          l.decideDiplomatic,
          l.decideDirect,
          l.decideCompanyFirst,
          l.decideCustomerFirst,
        ];
    final english = strings(en);
    for (final s in english) {
      for (final banned in ['scroll', 'feed', 'binge', 'addictive']) {
        expect(s.toLowerCase(), isNot(contains(banned)), reason: s);
      }
    }
    for (final code in ['ar', 'ur']) {
      final translated =
          strings(await AppLocalizations.delegate.load(Locale(code)));
      for (final (i, s) in translated.indexed) {
        expect(s, isNotEmpty);
        // Translated, not the English text falling through.
        expect(s, isNot(english[i]), reason: '$code: ${english[i]}');
      }
    }
    expect(en.colleaguesChoseThis(62), '62% of colleagues chose this');
    expect(en.seriesProgress(3, 7), '3 of 7');
    expect(en.reasonSeries, 'Next in your series');
    final ar = await AppLocalizations.delegate.load(const Locale('ar'));
    expect(ar.seriesProgress(3, 7), '3 من 7');
    expect(ar.decisionStyleBasedOn(2), 'بناءً على قرارين');
  });

  testWidgets('an Arabic app renders right-to-left', (tester) async {
    late BuildContext captured;
    await tester.pumpWidget(
      wrapApp(
        Builder(
          builder: (context) {
            captured = context;
            return Text(AppLocalizations.of(context).todayTitle);
          },
        ),
        locale: const Locale('ar'),
      ),
    );
    expect(Directionality.of(captured), TextDirection.rtl);
    expect(find.text('اليوم'), findsOneWidget);
  });

  test('Android emulator base URL rewrites localhost to 10.0.2.2', () {
    expect(
      AppConfig.resolveBaseUrl(
        'http://localhost:8080/v1',
        TargetPlatform.android,
      ),
      'http://10.0.2.2:8080/v1',
    );
    expect(
      AppConfig.resolveBaseUrl('http://localhost:8080/v1', TargetPlatform.iOS),
      'http://localhost:8080/v1',
    );
  });
}
