import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/auth/session.dart';
import 'package:reelearn_mobile/features/today/data/today_repository.dart';

import '../../helpers.dart';

void main() {
  test('a failed load from before sign-in is not kept after it', () async {
    final env = TestEnv();
    final container = ProviderContainer(overrides: env.overrides);
    addTearDown(container.dispose);

    // Signed out: the plan cannot load, and that failure is cached.
    await expectLater(container.read(todayProvider.future), throwsA(anything));
    expect(container.read(todayProvider).hasError, isTrue);

    // Signing in replaces it with the person's own plan.
    final pair = env.api.signInAs(Fixtures.sara);
    await container.read(sessionProvider.notifier).signedIn(pair);
    final plan = await container.read(todayProvider.future);
    expect(plan.items, isNotEmpty);
    expect(container.read(signedInUserIdProvider), Fixtures.sara.id);
  });
}
