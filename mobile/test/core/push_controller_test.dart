import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/core/auth/session.dart';
import 'package:reelearn_mobile/core/push/push_controller.dart';
import 'package:reelearn_mobile/core/push/push_service.dart';

import '../helpers.dart';

class FakePush implements PushService {
  FakePush({this.token = 'token-1', this.available = true});

  @override
  final bool available;
  String? token;
  int asked = 0;
  int disabled = 0;
  final refreshed = StreamController<String>.broadcast();
  final tapped = StreamController<PushTap>.broadcast();

  @override
  Future<String?> enable() async {
    asked++;
    return token;
  }

  @override
  Future<void> disable() async => disabled++;
  @override
  Stream<String> get tokenRefreshed => refreshed.stream;
  @override
  Stream<PushTap> get taps => tapped.stream;
  @override
  Future<PushTap?> initialTap() async => null;
}

Future<void> settle() => Future<void>.delayed(const Duration(milliseconds: 20));

Future<(ProviderContainer, TestEnv)> signedIn(FakePush push, {Me? me}) async {
  final env = TestEnv(signedInAs: me ?? Fixtures.sara);
  await env.kv.setString(PushController.deviceKey, 'device-1');
  // Past the welcome screens, where the system question would be asked.
  await env.kv.setBool(welcomeSeenKey((me ?? Fixtures.sara).id), value: true);
  final c = ProviderContainer(
    overrides: [...env.overrides, pushServiceProvider.overrideWithValue(push)],
  );
  addTearDown(c.dispose);
  // Reading the session starts restoring it from the stored tokens.
  c.read(sessionProvider);
  await settle();
  return (c, env);
}

void main() {
  test('registers the device once the person is signed in', () async {
    final push = FakePush();
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    expect(push.asked, 1);
    expect(env.api.pushRegistrations, [('device-1', 'token-1')]);
  });

  test('a rotated token is sent again', () async {
    final push = FakePush();
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    push.refreshed.add('token-2');
    await settle();
    expect(env.api.pushRegistrations.last, ('device-1', 'token-2'));
  });

  test('turning reminders off removes the device', () async {
    final push = FakePush();
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    final me = (c.read(sessionProvider) as SignedIn).me;
    await c
        .read(sessionProvider.notifier)
        .updateMe(me.apply(const MePatch(remindersOn: false)));
    await settle();
    expect(env.api.pushRegistrations.last, ('device-1', null));
  });

  test('saying no registers nothing', () async {
    final push = FakePush(token: null);
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    expect(push.asked, 1);
    expect(env.api.pushRegistrations, isEmpty);
  });

  test('signing out removes the device before the session ends', () async {
    final push = FakePush();
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    await c.read(sessionProvider.notifier).signOut();
    expect(env.api.pushRegistrations.last, ('device-1', null));
    expect(push.disabled, 1);
    expect(c.read(sessionProvider), isA<SignedOut>());
  });

  test('the question waits until the welcome screens are done', () async {
    final push = FakePush();
    final env = TestEnv(signedInAs: Fixtures.sara);
    await env.kv.setString(PushController.deviceKey, 'device-1');
    final c = ProviderContainer(
      overrides: [
        ...env.overrides,
        pushServiceProvider.overrideWithValue(push),
      ],
    );
    addTearDown(c.dispose);
    c.read(sessionProvider);
    await settle();
    final session = c.read(sessionProvider);
    expect(session, isA<SignedIn>());
    expect((session as SignedIn).needsWelcome, isTrue);
    c.read(pushControllerProvider).start();
    await settle();
    expect(push.asked, 0);
    await c.read(sessionProvider.notifier).welcomeDone();
    await settle();
    expect(push.asked, 1);
    expect(env.api.pushRegistrations, [('device-1', 'token-1')]);
  });

  test('a build without Firebase settings asks nothing', () async {
    final push = FakePush(available: false);
    final (c, env) = await signedIn(push);
    c.read(pushControllerProvider).start();
    await settle();
    expect(push.asked, 0);
    expect(env.api.pushRegistrations, isEmpty);
    await c.read(sessionProvider.notifier).signOut();
    expect(env.api.pushRegistrations, isEmpty);
  });

  test('only people who chose the app and left reminders on want push', () {
    expect(wantsPush(Fixtures.sara), isTrue);
    expect(
      wantsPush(Fixtures.sara.apply(const MePatch(remindersOn: false))),
      isFalse,
    );
    expect(
      wantsPush(
        Fixtures.sara.apply(const MePatch(deliveryChannel: Channel.whatsapp)),
      ),
      isFalse,
    );
    expect(
      wantsPush(
        Fixtures.sara.apply(const MePatch(deliveryChannel: Channel.both)),
      ),
      isTrue,
    );
  });

  test('Firebase settings need every value for the platform', () {
    FirebaseSettings? resolve(
      TargetPlatform p, {
      String ios = '',
      String sender = '42',
    }) =>
        FirebaseSettings.resolve(
          platform: p,
          projectId: 'reelearn-app',
          senderId: sender,
          iosApiKey: ios,
          iosAppId: ios.isEmpty ? '' : '1:42:ios:abc',
          androidApiKey: 'android-key',
          androidAppId: '1:42:android:abc',
        );
    expect(resolve(TargetPlatform.android)?.appId, '1:42:android:abc');
    expect(resolve(TargetPlatform.iOS), isNull);
    expect(resolve(TargetPlatform.iOS, ios: 'ios-key')?.apiKey, 'ios-key');
    expect(resolve(TargetPlatform.android, sender: ''), isNull);
    expect(resolve(TargetPlatform.macOS), isNull);
  });
}
