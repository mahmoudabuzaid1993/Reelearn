import 'enums.dart';
import 'json.dart';
import 'learn_models.dart';

/// Signals the app sends to `POST /me/events`. Completions go through
/// `/me/watch`, saves through `/me/saved`, shares through `/me/shares`.
enum EngagementKind {
  start('start'),
  skip('skip'),
  rewatch('rewatch'),
  notRelevant('not_relevant'),
  moreLikeThis('more_like_this'),
  useful('useful'),
  notUseful('not_useful'),
  partial('partial');

  const EngagementKind(this.wire);
  final String wire;

  static EngagementKind parse(Object? v) =>
      values.firstWhere((e) => e.wire == v, orElse: () => EngagementKind.start);
}

/// Leaving a reel before this counts as a quick skip.
const skipThresholdMs = 3000;

class EngagementSignal {
  const EngagementSignal({
    required this.reelId,
    required this.kind,
    this.watchedMs,
    this.position,
  });

  factory EngagementSignal.fromJson(Json j) => EngagementSignal(
        reelId: asString(j, 'reel_id'),
        kind: EngagementKind.parse(j['kind']),
        watchedMs: asIntOrNull(j, 'watched_ms'),
        position: asIntOrNull(j, 'position'),
      );

  final String reelId;
  final EngagementKind kind;
  final int? watchedMs;
  final int? position;

  Json toJson() => {
        'reel_id': reelId,
        'kind': kind.wire,
        if (watchedMs != null) 'watched_ms': watchedMs,
        if (position != null) 'position': position,
      };
}

/// Body of `POST /me/events`.
class EngagementBatch {
  const EngagementBatch({
    this.sessionId,
    this.activeMs,
    this.events = const [],
  });

  factory EngagementBatch.fromJson(Json j) => EngagementBatch(
        sessionId: asStringOrNull(j, 'session_id'),
        activeMs: asIntOrNull(j, 'active_ms'),
        events: asJsonList(j, 'events')
            .map(EngagementSignal.fromJson)
            .toList(growable: false),
      );

  final String? sessionId;
  final int? activeMs;
  final List<EngagementSignal> events;

  Json toJson() => {
        if (sessionId != null) 'session_id': sessionId,
        if (activeMs != null) 'active_ms': activeMs,
        'events': [for (final e in events) e.toJson()],
      };
}

enum PracticeStop {
  disabled('disabled'),
  dailyCap('daily_cap'),
  sessionCap('session_cap'),
  outsideWorkHours('outside_work_hours'),
  paused('paused'),
  exhausted('exhausted');

  const PracticeStop(this.wire);
  final String wire;

  static PracticeStop? parse(Object? v) =>
      values.where((e) => e.wire == v).firstOrNull;
}

class PracticeBudget {
  const PracticeBudget({
    required this.open,
    this.stop,
    this.remainingTodayS,
    this.remainingSessionS,
    this.breakEveryS,
  });

  factory PracticeBudget.fromJson(Json j) => PracticeBudget(
        open: asBool(j, 'open'),
        stop: PracticeStop.parse(j['stop']),
        remainingTodayS: asIntOrNull(j, 'remaining_today_s'),
        remainingSessionS: asIntOrNull(j, 'remaining_session_s'),
        breakEveryS: asIntOrNull(j, 'break_every_s'),
      );

  final bool open;
  final PracticeStop? stop;
  final int? remainingTodayS;
  final int? remainingSessionS;
  final int? breakEveryS;
}

/// One ranked item of a practice batch. Reasons: shared, series, mandatory,
/// followed, interest, similar, trending, popular, new, explore, assigned,
/// catalog, review. Kept as text so a reason this build does not know still
/// parses and gets the plain "From topic" line.
class NextItem {
  const NextItem({
    required this.id,
    required this.position,
    required this.kind,
    required this.reason,
    this.reasonDetail,
    this.reel,
    this.question,
    this.reviewNote,
    this.askUseful = false,
  });

  factory NextItem.fromJson(Json j) => NextItem(
        id: asString(j, 'id'),
        position: asInt(j, 'position'),
        kind: PlanItemKind.parse(j['kind']),
        reason: asString(j, 'reason'),
        reasonDetail: asStringOrNull(j, 'reason_detail'),
        reel: asJsonOrNull(j, 'reel') == null
            ? null
            : ReelPlayable.fromJson(asJsonOrNull(j, 'reel')!),
        question: asJsonOrNull(j, 'question') == null
            ? null
            : Question.fromJson(asJsonOrNull(j, 'question')!),
        reviewNote: asStringOrNull(j, 'review_note'),
        askUseful: asBool(j, 'ask_useful'),
      );

  /// Ask "was this useful for your work?" after this reel.
  final bool askUseful;
  final String id;
  final int position;
  final PlanItemKind kind;
  final String reason;
  final String? reasonDetail;
  final ReelPlayable? reel;
  final Question? question;
  final String? reviewNote;

