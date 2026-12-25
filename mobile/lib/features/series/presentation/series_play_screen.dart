import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../app/l10n/gen/app_localizations.dart';
import '../../../app/router.dart';
import '../../../app/theme.dart';
import '../../../app/widgets.dart';
import '../../../core/api/models/models.dart';
import '../../../core/auth/session.dart';
import '../../../core/providers.dart';
import '../../player/data/telemetry.dart';
import '../../player/domain/stack_model.dart';
import '../../player/presentation/reel_card_view.dart';
import '../../player/presentation/swipe_stack.dart';
import '../../player/presentation/video_reel_media.dart';
import '../../practice/presentation/share_sheet.dart';
import '../application/series_play_controller.dart';
import '../data/series_repository.dart';
import 'series_widgets.dart';

/// A series in the player: the next unfinished reel, its question, then the
/// one after, until the series has nothing more. It ends on a card that says
/// where the person stands; it never starts over by itself.
class SeriesPlayScreen extends ConsumerStatefulWidget {
  const SeriesPlayScreen({
    required this.seriesId,
    this.mediaBuilder,
    this.onExit,
    super.key,
  });

  final String seriesId;

  /// Tests pass the placeholder; the app plays video.
  final ReelMediaBuilder? mediaBuilder;

  /// Leaves the player; tests pass their own.
  final VoidCallback? onExit;

  @override
  ConsumerState<SeriesPlayScreen> createState() => _SeriesPlayScreenState();
}

class _SeriesPlayScreenState extends ConsumerState<SeriesPlayScreen> {
  @override
  void initState() {
    super.initState();
    Future.microtask(
      () => ref.read(seriesPlayProvider(widget.seriesId).notifier).start(),
    );
  }

  void _leave() {
    // Today and the series screen show the progress made here.
    ref
      ..invalidate(seriesListProvider)
      ..invalidate(seriesDetailProvider(widget.seriesId));
    final onExit = widget.onExit;
    if (onExit != null) {
      onExit();
    } else if (context.canPop()) {
      context.pop();
    } else {
      context.go(Routes.seriesDetail(widget.seriesId));
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = seriesPlayProvider(widget.seriesId);
    final state = ref.watch(provider);
    final controller = ref.read(provider.notifier);
    final telemetry = ref.read(telemetryProvider);
    final me = ref.watch(meProvider);

    if (state.error != null && state.units == 0 && !state.ended) {
      return Scaffold(
        backgroundColor: Brand.night,
        body: SafeArea(
          child: Center(
            child: ErrorLine(
              onDark: true,
              error: state.error!,
              onRetry: controller.loadNext,
            ),
          ),
        ),
      );
    }

    return Scaffold(
      backgroundColor: Brand.night,
      body: SwipeStack(
        key: const Key('series-stack'),
        cards: state.cards,
        captionsDefault: me?.captionsOn ?? true,
        mediaBuilder: widget.mediaBuilder ?? videoReelMedia,
        onIndexChanged: controller.onIndex,
        onArrive: (card, _) {
          if (card is ReelStackCard) {
            telemetry.recordWatch(
              reelId: card.reel.id,
              watchedMs: 0,
              completed: false,
            );
          }
        },
        onWatched: (card, ms) => telemetry.recordWatch(
          reelId: card.reel.id,
          watchedMs: ms,
          completed: true,
        ),
        onPick: (card, key) => controller.track(
          telemetry.answer(questionId: card.question.id, chosenKey: key),
        ),
        onToggleSave: (card) async {
          final api = ref.read(apiProvider);
          final was = card.reel.saved;
          try {
            if (was) {
              await api.unsaveReel(card.reel.id);
            } else {
              await api.saveReel(card.reel.id);
            }
            return !was;
          } on Object {
            return was;
          }
        },
        onShare: (card) => showShareSheet(context, ref, card.reel),
        extraCardBuilder: (card) => switch (card) {
          SeriesEndStackCard() => _SeriesEndCard(
              series: state.end,
              loading: state.endLoading,
              error: state.error,
              onRetry: controller.refreshEnd,
              onBack: _leave,
            ),
          _ => _SeriesLoadingCard(
              error: state.error,
              onRetry: controller.loadNext,
            ),
        },
        onClose: _leave,
        onBackToWork: _leave,
        onOpenSaved: _leave,
      ),
    );
  }
}

class _Panel extends StatelessWidget {
  const _Panel({required this.children, super.key});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => ColoredBox(
        color: Brand.paper,
        child: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(24, 72, 24, 32),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: children,
            ),
          ),
        ),
      );
}

class _SeriesLoadingCard extends StatelessWidget {
  const _SeriesLoadingCard({required this.onRetry, this.error});

  final Object? error;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) => _Panel(
        key: const Key('series-loading'),
        children: [
          const Spacer(),
          Center(
            child: error == null
                ? const CircularProgressIndicator(color: Brand.ink)
                : ErrorLine(error: error!, onRetry: onRetry),
          ),
          const Spacer(),
        ],
      );
}

/// The last card of a run. "Series complete" only when the API says so;
/// otherwise where the person stands. Nothing comes after it.
class _SeriesEndCard extends StatelessWidget {
  const _SeriesEndCard({
    required this.series,
    required this.onRetry,
    required this.onBack,
    this.loading = false,
    this.error,
  });

  final MySeries? series;

  /// False while the card is still the neighbour below the last question:
  /// nothing is being read yet, so nothing spins.
  final bool loading;
  final Object? error;
  final VoidCallback onRetry;
  final VoidCallback onBack;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final s = series;
    if (s == null) {
      return loading || error != null
          ? _SeriesLoadingCard(error: error, onRetry: onRetry)
          : const ColoredBox(color: Brand.paper);
    }
    final complete = s.isComplete;
    return _Panel(
      key: Key(complete ? 'series-end-complete' : 'series-end-paused'),
      children: [
        Container(
          width: 64,
          height: 64,
          decoration: BoxDecoration(
            color: complete ? Brand.mint : Brand.white,
            shape: BoxShape.circle,
            border: Border.all(color: complete ? Brand.mint : Brand.border),
          ),
          child: Icon(
            complete ? Icons.check : Icons.pause,
            color: complete ? Brand.night : Brand.slate,
            size: 36,
          ),
        ),
        const SizedBox(height: 24),
        Text(
          complete ? l.seriesComplete : l.seriesPausedTitle,
          style: text.headlineMedium?.copyWith(fontWeight: FontWeight.w600),
        ),
        const SizedBox(height: 12),
        Text(
          complete ? l.seriesCompleteBody : l.seriesPausedBody(s.done, s.total),
          style: text.titleMedium?.copyWith(color: Brand.slate),
        ),
        const SizedBox(height: 20),
        Text(seriesTitle(context, s), style: text.bodyLarge),
        const SizedBox(height: 8),
        SeriesProgressBar(series: s),
        const SizedBox(height: 8),
        Text(
          l.seriesProgress(s.done, s.total),
          style: text.bodySmall?.copyWith(color: Brand.slate),
        ),
        const Spacer(),
        FilledButton(
          key: const Key('series-back'),
          onPressed: onBack,
          child: Text(l.seriesBack),
        ),
      ],
    );
  }
}
