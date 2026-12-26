import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'app/app.dart';
import 'app/router.dart';
import 'core/auth/session.dart';
import 'core/offline/key_value_store.dart';
import 'core/providers.dart';
import 'core/push/push_controller.dart';
import 'core/push/push_service.dart';
import 'features/player/data/telemetry.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await SystemChrome.setPreferredOrientations([DeviceOrientation.portraitUp]);
  final kv = await PrefsKeyValueStore.open();

  // Push needs Firebase settings in the build; without them the app is the same
  // minus notifications.
  final push = await FirebasePushService.start(
    FirebaseSettings.fromEnvironment(defaultTargetPlatform, isWeb: kIsWeb),
  );

  final container = ProviderContainer(
    overrides: [
      keyValueStoreProvider.overrideWithValue(kv),
      pushServiceProvider.overrideWithValue(push),
    ],
  );
  container.read(pushControllerProvider).start(
    onTap: (tap) {
      // A reminder opens the reels; anything else leaves the person where they are.
      final session = container.read(sessionProvider);
      final reminder =
          const {'daily_minute', 'reminder', 'nudge'}.contains(tap.kind);
      if (reminder && session is SignedIn && !session.needsWelcome) {
        container.read(routerProvider).go(Routes.launch);
      }
    },
  );
  // Start the offline queue early so queued events replay on launch.
  await container.read(telemetryProvider).start();

  runApp(
    UncontrolledProviderScope(
      container: container,
      child: const ReelearnApp(),
    ),
  );
}
