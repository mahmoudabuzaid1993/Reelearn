import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../api/models/models.dart';
import '../auth/session.dart';
import '../errors/app_error.dart';
import '../providers.dart';
import 'push_service.dart';

/// Started in `main` and overridden there; tests override with a fake.
final pushServiceProvider = Provider<PushService>((_) => const NoPushService());

/// Whether reminders should reach this person as notifications on the phone:
/// they left reminders on and the app is one of the places they chose.
bool wantsPush(Me me) =>
    me.remindersOn &&
    (me.deliveryChannel == Channel.app || me.deliveryChannel == Channel.both);

/// Keeps the server's record of this device in step with the person's choices:
/// registers the token once they are signed in and want reminders in the app,
/// again when the push service rotates it, and removes it when they turn
/// reminders off or sign out.
class PushController {
  PushController(this._ref);

  final Ref _ref;
  StreamSubscription<String>? _refresh;
  StreamSubscription<PushTap>? _taps;
  String? _registeredFor;
  bool _busy = false;

  static const deviceKey = 'reelearn.device_id';

  PushService get _push => _ref.read(pushServiceProvider);

  /// [onTap] runs when the person opens the app from a notification while it
  /// was in the background. (Opened cold, the app starts on the reels anyway.)
  void start({void Function(PushTap tap)? onTap}) {
    if (!_push.available) return;
    _refresh = _push.tokenRefreshed.listen(_register);
    if (onTap != null) _taps = _push.taps.listen(onTap);
    _ref.read(sessionProvider.notifier).onBeforeSignOut(signingOut);
    // The session, not only the person: finishing the welcome screens changes it too.
    _ref.listen<SessionState>(
      sessionProvider,
      (_, next) => unawaited(_sync(next)),
    );
    unawaited(_sync(_ref.read(sessionProvider)));
  }

  void dispose() {
    unawaited(_refresh?.cancel());
    unawaited(_taps?.cancel());
  }

  Future<void> _sync(SessionState session) async {
    // The welcome screens come first; the system question waits for them.
    if (session is! SignedIn || session.needsWelcome || _busy) return;
    final me = session.me;
    _busy = true;
    try {
      if (wantsPush(me)) {
        if (_registeredFor == me.id) return;
        final token = await _push.enable();
        if (token != null && await _send(token)) _registeredFor = me.id;
      } else if (_registeredFor == me.id) {
        if (await _send(null)) _registeredFor = null;
      }
    } finally {
      _busy = false;
    }
  }

  Future<void> _register(String token) async {
    final me = _ref.read(meProvider);
    if (me == null || !wantsPush(me)) return;
    if (await _send(token)) _registeredFor = me.id;
  }

  /// Before the session ends: this phone gets no more of this person's
  /// reminders, whoever signs in next.
  Future<void> signingOut() async {
    if (!_push.available || _registeredFor == null) return;
    await _send(null);
    await _push.disable();
    _registeredFor = null;
  }

  Future<bool> _send(String? token) async {
    final deviceId =
        await _ref.read(keyValueStoreProvider).getString(deviceKey);
    if (deviceId == null) return false;
    final platform = switch (defaultTargetPlatform) {
      TargetPlatform.iOS => 'ios',
      TargetPlatform.android => 'android',
      _ => 'web',
    };
    try {
      await _ref.read(apiProvider).registerPushToken(
            deviceId: deviceId,
            platform: platform,
            token: token,
          );
      return true;
    } on AppError {
      // Offline or server trouble: tried again the next time the app opens.
      return false;
    }
  }
}

final pushControllerProvider = Provider<PushController>((ref) {
  final c = PushController(ref);
  ref.onDispose(c.dispose);
  return c;
});
