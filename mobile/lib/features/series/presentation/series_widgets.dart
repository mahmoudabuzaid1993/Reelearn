import 'package:flutter/material.dart';

import '../../../app/l10n/gen/app_localizations.dart';
import '../../../app/theme.dart';
import '../../../core/api/models/models.dart';

/// "3 of 7 · about 4 minutes".
String seriesProgressLine(AppLocalizations l, MySeries s) => [
      l.seriesProgress(s.done, s.total),
      if (s.minutes > 0) l.seriesMinutes(s.minutes),
    ].join(' · ');

/// The title in the app's language: the Arabic one in an Arabic app when the
/// company wrote one.
String seriesTitle(BuildContext context, MySeries s) =>
    s.titleFor(Localizations.localeOf(context).languageCode);

/// A thin progress bar; mint once the series is complete.
class SeriesProgressBar extends StatelessWidget {
  const SeriesProgressBar({required this.series, super.key});

  final MySeries series;

  @override
  Widget build(BuildContext context) => ClipRRect(
        borderRadius: BorderRadius.circular(4),
        child: LinearProgressIndicator(
          value: series.fraction,
          minHeight: 6,
          color: series.isComplete ? Brand.mint : Brand.ink,
          backgroundColor: Brand.border,
        ),
      );
}

/// A small label for a decision reel in a list.
class DecisionLabel extends StatelessWidget {
  const DecisionLabel({super.key});

  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        decoration: BoxDecoration(
          color: Brand.paper,
          border: Border.all(color: Brand.border),
          borderRadius: BorderRadius.circular(999),
        ),
        child: Text(
          AppLocalizations.of(context).decisionChip,
          style: Theme.of(context)
              .textTheme
              .labelSmall
              ?.copyWith(color: Brand.slate),
        ),
      );
}

/// The "Series" block on Today: one card per series with its progress.
/// Renders nothing when there are no series.
class SeriesSection extends StatelessWidget {
  const SeriesSection({required this.series, required this.onOpen, super.key});

  final List<MySeries> series;
  final void Function(MySeries series) onOpen;

  @override
  Widget build(BuildContext context) {
    if (series.isEmpty) return const SizedBox.shrink();
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    return Padding(
      key: const Key('today-series'),
      padding: const EdgeInsets.fromLTRB(20, 24, 20, 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            l.seriesTitle,
            style: text.titleMedium?.copyWith(fontWeight: FontWeight.w600),
          ),
          const SizedBox(height: 8),
          for (final s in series)
            Padding(
              padding: const EdgeInsets.only(bottom: 10),
              child: Card(
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  key: Key('series-card-${s.id}'),
                  onTap: () => onOpen(s),
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                seriesTitle(context, s),
                                style: text.titleMedium,
                              ),
                            ),
                            Icon(
                              s.isComplete
                                  ? Icons.check_circle
                                  : Icons.chevron_right,
                              color: s.isComplete ? Brand.mint : Brand.slate,
                            ),
                          ],
                        ),
                        const SizedBox(height: 10),
                        SeriesProgressBar(series: s),
                        const SizedBox(height: 8),
                        Text(
                          s.isComplete
                              ? l.seriesComplete
                              : seriesProgressLine(l, s),
                          style: text.bodySmall?.copyWith(color: Brand.slate),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
