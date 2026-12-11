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
