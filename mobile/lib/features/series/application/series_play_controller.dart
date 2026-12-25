import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/api/models/models.dart';
import '../../../core/api/reelearn_api.dart';
import '../../../core/providers.dart';
import '../../player/domain/stack_model.dart';

/// One run through a series in the swipe stack: the reel the API names as
/// next, its question, then the next unfinished reel, and so on.
///
/// Each unfinished reel is offered once per run, in order, so a run always
/// ends: the last card is [SeriesEndStackCard] and nothing follows it. On that
/// card the series is read again, and the API (not the phone) says whether it
/// is complete.
class SeriesPlayState {
  const SeriesPlayState({
    this.series,
    this.cards = const [LoadingStackCard()],
    this.loading = false,
    this.started = false,
    this.error,
    this.end,
    this.endLoading = false,
  });

  /// The series as it was when the run started.
  final MySeries? series;

  /// Content cards, then exactly one trailing card: loading or the end.
  final List<StackCard> cards;
  final bool loading;
  final bool started;
  final Object? error;

  /// The series as the API has it at the end of the run; null until read.
  final MySeries? end;

  /// The person is on the end card and the series is being read again.
  final bool endLoading;

  bool get ended => cards.isNotEmpty && cards.last is SeriesEndStackCard;
  int get units => unitCount(cards);

  SeriesPlayState copyWith({
    MySeries? series,
    List<StackCard>? cards,
    bool? loading,
    bool? started,
    Object? error,
    bool clearError = false,
    MySeries? end,
    bool? endLoading,
  }) =>
      SeriesPlayState(
        series: series ?? this.series,
        cards: cards ?? this.cards,
        loading: loading ?? this.loading,
        started: started ?? this.started,
        error: clearError ? null : (error ?? this.error),
        end: end ?? this.end,
        endLoading: endLoading ?? this.endLoading,
      );
}

class SeriesPlayController extends StateNotifier<SeriesPlayState> {
  SeriesPlayController(this._api, this.seriesId)
      : super(const SeriesPlayState());

  final ReelearnApi _api;
  final String seriesId;

  /// Reels still to offer in this run, in series order.
  final List<String> _queue = [];

  /// Answers on their way to the API; the end card waits for them so the
  /// progress it reads includes the last question.
  final List<Future<Object?>> _pending = [];

  Future<void> start() async {
    if (state.started) return;
    state = state.copyWith(started: true);
    await loadNext();
  }

  /// The reels to offer: every unfinished one from the API's "next" onwards.
  static List<String> queueFor(MySeries s) {
    final next = s.nextReelId;
    if (next == null) return const [];
    final open = [
      for (final r in s.reels)
        if (!r.done) r.reelId,
    ];
    final at = open.indexOf(next);
    // The API's next reel leads even if the list disagrees with it.
    return at < 0 ? [next, ...open] : open.sublist(at);
  }

  /// Appends the next unfinished reel, or the end card when none is left.
  /// Safe to call again after an error: the reel stays first in line.
  Future<void> loadNext() async {
    if (state.loading || state.ended) return;
    state = state.copyWith(loading: true, clearError: true);
    try {
      var series = state.series;
      if (series == null) {
        series = await _api.getSeriesDetail(seriesId);
        if (!mounted) return;
        _queue
          ..clear()
          ..addAll(queueFor(series));
      }
      final content = state.cards
          .where((c) => c is! LoadingStackCard && c is! SeriesEndStackCard)
          .toList();
      if (_queue.isEmpty) {
        state = state.copyWith(
          series: series,
          loading: false,
          cards: List.unmodifiable([...content, const SeriesEndStackCard()]),
        );
        // A series that was already complete opens straight on the end card.
        if (content.isEmpty) unawaited(refreshEnd());
        return;
      }
      final reelId = _queue.first;
      final reel = await _api.getReel(reelId);
      if (!mounted) return;
      _queue.removeAt(0);
      final unit = unitCount(state.cards);
      final added = contentCards(
        [
          PlanItem(
            id: reel.id,
            position: unit,
            kind: PlanItemKind.reel,
            reason: PlanItemReason.isNew,
            state: PlanItemState.pending,
            reel: reel,
            inPlan: false,
            practiceReason: 'series',
            reasonDetail: series.title,
          ),
        ],
        firstUnit: unit,
      );
      state = state.copyWith(
        series: series,
        loading: false,
        cards: List.unmodifiable([
          ...content,
          ...added,
          const LoadingStackCard(),
        ]),
      );
    } on Object catch (e) {
      if (mounted) state = state.copyWith(loading: false, error: e);
    }
  }

  /// The stack moved to [index]: fetch what follows while the person is on
  /// the last loaded reel or its question, and read the result at the end.
  void onIndex(int index) {
    if (index < 0 || index >= state.cards.length) return;
    if (state.cards[index] is SeriesEndStackCard) {
      unawaited(refreshEnd());
    } else if (index >= state.cards.length - 2) {
      unawaited(loadNext());
    }
  }

  /// Keeps an answer in view until the API has it.
  Future<T> track<T>(Future<T> answer) {
    _pending.add(answer.then<Object?>((v) => v, onError: (Object _) => null));
    return answer;
  }

  /// Reads the series again for the end card.
  Future<void> refreshEnd() async {
    if (!mounted) return;
    state = state.copyWith(clearError: true, endLoading: true);
    try {
      await Future.wait(List.of(_pending));
      final now = await _api.getSeriesDetail(seriesId);
      if (mounted) state = state.copyWith(end: now, endLoading: false);
    } on Object catch (e) {
      if (mounted) state = state.copyWith(error: e, endLoading: false);
    }
  }
}

final seriesPlayProvider = StateNotifierProvider.autoDispose
    .family<SeriesPlayController, SeriesPlayState, String>(
  (ref, seriesId) => SeriesPlayController(ref.watch(apiProvider), seriesId),
);
