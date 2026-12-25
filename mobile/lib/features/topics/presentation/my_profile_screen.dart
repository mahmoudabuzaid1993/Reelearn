import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../../../app/l10n/gen/app_localizations.dart';
import '../../../app/router.dart';
import '../../../app/theme.dart';
import '../../../app/widgets.dart';
import '../../../core/api/models/models.dart';
import '../../../core/providers.dart';

/// "Your learning profile": what the app has learnt about how the person likes
/// to learn, and whether their company can see it. It is the same profile an
/// admin opens, so nothing is known about someone that they cannot read here.
class MyProfileScreen extends ConsumerStatefulWidget {
  const MyProfileScreen({super.key});

  @override
  ConsumerState<MyProfileScreen> createState() => _MyProfileScreenState();
}

class _MyProfileScreenState extends ConsumerState<MyProfileScreen> {
  LearnerProfile? _data;
  Object? _error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() => _error = null);
    try {
      final d = await ref.read(apiProvider).getMyProfile();
      if (mounted) setState(() => _data = d);
    } on Object catch (e) {
      if (mounted) setState(() => _error = e);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final d = _data;
    return Scaffold(
      appBar: AppBar(title: Text(l.profileTitle)),
      body: d == null
          ? Center(
              child: _error == null
                  ? const CircularProgressIndicator()
                  : ErrorLine(error: _error!, onRetry: _load),
            )
          : ListView(
              padding: const EdgeInsets.all(20),
              children: _sections(context, l, d),
            ),
    );
  }

  List<Widget> _sections(
    BuildContext context,
    AppLocalizations l,
    LearnerProfile d,
  ) {
    final text = Theme.of(context).textTheme;
    final out = <Widget>[
      _Notice(
        key: const Key('profile-visibility'),
        icon: d.visibleToCompany ? Icons.visibility : Icons.lock_outline,
        text: d.visibleToCompany ? l.profileVisible : l.profileHidden,
      ),
      const SizedBox(height: 16),
    ];
    if (!d.personalized) {
      out.add(Text(l.profileOptedOut, key: const Key('profile-opted-out')));
    } else if (!d.hasEvidence) {
      out.add(Text(l.profileTooEarly, key: const Key('profile-too-early')));
    } else {
      out
        ..add(Text(l.profileBasedOn(d.signals), style: text.bodySmall))
        ..add(const SizedBox(height: 20))
        ..add(Text(l.profileInterests, style: text.titleMedium))
        ..add(const SizedBox(height: 8));
      for (final i in d.interests) {
        out.add(
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Expanded(child: Text(i.name, style: text.bodyLarge)),
                    Text(
                      i.chosen == null ? l.profileInferred : l.profileChosen,
                      style: text.bodySmall,
                    ),
                  ],
                ),
                const SizedBox(height: 4),
                ClipRRect(
                  borderRadius: BorderRadius.circular(4),
                  child: LinearProgressIndicator(
                    value: (i.interest / 100).clamp(0, 1).toDouble(),
                    minHeight: 6,
                    color: Brand.ink,
                    backgroundColor: Brand.border,
                  ),
                ),
              ],
            ),
          ),
        );
      }
      final how = <String>[
        if (d.preferredLength != null)
          l.profileLength(_length(l, d.preferredLength!)),
        if (d.daypart != null && d.bestHour != null)
          l.profileWhen(
            _daypart(l, d.daypart!),
            '${d.bestHour!.toString().padLeft(2, '0')}:00',
          ),
        for (final t in d.traits) _trait(l, t),
      ].where((s) => s.isNotEmpty).toList();
      if (how.isNotEmpty) {
        out
          ..add(const SizedBox(height: 12))
          ..add(Text(l.profileHow, style: text.titleMedium))
          ..add(const SizedBox(height: 8));
        for (final line in how) {
          out.add(
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Text(line, style: text.bodyLarge),
            ),
          );
        }
      }
      if (d.mastery.isNotEmpty) {
        out
          ..add(const SizedBox(height: 12))
          ..add(Text(l.profileMastery, style: text.titleMedium))
          ..add(const SizedBox(height: 8));
        for (final m in d.mastery) {
          out.add(
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: Row(
                children: [
                  Expanded(child: Text(m.name, style: text.bodyLarge)),
                  Text(_mastery(l, m.level), style: text.bodyMedium),
                ],
              ),
            ),
          );
        }
      }
    }
    // The decision style has its own evidence (choices in decision reels), so
    // it shows whenever personalisation is on, even before the rest fills in.
    if (d.personalized) {
      out
        ..add(const SizedBox(height: 24))
        ..add(
          DecisionStyleSection(
            style: d.decisionStyle,
            visibleToCompany: d.decisionStyleVisibleToCompany,
          ),
        );
    }
    out
      ..add(const SizedBox(height: 20))
      ..add(
        ListTile(
          key: const Key('profile-manage'),
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.tune, color: Brand.ink),
          title: Text(l.profileManage),
          trailing: const Icon(Icons.chevron_right),
          onTap: () => context.push(Routes.topics),
        ),
      );
    return out;
  }
}

String _length(AppLocalizations l, String key) => switch (key) {
      'under_20s' => l.lengthUnder20,
      '20_35s' => l.length20to35,
      '35_50s' => l.length35to50,
      '50_70s' => l.length50to70,
      _ => l.lengthOver70,
    };