  /// The swipe stack plays plan items; a practice item is one that is not in
  /// today's plan, so its watch and answer carry no plan item id.
  PlanItem toPlanItem() => PlanItem(
        id: id,
        position: position,
        kind: kind,
        reason:
            reason == 'review' ? PlanItemReason.review : PlanItemReason.isNew,
        state: PlanItemState.pending,
        reel: reel,
        question: question,
        reviewNote: reviewNote,
        inPlan: false,
        practiceReason: reason,
        reasonDetail: reasonDetail,
      );
}

class NextBatch {
  const NextBatch({
    required this.sessionId,
    required this.items,
    required this.budget,
    this.autoplayNext = true,
    this.peerSharing = true,
    this.adaptOnDevice = false,
  });

  factory NextBatch.fromJson(Json j) => NextBatch(
        sessionId: asString(j, 'session_id'),
        items: asJsonList(j, 'items')
            .map(NextItem.fromJson)
            .toList(growable: false),
        budget: PracticeBudget.fromJson(asJsonOrNull(j, 'budget') ?? const {}),
        autoplayNext: asBool(j, 'autoplay_next', fallback: true),
        peerSharing: asBool(j, 'peer_sharing', fallback: true),
        adaptOnDevice: asBool(j, 'adapt_on_device'),
      );

  final String sessionId;
  final List<NextItem> items;
  final PracticeBudget budget;
  final bool autoplayNext;
  final bool peerSharing;

  /// Whether loaded reels may be reordered after a quick skip. False when the
  /// person switched personalisation off.
  final bool adaptOnDevice;
}

enum TopicPreference {
  follow('follow'),
  mute('mute');

  const TopicPreference(this.wire);
  final String wire;

  static TopicPreference? parse(Object? v) =>
      values.where((e) => e.wire == v).firstOrNull;
}

class MyTopic {
  const MyTopic({
    required this.topicId,
    required this.name,
    required this.isMandatory,
    required this.assigned,
    required this.interest,
    required this.publishedReels,
    this.preference,
  });

  factory MyTopic.fromJson(Json j) => MyTopic(
        topicId: asString(j, 'topic_id'),
        name: asString(j, 'name'),
        isMandatory: asBool(j, 'is_mandatory'),
        assigned: asBool(j, 'assigned'),
        preference: TopicPreference.parse(j['preference']),
        interest: asInt(j, 'interest'),
        publishedReels: asInt(j, 'published_reels'),
      );

  final String topicId;
  final String name;
  final bool isMandatory;
  final bool assigned;
  final TopicPreference? preference;

  /// 0..100.
  final int interest;
  final int publishedReels;

  MyTopic copyWith({TopicPreference? preference, bool clear = false}) =>
      MyTopic(
        topicId: topicId,
        name: name,
        isMandatory: isMandatory,
        assigned: assigned,
        preference: clear ? null : (preference ?? this.preference),
        interest: interest,
        publishedReels: publishedReels,
      );
}

class TagInterest {
  const TagInterest({required this.tag, required this.interest});

  factory TagInterest.fromJson(Json j) =>
      TagInterest(tag: asString(j, 'tag'), interest: asInt(j, 'interest'));

  final String tag;
  final int interest;
}

class MyInterests {
  const MyInterests({
    required this.personalized,
    required this.topics,
    required this.topTags,
  });

  factory MyInterests.fromJson(Json j) => MyInterests(
        personalized: asBool(j, 'personalized', fallback: true),
        topics: asJsonList(j, 'topics')
            .map(MyTopic.fromJson)
            .toList(growable: false),
        topTags: asJsonList(j, 'top_tags')
            .map(TagInterest.fromJson)
            .toList(growable: false),
      );

  final bool personalized;
  final List<MyTopic> topics;
  final List<TagInterest> topTags;
}

class Colleague {
  const Colleague({
    required this.id,
    required this.fullName,
    this.jobTitle,
    this.location,
  });

  factory Colleague.fromJson(Json j) => Colleague(
        id: asString(j, 'id'),
        fullName: asString(j, 'full_name'),
        jobTitle: asStringOrNull(j, 'job_title'),
        location: asStringOrNull(j, 'location'),
      );

  final String id;
  final String fullName;
  final String? jobTitle;
  final String? location;
}

/// One line of a learning profile: a topic and how strongly the person leans to it.
class ProfileInterest {
  const ProfileInterest({
    required this.name,
    required this.interest,
    this.chosen,
  });

  factory ProfileInterest.fromJson(Json j) => ProfileInterest(
        name: asString(j, 'name'),
        interest: asInt(j, 'interest'),
        chosen: asStringOrNull(j, 'chosen'),
      );

  final String name;
  final int interest;

  /// `follow` or `mute` when the person chose it; null when inferred.
  final String? chosen;
}

class ProfileMastery {
  const ProfileMastery({required this.name, required this.level});

  factory ProfileMastery.fromJson(Json j) => ProfileMastery(
        name: asString(j, 'name'),
        level: asString(j, 'level'),
      );

