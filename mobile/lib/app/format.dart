import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart';

import 'l10n/gen/app_localizations.dart';

/// `2026-11-02` -> `2 Nov 2026` in the current locale. Unparseable input is
/// returned as is so the UI never hides a server value.
String formatIsoDate(BuildContext context, String? iso) {
  if (iso == null || iso.isEmpty) return '';
  final d = DateTime.tryParse(iso);
  if (d == null) return iso;
  final locale = Localizations.localeOf(context).toLanguageTag();
  return DateFormat.yMMMd(locale).format(d);
}

/// When a question returns, in the words a colleague would use: "tomorrow",
/// then the weekday for the rest of the week, then the date. [now] is for
/// tests; days are counted on the phone's own calendar.
String returnDayLine(
  BuildContext context,
  AppLocalizations l,
  String? iso, {
  DateTime? now,
}) {
  if (iso == null || iso.isEmpty) return '';
  final d = DateTime.tryParse(iso);
  if (d == null) return l.comesBackOn(iso);
  final n = now ?? DateTime.now();
  final days = DateTime.utc(d.year, d.month, d.day)
      .difference(DateTime.utc(n.year, n.month, n.day))
      .inDays;
  if (days == 1) return l.comesBackTomorrow;
  if (days >= 2 && days <= 6) {
    final locale = Localizations.localeOf(context).toLanguageTag();
    return l.comesBackOnDay(DateFormat.EEEE(locale).format(d));
  }
  return l.comesBackOn(formatIsoDate(context, iso));
}

String formatSeconds(int ms) => '${(ms / 1000).round()} s';
