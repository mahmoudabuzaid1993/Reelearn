import 'dart:async';

import 'package:firebase_core/firebase_core.dart';
import 'package:firebase_messaging/firebase_messaging.dart';
import 'package:flutter/foundation.dart';

/// A notification the person tapped: what it was about.
class PushTap {
  const PushTap(this.kind);

  /// `daily_minute`, `reminder`, `nudge` or `review_request`.
  final String kind;
}

/// The phone's push service, behind an interface so tests and builds without
/// Firebase settings run without it.
abstract class PushService {
  /// False when this build has no Firebase settings: nothing is asked or sent.
  bool get available;

  /// Asks the person to allow notifications (the system asks once) and returns
  /// this install's token, or null when they said no or the token is not ready.
  Future<String?> enable();

  /// Stops notifications to this install.
  Future<void> disable();

  /// A new token from the push service; the old one stops working.
  Stream<String> get tokenRefreshed;

  /// Notifications tapped while the app was running or in the background.
  Stream<PushTap> get taps;

  /// The notification that opened the app, if one did.
  Future<PushTap?> initialTap();
}

/// No Firebase settings in this build, or an unsupported platform.
class NoPushService implements PushService {
  const NoPushService();

  @override
  bool get available => false;
  @override
  Future<String?> enable() async => null;
  @override
  Future<void> disable() async {}
  @override
  Stream<String> get tokenRefreshed => const Stream.empty();
  @override
  Stream<PushTap> get taps => const Stream.empty();
  @override
  Future<PushTap?> initialTap() async => null;
}

/// Firebase settings from `--dart-define`, so the repository holds none.
///
/// The values are in the Firebase console under Project settings → Your apps
/// (they are also in `google-services.json` and `GoogleService-Info.plist`).
class FirebaseSettings {
  const FirebaseSettings({
    required this.projectId,
    required this.senderId,
    required this.apiKey,
    required this.appId,
    this.iosBundleId,
  });

  static const _projectId = String.fromEnvironment('FIREBASE_PROJECT_ID');
  static const _senderId = String.fromEnvironment('FIREBASE_SENDER_ID');
  static const _iosApiKey = String.fromEnvironment('FIREBASE_IOS_API_KEY');
  static const _iosAppId = String.fromEnvironment('FIREBASE_IOS_APP_ID');
  static const _androidApiKey =
      String.fromEnvironment('FIREBASE_ANDROID_API_KEY');
  static const _androidAppId =
      String.fromEnvironment('FIREBASE_ANDROID_APP_ID');
  static const _iosBundleId = String.fromEnvironment(
    'FIREBASE_IOS_BUNDLE_ID',
    defaultValue: 'sa.reelearn.reelearnMobile',
  );

  /// The settings for this platform, or null when the build has none.
  static FirebaseSettings? fromEnvironment(
    TargetPlatform platform, {
    bool isWeb = false,
  }) =>
      resolve(
        platform: platform,
        isWeb: isWeb,
        projectId: _projectId,
        senderId: _senderId,
        iosApiKey: _iosApiKey,
        iosAppId: _iosAppId,
        androidApiKey: _androidApiKey,
        androidAppId: _androidAppId,
        iosBundleId: _iosBundleId,
      );

  @visibleForTesting
  static FirebaseSettings? resolve({
    required TargetPlatform platform,
    required String projectId,
    required String senderId,
    required String iosApiKey,
    required String iosAppId,
    required String androidApiKey,
    required String androidAppId,
    String? iosBundleId,
    bool isWeb = false,
  }) {
    if (isWeb || projectId.isEmpty || senderId.isEmpty) return null;
    final (apiKey, appId) = switch (platform) {
      TargetPlatform.iOS => (iosApiKey, iosAppId),
      TargetPlatform.android => (androidApiKey, androidAppId),
      _ => ('', ''),
    };
    if (apiKey.isEmpty || appId.isEmpty) return null;
    return FirebaseSettings(
      projectId: projectId,
      senderId: senderId,
      apiKey: apiKey,
      appId: appId,
      iosBundleId: platform == TargetPlatform.iOS ? iosBundleId : null,
    );
  }

  final String projectId;
  final String senderId;
  final String apiKey;
  final String appId;
  final String? iosBundleId;

  FirebaseOptions get options => FirebaseOptions(
        apiKey: apiKey,
        appId: appId,
        messagingSenderId: senderId,
        projectId: projectId,
        iosBundleId: iosBundleId,
      );
}

/// Firebase Cloud Messaging. Android gets its token straight from Firebase; an
/// iPhone gets one once Apple has handed the app its own (APNs) token.
///
/// This uses Firebase's registration-token calls, which the package marks as
/// deprecated in favour of registering by installation ID. That newer way is
/// opt-in per app and needs the server to address installations instead of
/// tokens, so the two must change together.
// ignore_for_file: deprecated_member_use
class FirebasePushService implements PushService {
  FirebasePushService._();

  /// Starts Firebase with [settings]. Returns [NoPushService] when there are
  /// none or Firebase will not start, so the app runs the same without push.
  static Future<PushService> start(FirebaseSettings? settings) async {
    if (settings == null) return const NoPushService();
    try {
      await Firebase.initializeApp(options: settings.options);
      return FirebasePushService._();
    } on Object catch (e) {
      debugPrint('Push notifications are off: Firebase did not start ($e)');
      return const NoPushService();
    }
  }

  FirebaseMessaging get _fm => FirebaseMessaging.instance;

  @override
  bool get available => true;

  @override
  Future<String?> enable() async {
    try {
      final asked = await _fm.requestPermission();
      final allowed =
          asked.authorizationStatus == AuthorizationStatus.authorized ||
              asked.authorizationStatus == AuthorizationStatus.provisional;
      if (!allowed) return null;
      if (defaultTargetPlatform == TargetPlatform.iOS) {
        // Without Apple's token Firebase has nothing to map its own token to.
        final apns = await _fm.getAPNSToken();
        if (apns == null) return null;
      }
      return await _fm.getToken();
    } on Object catch (e) {
      debugPrint('Could not register for push notifications: $e');
      return null;
    }
  }

  @override
  Future<void> disable() async {
    try {
      await _fm.deleteToken();
    } on Object catch (e) {
      debugPrint('Could not remove the push token: $e');
    }
  }

  @override
  Stream<String> get tokenRefreshed => _fm.onTokenRefresh;

  static PushTap _tap(RemoteMessage m) =>
      PushTap(m.data['kind']?.toString() ?? '');

  @override
  Stream<PushTap> get taps => FirebaseMessaging.onMessageOpenedApp.map(_tap);

  @override
  Future<PushTap?> initialTap() async {
    try {
      final m = await _fm.getInitialMessage();
      return m == null ? null : _tap(m);
    } on Object {
      return null;
    }
  }
}