String _daypart(AppLocalizations l, String key) => switch (key) {
      'morning' => l.daypartMorning,
      'midday' => l.daypartMidday,
      'afternoon' => l.daypartAfternoon,
      'evening' => l.daypartEvening,
      _ => l.daypartNight,
    };

String _mastery(AppLocalizations l, String key) => switch (key) {
      'strong' => l.masteryStrong,
      'solid' => l.masterySolid,
      'building' => l.masteryBuilding,
      _ => l.masteryStarting,
    };

String _trait(AppLocalizations l, String key) => switch (key) {
      'explorer' => l.traitExplorer,
      'specialist' => l.traitSpecialist,
      'finisher' => l.traitFinisher,
      'selective' => l.traitSelective,
      'collector' => l.traitCollector,
      'sharer' => l.traitSharer,
      'rewatcher' => l.traitRewatcher,
      _ => '',
    };

/// The name of one pole of a decision axis; unknown names from a newer API
/// are shown as sent, without the underscores.
String decisionTraitLabel(AppLocalizations l, String key) => switch (key) {
      'by_the_book' => l.decideByTheBook,
      'flexible' => l.decideFlexible,
      'cautious' => l.decideCautious,
      'bold' => l.decideBold,
      'thorough' => l.decideThorough,
      'fast' => l.decideFast,
      'consults' => l.decideConsults,
      'independent' => l.decideIndependent,
      'diplomatic' => l.decideDiplomatic,
      'direct' => l.decideDirect,
      'company_first' => l.decideCompanyFirst,
      'customer_first' => l.decideCustomerFirst,
      _ => key.replaceAll('_', ' '),
    };

/// "How you tend to decide": one two-pole line per axis with a marker where
/// the person's choices sit, how many decisions it rests on, and who can see
/// it. It describes choices in training scenarios; it is not a rating.
class DecisionStyleSection extends StatelessWidget {
  const DecisionStyleSection({
    required this.style,
    required this.visibleToCompany,
    super.key,
  });

  /// Null until the person has made enough choices.
  final DecisionStyle? style;
  final bool visibleToCompany;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final s = style;
    final lean = s?.style;
    return Column(
      key: const Key('decision-style'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(l.decisionStyleTitle, style: text.titleMedium),
        const SizedBox(height: 8),
        if (s == null || s.axes.isEmpty)
          Text(
            l.decisionStyleEmpty,
            key: const Key('decision-style-empty'),
            style: text.bodyMedium,
          )
        else ...[
          Text(
            l.decisionStyleBasedOn(s.decisions),
            key: const Key('decision-style-count'),
            style: text.bodySmall,
          ),
          if (lean != null) ...[
            const SizedBox(height: 6),
            Text(
              l.decisionStyleLean(decisionTraitLabel(l, lean)),
              style: text.bodyLarge,
            ),
          ],
          const SizedBox(height: 12),
          for (final a in s.axes)
            _AxisBar(key: Key('decision-axis-${a.axis}'), axis: a),
        ],
        const SizedBox(height: 4),
        Text(
          l.decisionStyleNote,
          key: const Key('decision-style-note'),
          style: text.bodySmall?.copyWith(color: Brand.slate),
        ),
        const SizedBox(height: 10),
        Row(
          key: const Key('decision-style-visibility'),
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(
              visibleToCompany ? Icons.visibility : Icons.lock_outline,
              color: Brand.ink,
              size: 18,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                visibleToCompany
                    ? l.decisionStyleVisible
                    : l.decisionStyleHidden,
                style: text.bodyMedium,
              ),
            ),
          ],
        ),
      ],
    );
  }
}

/// One axis: the two poles by name and a marker between them. The low pole is
/// at the start edge, so the line mirrors in right-to-left languages.
class _AxisBar extends StatelessWidget {
  const _AxisBar({required this.axis, super.key});

  final DecisionAxis axis;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    TextStyle? pole(String side) => text.bodySmall?.copyWith(
          color: axis.lean == side ? Brand.ink : Brand.slate,
          fontWeight: axis.lean == side ? FontWeight.w600 : null,
        );
    return Padding(
      padding: const EdgeInsets.only(bottom: 14),
      child: Column(
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  decisionTraitLabel(l, axis.low),
                  style: pole('low'),
                ),
              ),
              Expanded(
                child: Text(
                  decisionTraitLabel(l, axis.high),
                  textAlign: TextAlign.end,
                  style: pole('high'),
                ),
              ),
            ],
          ),
          const SizedBox(height: 6),
          SizedBox(
            height: 14,
            child: Stack(
              alignment: Alignment.center,
              children: [
                Container(
                  height: 4,
                  decoration: BoxDecoration(
                    color: Brand.border,
                    borderRadius: BorderRadius.circular(2),
                  ),
                ),
                Align(
                  key: Key('decision-marker-${axis.axis}'),
                  alignment: AlignmentDirectional(axis.position / 50 - 1, 0),
                  child: Container(
                    width: 14,
                    height: 14,
                    decoration: const BoxDecoration(
                      color: Brand.ink,
                      shape: BoxShape.circle,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice({required this.icon, required this.text, super.key});

  final IconData icon;
  final String text;

  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.all(14),
        decoration: BoxDecoration(
          color: Brand.white,
          borderRadius: BorderRadius.circular(Brand.radius),
          border: Border.all(color: Brand.border),
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(icon, color: Brand.ink, size: 20),
            const SizedBox(width: 10),
            Expanded(
              child: Text(text, style: Theme.of(context).textTheme.bodyMedium),
            ),
          ],
        ),
      );
}
