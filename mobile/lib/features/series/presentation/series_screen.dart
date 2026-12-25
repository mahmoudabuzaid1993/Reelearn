import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../app/l10n/gen/app_localizations.dart';
import '../../../app/router.dart';
import '../../../app/theme.dart';
import '../../../app/widgets.dart';
import '../../../core/api/models/models.dart';
import '../data/series_repository.dart';
import 'series_widgets.dart';

/// One series: how far the person is, its reels in order, and one button that
/// starts or continues it. A finished series says so and offers nothing more.
class SeriesScreen extends ConsumerWidget {
  const SeriesScreen({required this.seriesId, this.onPlay, super.key});

  final String seriesId;

  /// Opens the player; tests pass their own.
  final VoidCallback? onPlay;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final l = AppLocalizations.of(context);
    final series = ref.watch(seriesDetailProvider(seriesId));
    return Scaffold(
      appBar: AppBar(
        title: Text(l.seriesTitle),
      ),
      body: series.when(
        loading: () => const SkeletonList(rows: 3),
        error: (e, _) => ErrorLine(
          error: e,
          onRetry: () => ref.invalidate(seriesDetailProvider(seriesId)),
        ),
        data: (s) => SeriesBody(
          series: s,
          onPlay: onPlay ?? () => context.push(Routes.seriesPlay(seriesId)),
        ),
      ),
    );
  }
}

/// Pure body so tests can render every state without providers.
class SeriesBody extends StatelessWidget {
  const SeriesBody({required this.series, required this.onPlay, super.key});

  final MySeries series;
  final VoidCallback onPlay;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final s = series;
    final description = s.description;
    return ListView(
      padding: const EdgeInsets.fromLTRB(20, 8, 20, 24),
      children: [
        Text(
          seriesTitle(context, s),
          style: text.headlineSmall?.copyWith(fontWeight: FontWeight.w600),
        ),
        if (description != null && description.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text(
            description,
            style: text.bodyLarge?.copyWith(color: Brand.slate),
          ),
        ],
        const SizedBox(height: 20),
        SeriesProgressBar(key: const Key('series-progress'), series: s),
        const SizedBox(height: 8),
        Text(
          seriesProgressLine(l, s),
          key: const Key('series-progress-line'),
          style: text.bodyMedium?.copyWith(color: Brand.slate),
        ),
        const SizedBox(height: 20),
        if (s.isComplete)
          Container(
            key: const Key('series-complete'),
            padding: const EdgeInsets.all(16),
            decoration: BoxDecoration(
              color: Brand.white,
              borderRadius: BorderRadius.circular(Brand.radius),
              border: Border.all(color: Brand.mint),
            ),
            child: Row(
              children: [
                const Icon(Icons.check_circle, color: Brand.mint),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        l.seriesComplete,
                        style: text.titleMedium
                            ?.copyWith(fontWeight: FontWeight.w600),
                      ),
                      const SizedBox(height: 2),
                      Text(l.seriesCompleteBody, style: text.bodyMedium),
                    ],
                  ),
                ),
              ],
            ),
          )
        else
          FilledButton.icon(
            key: const Key('series-start'),
            onPressed: onPlay,
            icon: const Icon(Icons.play_arrow_rounded),
            label: Text(s.started ? l.seriesContinue : l.seriesStart),
          ),
        if (s.reels.isNotEmpty) ...[
          const SizedBox(height: 24),
          Text(
            l.seriesReelsTitle,
            style: text.titleMedium?.copyWith(fontWeight: FontWeight.w600),
          ),
          const SizedBox(height: 4),
          for (final (i, r) in s.reels.indexed)
            _ReelRow(
              key: Key('series-reel-${r.reelId}'),
              number: i + 1,
              reel: r,
              isNext: r.reelId == s.nextReelId,
            ),
        ],
      ],
    );
  }
}

class _ReelRow extends StatelessWidget {
  const _ReelRow({
    required this.number,
    required this.reel,
    required this.isNext,
    super.key,
  });

  final int number;
  final SeriesReel reel;
  final bool isNext;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SizedBox(
            width: 28,
            height: 28,
            child: reel.done
                ? const Icon(
                    Icons.check_circle,
                    key: Key('series-reel-done'),
                    color: Brand.mint,
                    size: 26,
                  )
                : Container(
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      border: Border.all(
                        color: isNext ? Brand.ink : Brand.border,
                        width: 1.5,
                      ),
                    ),
                    child: Text(
                      '$number',
                      style: text.labelMedium?.copyWith(
                        color: isNext ? Brand.ink : Brand.slate,
                      ),
                    ),
                  ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  reel.title,
                  style: text.bodyLarge?.copyWith(
                    fontWeight: isNext ? FontWeight.w600 : null,
                  ),
                ),
                const SizedBox(height: 4),
                Wrap(
                  spacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    if (reel.durationMs > 0)
                      Text(
                        AppLocalizations.of(context)
                            .durationSeconds((reel.durationMs / 1000).round()),
                        style: text.bodySmall?.copyWith(color: Brand.slate),
                      ),
                    if (reel.format == ReelFormat.decision)
                      const DecisionLabel(),
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
