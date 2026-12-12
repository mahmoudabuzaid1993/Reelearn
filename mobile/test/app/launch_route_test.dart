import 'package:flutter_test/flutter_test.dart';
import 'package:reelearn_mobile/app/router.dart';

void main() {
  test('the app lands in the reel player, flagged as a launch', () {
    final uri = Uri.parse(Routes.launch);
    expect(uri.path, Routes.play);
    expect(uri.queryParameters['launch'], '1');
  });
}
