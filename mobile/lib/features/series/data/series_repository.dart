import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/api/models/models.dart';
import '../../../core/auth/session.dart';
import '../../../core/providers.dart';

/// Published series the person can follow, with how far they are. Invalidate
/// after a series run so Today and the series screen show the new progress.
final seriesListProvider = FutureProvider<List<MySeries>>((ref) {
  ref.watch(signedInUserIdProvider);
  return ref.watch(apiProvider).getSeries();
});

/// One series with its reels in order. Not kept after the screen closes, so
/// opening a series again shows what an admin changed in the meantime.
final seriesDetailProvider =
    FutureProvider.autoDispose.family<MySeries, String>((ref, seriesId) {
  ref.watch(signedInUserIdProvider);
  return ref.watch(apiProvider).getSeriesDetail(seriesId);
});
