import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_web_auth_2/flutter_web_auth_2.dart';

/// Where the server sends the browser back to after a company sign-in.
const ssoReturnAddress = 'reelearn://sso';

/// Opens a sign-in page in the system browser and waits for the app's return address.
abstract class WebAuth {
  /// The address the browser came back with, or null if the person closed it.
  Future<Uri?> open(String url, {required String callbackScheme});
}

class PluginWebAuth implements WebAuth {
  @override
  Future<Uri?> open(String url, {required String callbackScheme}) async {
    try {
      final back = await FlutterWebAuth2.authenticate(
        url: url,
        callbackUrlScheme: callbackScheme,
      );
      return Uri.tryParse(back);
    } on PlatformException catch (e) {
      if (e.code == 'CANCELED') return null;
      rethrow;
    }
  }
}

final webAuthProvider = Provider<WebAuth>((_) => PluginWebAuth());
