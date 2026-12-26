import 'package:dio/dio.dart';

import 'dio_client.dart';
import 'models/json.dart' show asInt, asJsonList, asString;
import 'models/models.dart';
import 'reelearn_api.dart';

/// [ReelearnApi] over HTTP. Every method is one endpoint of the OpenAPI
/// contract; nothing here knows about widgets or providers.
class HttpApi implements ReelearnApi {
  HttpApi(this._dio, {Dio? uploadDio}) : _upload = uploadDio ?? Dio();

  final Dio _dio;

  /// Pre-signed PUTs go to object storage, not the API: no auth, no base URL.
  final Dio _upload;

  Future<T> _call<T>(Future<T> Function() run) async {
    try {
      return await run();
    } on DioException catch (e) {
      throw mapDioError(e);
    }
  }

  Json _json(Response<dynamic> res) {
    final d = res.data;
    return d is Map<String, dynamic> ? d : const {};
  }

  // ---------------------------------------------------------------- auth

  @override
  Future<TenantPublic> lookupTenant({String? slug, String? inviteToken}) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/tenant/lookup',
          data: {
            if (slug != null) 'slug': slug,
            if (inviteToken != null) 'invite_token': inviteToken,
          },
        );
        return TenantPublic.fromJson(_json(res));
      });

  @override
  Future<OtpChallenge> requestOtp({
    required String tenantSlug,
    String? phone,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/otp/request',
          data: {'tenant_slug': tenantSlug, if (phone != null) 'phone': phone},
        );
        return OtpChallenge.fromJson(_json(res));
      });

  @override
  Future<TokenPair> verifyOtp({
    required String challengeId,
    required String code,
    required DeviceInfo device,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/otp/verify',
          data: {
            'challenge_id': challengeId,
            'code': code,
            'device': device.toJson(),
          },
        );
        return TokenPair.fromJson(_json(res));
      });

  @override
  Future<String> startSso({
    required String tenantSlug,
    required String returnTo,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/sso/start',
          data: {'tenant_slug': tenantSlug, 'return_to': returnTo},
        );
        return asString(_json(res), 'authorize_url');
      });

  @override
  Future<TokenPair> exchangeSso({
    required String ticket,
    required DeviceInfo device,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/sso/exchange',
          data: {'ticket': ticket, 'device': device.toJson()},
        );
        return TokenPair.fromJson(_json(res));
      });

  @override
  Future<TokenPair> refresh(String refreshToken) => _call(() async {
        final res = await _dio.post<dynamic>(
          '/auth/refresh',
          data: {'refresh_token': refreshToken},
        );
        return TokenPair.fromJson(_json(res));
      });

  @override
  Future<void> logout({bool allDevices = false}) => _call(
        () => _dio
            .post<dynamic>('/auth/logout', data: {'all_devices': allDevices}),
      );

  // ---------------------------------------------------------------- me

  @override
  Future<Me> getMe() =>
      _call(() async => Me.fromJson(_json(await _dio.get<dynamic>('/me'))));

  @override
  Future<Me> patchMe(MePatch patch) => _call(() async {
        final res = await _dio.patch<dynamic>('/me', data: patch.toJson());
        return Me.fromJson(_json(res));
      });

  @override
  Future<void> registerPushToken({
    required String deviceId,
    required String platform,
    required String? token,
  }) =>
      _call(
        () => _dio.put<dynamic>(
          '/me/push-token',
          data: {
            'device_id': deviceId,
            'platform': platform,
            'push_token': token,
          },
        ),
      );

  @override
  Future<PrivacyStatement> getPrivacy() => _call(
        () async => PrivacyStatement.fromJson(
          _json(await _dio.get<dynamic>('/me/privacy')),
        ),
      );

  @override
  Future<Export> requestExport() => _call(
        () async =>
            Export.fromJson(_json(await _dio.post<dynamic>('/me/export'))),
      );

  // ---------------------------------------------------------------- learn

  @override
  Future<DailyPlan> getToday() => _call(
        () async =>
            DailyPlan.fromJson(_json(await _dio.get<dynamic>('/me/today'))),
      );

  @override
  Future<void> postWatch(WatchEvent event, {required String idempotencyKey}) =>
      _call(
        () => _dio.post<dynamic>(
          '/me/watch',
          data: event.toJson(),
          options: Options(headers: {'Idempotency-Key': idempotencyKey}),
        ),
      );

  @override
  Future<AnswerOutcome> postAnswer(
    AnswerEvent event, {
    required String idempotencyKey,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/me/answers',
          data: event.toJson(),
          options: Options(headers: {'Idempotency-Key': idempotencyKey}),
        );
        return AnswerOutcome.fromJson(_json(res));
      });

  @override
  Future<Progress> getProgress() => _call(
        () async =>
            Progress.fromJson(_json(await _dio.get<dynamic>('/me/progress'))),
      );

  @override
  Future<Page<ReelCard>> getLibrary({
    String? topicId,
    String? query,
    bool? saved,
    String? cursor,
    int? limit,
  }) =>
      _call(() async {
        final res = await _dio.get<dynamic>(
          '/me/library',
          queryParameters: {
            if (topicId != null) 'topic_id': topicId,
            if (query != null && query.isNotEmpty) 'q': query,
            if (saved != null) 'saved': saved,
            if (cursor != null) 'cursor': cursor,
            if (limit != null) 'limit': limit,
          },
        );
        return Page.fromJson(_json(res), ReelCard.fromJson);
      });

  @override
  Future<void> saveReel(String reelId) =>
      _call(() => _dio.put<dynamic>('/me/saved/$reelId'));

  @override
  Future<void> unsaveReel(String reelId) =>
      _call(() => _dio.delete<dynamic>('/me/saved/$reelId'));

  @override
  Future<void> requestReel(String text) => _call(
        () => _dio.post<dynamic>('/me/reel-requests', data: {'text': text}),
      );

  @override
  Future<ReelPlayable> getReel(String reelId, {String? lang}) =>
      _call(() async {
        final res = await _dio.get<dynamic>(
          '/reels/$reelId',
          queryParameters: {if (lang != null) 'lang': lang},
        );
        return ReelPlayable.fromJson(_json(res));
      });

  // ---------------------------------------------------------------- series

  @override
  Future<List<MySeries>> getSeries() => _call(() async {
        final res = await _dio.get<dynamic>('/me/series');
        return asJsonList(_json(res), 'items')
            .map(MySeries.fromJson)
            .where((s) => s.id.isNotEmpty)
            .toList(growable: false);
      });

  @override
  Future<MySeries> getSeriesDetail(String seriesId) => _call(
        () async => MySeries.fromJson(
          _json(await _dio.get<dynamic>('/me/series/$seriesId')),
        ),
      );

  // ---------------------------------------------------------------- engine

  @override
  Future<NextBatch> getNext({String? sessionId, int? limit}) => _call(() async {
        final res = await _dio.get<dynamic>(
          '/me/next',
          queryParameters: {
            if (sessionId != null) 'session_id': sessionId,
            if (limit != null) 'limit': limit,
          },
        );
        return NextBatch.fromJson(_json(res));
      });

  @override
  Future<void> postEvents(
    EngagementBatch batch, {
    required String idempotencyKey,
  }) =>
      _call(
        () => _dio.post<dynamic>(
          '/me/events',
          data: batch.toJson(),
          options: Options(headers: {'Idempotency-Key': idempotencyKey}),
        ),
      );

  @override
  Future<void> endSession(String sessionId) =>
      _call(() => _dio.post<dynamic>('/me/sessions/$sessionId/end'));

  @override
  Future<MyInterests> getMyTopics() => _call(
        () async =>
            MyInterests.fromJson(_json(await _dio.get<dynamic>('/me/topics'))),
      );

  @override
  Future<LearnerProfile> getMyProfile() => _call(
        () async => LearnerProfile.fromJson(
          _json(await _dio.get<dynamic>('/me/profile')),
        ),
      );

  @override
  Future<MyInterests> setTopicPreference(
    String topicId,
    TopicPreference? preference,
  ) =>
      _call(() async {
        final res = await _dio.put<dynamic>(
          '/me/topics/$topicId',
          data: {'preference': preference?.wire},
        );
        return MyInterests.fromJson(_json(res));
      });

  @override
  Future<MyInterests> setPersonalization({required bool enabled}) =>
      _call(() async {
        final res = await _dio.put<dynamic>(
          '/me/personalization',
          data: {'enabled': enabled},
        );
        return MyInterests.fromJson(_json(res));
      });

  @override
  Future<List<Colleague>> getColleagues({String? query}) => _call(() async {
        final res = await _dio.get<dynamic>(
          '/me/colleagues',
          queryParameters: {if (query != null && query.isNotEmpty) 'q': query},
        );
        final d = res.data;
        return d is List
            ? d
                .whereType<Map<String, dynamic>>()
                .map(Colleague.fromJson)
                .toList(growable: false)
            : const [];
      });

  @override
  Future<int> shareReel(
    String reelId,
    List<String> recipientIds, {
    String? note,
  }) =>
      _call(() async {
        final res = await _dio.post<dynamic>(
          '/me/shares',
          data: {
            'reel_id': reelId,
            'recipient_ids': recipientIds,
            if (note != null && note.trim().isNotEmpty) 'note': note.trim(),
          },
        );
        return asInt(_json(res), 'sent');
      });

  // ---------------------------------------------------------------- manager

  @override
  Future<TeamReadiness> getTeam() => _call(
        () async => TeamReadiness.fromJson(
          _json(await _dio.get<dynamic>('/manager/team')),
        ),
      );

  @override
  Future<NudgeResult> nudge(List<String> userIds) => _call(() async {
        final res = await _dio.post<dynamic>(
          '/manager/nudges',
          data: {'user_ids': userIds},
        );
        return NudgeResult.fromJson(_json(res));
      });

  @override
  Future<List<ReelRequest>> getTeamReelRequests() => _call(() async {
        final res = await _dio.get<dynamic>('/manager/reel-requests');
        final data = res.data;
        if (data is! List) return const [];
        return data
            .whereType<Map<String, dynamic>>()
            .map(ReelRequest.fromJson)
            .toList(growable: false);
      });

  // ---------------------------------------------------------------- sme

  @override
  Future<UploadSlot> createRecording(RecordingRequest request) =>
      _call(() async {
        final res =
            await _dio.post<dynamic>('/sme/recordings', data: request.toJson());
        return UploadSlot.fromJson(_json(res));
      });

  @override
  Future<void> uploadToSlot(UploadSlot slot, List<int> bytes) => _call(
        () => _upload.put<dynamic>(
          slot.uploadUrl,
          data: Stream.fromIterable([bytes]),
          options: Options(
            headers: {
              ...slot.headers,
              Headers.contentLengthHeader: bytes.length,
            },
          ),
        ),
      );

  @override
  Future<DraftReel> submitRecording(String recordingId) => _call(() async {
        final res =
            await _dio.post<dynamic>('/sme/recordings/$recordingId/submit');
        return DraftReel.fromJson(_json(res));
      });
}
