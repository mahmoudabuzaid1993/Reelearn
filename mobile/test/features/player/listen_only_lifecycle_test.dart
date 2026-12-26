import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/features/player/presentation/video_reel_media.dart';

void main() {
  const leaving = [
    AppLifecycleState.inactive,
    AppLifecycleState.hidden,
    AppLifecycleState.paused,
  ];

  test('Listen only: locking the phone or leaving the app never pauses', () {
    for (final state in leaving) {
      expect(
        playbackOnLifecycle(state, listenOnly: true, isActive: true),
        LifecyclePlayback.keep,
        reason: '$state',
      );
    }
  });

  test('without Listen only, leaving the app still pauses', () {
    for (final state in leaving) {
      expect(
        playbackOnLifecycle(state, listenOnly: false, isActive: true),
        LifecyclePlayback.pause,
        reason: '$state',
      );
    }
  });

  test('a reel that is not the one on screen is paused either way', () {
    for (final state in leaving) {
      expect(
        playbackOnLifecycle(state, listenOnly: true, isActive: false),
        LifecyclePlayback.pause,
        reason: '$state',
      );
    }
  });

  test('coming back continues the card on screen, and only that one', () {
    for (final listenOnly in [true, false]) {
      expect(
        playbackOnLifecycle(
          AppLifecycleState.resumed,
          listenOnly: listenOnly,
          isActive: true,
        ),
        LifecyclePlayback.play,
      );
      expect(
        playbackOnLifecycle(
          AppLifecycleState.resumed,
          listenOnly: listenOnly,
          isActive: false,
        ),
        LifecyclePlayback.keep,
      );
    }
  });

  test('the player is created able to play in the background', () {
    // Without this the video plugin pauses on background by itself, before
    // the rule above is asked. Mixing stays off so iOS keeps the plain
    // playback audio session.
    expect(reelPlayerOptions.allowBackgroundPlayback, isTrue);
    expect(reelPlayerOptions.mixWithOthers, isFalse);
  });

  test('iOS declares the audio background mode', () {
    final plist = File('ios/Runner/Info.plist').readAsStringSync();
    final modes = RegExp(
      r'<key>UIBackgroundModes</key>\s*<array>(.*?)</array>',
      dotAll: true,
    ).firstMatch(plist)?.group(1);
    expect(modes, isNotNull);
    expect(modes, contains('<string>audio</string>'));
    // Push notifications share the list.
    expect(modes, contains('<string>remote-notification</string>'));
  });
}
