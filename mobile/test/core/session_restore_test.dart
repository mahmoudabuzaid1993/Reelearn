import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/core/api/fake_api.dart';
import 'package:reelearn_mobile/core/api/fixtures.dart';
import 'package:reelearn_mobile/core/api/models/models.dart';
import 'package:reelearn_mobile/core/auth/session.dart';
import 'package:reelearn_mobile/core/auth/token_store.dart';
import 'package:reelearn_mobile/core/offline/key_value_store.dart';
import 'package:reelearn_mobile/core/providers.dart';

/// Loading the profile renews the tokens, as the auth interceptor does on a 401.
class _RenewingApi extends FakeApi {
  _RenewingApi(this.tokens);
  final TokenStore tokens;

  @override
  Future<Me> getMe() async {
    await tokens.write(
      const StoredSession(
        accessToken: 'a2',
        refreshToken: 'r2',
        user: Fixtures.sara,
      ),
    );
    return Fixtures.sara;
  }
}

void main() {
  test('opening the app keeps tokens renewed while it loads', () async {
    final tokens = MemoryTokenStore(
      const StoredSession(
        accessToken: 'a1',
        refreshToken: 'r1',
        user: Fixtures.sara,
      ),
    );
    final container = ProviderContainer(
      overrides: [
        tokenStoreProvider.overrideWithValue(tokens),
        apiProvider.overrideWithValue(_RenewingApi(tokens)),
        keyValueStoreProvider.overrideWithValue(MemoryKeyValueStore()),
      ],
    );
    addTearDown(container.dispose);
    container.read(sessionProvider);
    await pumpEventQueue();
    expect(container.read(sessionProvider), isA<SignedIn>());
    final stored = await tokens.read();
    expect(stored?.accessToken, 'a2');
    expect(stored?.refreshToken, 'r2');
  });
}