  final String name;

  /// `starting`, `building`, `solid` or `strong`.
  final String level;
}

/// One two-pole line of a decision style, e.g. by the book ... flexible.
class DecisionAxis {
  const DecisionAxis({
    required this.axis,
    required this.low,
    required this.high,
    required this.position,
    this.lean = 'balanced',
    this.choices = 0,
  });

  factory DecisionAxis.fromJson(Json j) => DecisionAxis(
        axis: asString(j, 'axis'),
        low: asString(j, 'low'),
        high: asString(j, 'high'),
        position: asInt(j, 'position', fallback: 50).clamp(0, 100),
        lean: asString(j, 'lean', fallback: 'balanced'),
        choices: asInt(j, 'choices'),
      );

  /// rules, risk, pace, autonomy, voice or focus.
  final String axis;

  /// Trait names of the two poles, e.g. `by_the_book` and `flexible`.
  final String low;
  final String high;

  /// 0 is fully the low pole, 100 fully the high pole.
  final int position;

  /// `low`, `high` or `balanced`.
  final String lean;
  final int choices;
}

/// How a person tends to choose in decision reels. A description of choices
/// made in training scenarios, never a rating.
class DecisionStyle {
  const DecisionStyle({
    required this.decisions,
    required this.axes,
    this.style,
  });

  factory DecisionStyle.fromJson(Json j) => DecisionStyle(
        decisions: asInt(j, 'decisions'),
        style: asStringOrNull(j, 'style'),
        axes: asJsonList(j, 'axes')
            .map(DecisionAxis.fromJson)
            .where((a) => a.low.isNotEmpty && a.high.isNotEmpty)
            .toList(growable: false),
      );

  /// Decision reels answered (first attempts).
  final int decisions;

  /// The strongest lean as a trait name, once there are enough decisions.
  final String? style;
  final List<DecisionAxis> axes;
}

/// The person's own learning profile: exactly what their company's admins can
/// open when the company has switched profiles on.
class LearnerProfile {
  const LearnerProfile({
    required this.visibleToCompany,
    required this.personalized,
    required this.signals,
    required this.confidence,
    required this.level,
    required this.interests,
    required this.traits,
    required this.mastery,
    this.preferredLength,
    this.preferredStyle,
    this.daypart,
    this.bestHour,
    this.decisionStyle,
    this.decisionStyleVisibleToCompany = false,
  });

  factory LearnerProfile.fromJson(Json j) {
    final evidence = asJsonOrNull(j, 'evidence') ?? const <String, dynamic>{};
    final engagement =
        asJsonOrNull(j, 'engagement') ?? const <String, dynamic>{};
    final rhythm = asJsonOrNull(j, 'rhythm') ?? const <String, dynamic>{};
    final length = asJsonOrNull(j, 'length') ?? const <String, dynamic>{};
    final style = asJsonOrNull(j, 'style') ?? const <String, dynamic>{};
    final hour = rhythm['best_hour'];
    return LearnerProfile(
      visibleToCompany: asBool(j, 'visible_to_company'),
      personalized: asBool(j, 'personalized', fallback: true),
      signals:
          evidence['signals'] is num ? (evidence['signals'] as num).toInt() : 0,
      confidence: asStringOrNull(evidence, 'confidence') ?? 'none',
      level: asStringOrNull(engagement, 'level') ?? 'new',
      interests: asJsonList(j, 'interests')
          .map(ProfileInterest.fromJson)
          .toList(growable: false),
      traits: [
        for (final t in (j['traits'] as List<dynamic>? ?? const []))
          if (t is String) t,
      ],
      mastery: asJsonList(j, 'mastery')
          .map(ProfileMastery.fromJson)
          .toList(growable: false),
      preferredLength: asStringOrNull(length, 'preferred'),
      preferredStyle: asStringOrNull(style, 'preferred'),
      daypart: asStringOrNull(rhythm, 'daypart'),
      bestHour: hour is num ? hour.toInt() : null,
      decisionStyle: asJsonOrNull(j, 'decision_style') == null
          ? null
          : DecisionStyle.fromJson(asJsonOrNull(j, 'decision_style')!),
      decisionStyleVisibleToCompany:
          asBool(j, 'decision_style_visible_to_company'),
    );
  }

  final bool visibleToCompany;
  final bool personalized;
  final int signals;
  final String confidence;
  final String level;
  final List<ProfileInterest> interests;
  final List<String> traits;
  final List<ProfileMastery> mastery;
  final String? preferredLength;
  final String? preferredStyle;
  final String? daypart;
  final int? bestHour;

  /// Null until the person has made enough choices in decision reels, and for
  /// anyone who switched personalisation off.
  final DecisionStyle? decisionStyle;

  /// Whether the company's admins can open the decision style.
  final bool decisionStyleVisibleToCompany;

  /// Whether there is enough activity to describe anything yet.
  bool get hasEvidence => personalized && confidence != 'none';
}
