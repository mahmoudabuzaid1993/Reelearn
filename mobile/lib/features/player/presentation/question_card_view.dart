import 'package:flutter/material.dart';

import '../../../app/format.dart';
import '../../../app/l10n/gen/app_localizations.dart';
import '../../../app/theme.dart';
import '../../../core/api/models/models.dart';
import '../domain/stack_model.dart';
import 'reel_card_view.dart';

/// A question card. Pick once.
///
/// Lesson reels: the right answer turns mint and a feedback box explains.
///
/// Decision reels: the card is the decision. After the choice it shows what
/// happens next with a gentle line about the choice, marks the strongest
/// option, then what policy says, then (when the reel has one) a clip of the
/// strongest option done well, played here and closed back to the card.
///
/// Both: how colleagues chose, when the API shares it.
///
/// No red, no cross, no buzz, no score.
class QuestionCardView extends StatefulWidget {
  const QuestionCardView({
    required this.card,
    required this.answer,
    required this.onPick,
    this.isActive = true,
    this.mediaBuilder,
    this.onNext,
    this.onPrevious,
    super.key,
  });

  final QuestionStackCard card;
  final StackAnswer? answer;
  final void Function(String key) onPick;

  /// False while the card is a neighbour in the stack: the clip closes.
  final bool isActive;

  /// Plays the "see it done well" clip; the same builder the reel cards use.
  final ReelMediaBuilder? mediaBuilder;

  /// Move to the next or the previous card. The stack's swipe does this, but
  /// a decision reveal taller than the screen scrolls, and a scrolling list
  /// takes the swipe. So the card offers a button, and pulling past the end
  /// (or the top) of the reveal moves on (or back) like the swipe would.
  final VoidCallback? onNext;
  final VoidCallback? onPrevious;

  /// How far past the edge a pull must go to count as a swipe.
  static const pullToMove = 56.0;

  @override
  State<QuestionCardView> createState() => _QuestionCardViewState();
}

class _QuestionCardViewState extends State<QuestionCardView> {
  bool _showPolicy = false;
  bool _clipOpen = false;

  @override
  void didUpdateWidget(covariant QuestionCardView old) {
    super.didUpdateWidget(old);
    if (!widget.isActive && _clipOpen) _clipOpen = false;
  }

  double _pull = 0;

  bool _onScroll(ScrollNotification n) {
    if (n is ScrollStartNotification) {
      _pull = 0;
    } else if (n is OverscrollNotification && n.dragDetails != null) {
      _pull += n.overscroll;
    } else if (n is ScrollEndNotification) {
      final pull = _pull;
      _pull = 0;
      if (pull > QuestionCardView.pullToMove) {
        widget.onNext?.call();
      } else if (pull < -QuestionCardView.pullToMove) {
        widget.onPrevious?.call();
      }
    }
    return false;
  }

  void _closeClip() {
    if (mounted && _clipOpen) setState(() => _clipOpen = false);
  }

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final card = widget.card;
    final q = card.question;
    final a = widget.answer;
    final answered = a != null;
    final outcome = a?.outcome;
    final reviewNote = card.reviewNote;
    final decision = card.isDecision || (a?.isDecision ?? false);
    final revealed = decision && outcome != null;
    final shares = outcome?.choiceShares;
    final clipUrl = outcome?.outcomeVideoUrl;

    final body = ColoredBox(
      color: Brand.paper,
      child: SafeArea(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(20, 72, 20, 24),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  if (card.isReview)
                    _Chip(
                      key: const Key('review-chip'),
                      label: reviewNote ?? l.reviewLabel,
                    ),
                  // After the choice the room goes to what happens next.
                  if (decision && !revealed)
                    _Chip(
                      key: const Key('decision-chip'),
                      label: l.decisionChip,
                    ),
                ],
              ),
              if (!revealed || card.isReview) const SizedBox(height: 16),
              Text(
                q.prompt,
                style: (revealed ? text.titleLarge : text.headlineSmall)
                    ?.copyWith(fontWeight: FontWeight.w600),
              ),
              SizedBox(height: revealed ? 14 : 24),
              Expanded(
                // The stack owns the vertical gesture, so a lesson card never
                // scrolls. A decision reveal scrolls only when it is taller
                // than the screen; when it fits, the swipe still goes to the
                // stack, and when it does not, a pull past either end is
                // passed on (see [_onScroll]).
                child: NotificationListener<ScrollNotification>(
                  onNotification: _onScroll,
                  child: ScrollConfiguration(
                    behavior: ScrollConfiguration.of(context)
                        .copyWith(overscroll: false),
                    child: SingleChildScrollView(
                      physics: revealed
                          ? const ClampingScrollPhysics()
                          : const NeverScrollableScrollPhysics(),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          for (final o in q.options) ...[
                            _OptionButton(
                              key: Key('option-${o.key}'),
                              option: o,
                              state: _stateFor(o.key, a, decision: decision),
                              dense: revealed,
                              tag: !revealed
                                  ? null
                                  : outcome.correctKey == o.key
                                      ? l.strongestChoiceTag
                                      : a?.chosenKey == o.key
                                          ? l.yourChoiceTag
                                          : null,
                              sharePct: _pctFor(shares, o.key),
                              own: a?.chosenKey == o.key,
                              onTap:
                                  answered ? null : () => widget.onPick(o.key),
                            ),
                            SizedBox(height: revealed ? 8 : 12),
                          ],
                          if (shares != null) ...[
                            Text(
                              l.colleaguesChoseTitle,
                              key: const Key('choice-shares'),
                              style:
                                  text.bodySmall?.copyWith(color: Brand.slate),
                            ),
                            const SizedBox(height: 12),
                          ],
                          if (revealed)
                            _DecisionReveal(
                              outcome: outcome,
                              showPolicy: _showPolicy,
                              onShowPolicy: () =>
                                  setState(() => _showPolicy = true),
                              onPlayClip: clipUrl == null
                                  ? null
                                  : () => setState(() => _clipOpen = true),
                            )
                          else if (answered)
                            _Feedback(answer: a, l: l),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              if (answered && outcome != null)
                if (revealed && widget.onNext != null)
                  Center(
                    child: TextButton.icon(
                      key: const Key('question-next'),
                      onPressed: widget.onNext,
                      icon: const Icon(Icons.keyboard_arrow_up, size: 20),
                      label: Text(l.nextReelButton),
                    ),
                  )
                else
                  Row(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      const Icon(
                        Icons.keyboard_arrow_up,
                        color: Brand.slate,
                        size: 20,
                      ),
                      const SizedBox(width: 4),
                      Text(
                        l.swipeHintNext,
                        style: text.labelLarge?.copyWith(color: Brand.slate),
                      ),
                    ],
                  ),
            ],
          ),
        ),
      ),
    );

    if (!_clipOpen || clipUrl == null || outcome == null) return body;
    return Stack(
      fit: StackFit.expand,
      children: [
        body,
        _OutcomeClip(
          url: clipUrl,
          durationMs: outcome.outcomeDurationMs ?? 0,
          language: q.language,
          mediaBuilder: widget.mediaBuilder,
          onClose: _closeClip,
        ),
      ],
    );
  }

  static int? _pctFor(List<ChoiceShare>? shares, String key) {
    if (shares == null) return null;
    for (final s in shares) {
      if (s.key == key) return s.pct;
    }
    return 0;
  }

  static _OptionState _stateFor(
    String key,
    StackAnswer? a, {
    required bool decision,
  }) {
    if (a == null) return _OptionState.idle;
    final outcome = a.outcome;
    if (outcome == null) {
      return a.chosenKey == key
          ? _OptionState.chosenPending
          : _OptionState.muted;
    }
    if (outcome.correctKey == key) return _OptionState.correct;
    if (decision && a.chosenKey == key) return _OptionState.chosen;
    return _OptionState.muted;
  }
}

class _Chip extends StatelessWidget {
  const _Chip({required this.label, super.key});

  final String label;

  @override
  Widget build(BuildContext context) => Container(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
        decoration: BoxDecoration(
          color: Brand.white,
          border: Border.all(color: Brand.border),
          borderRadius: BorderRadius.circular(999),
        ),
        child: Text(
          label,
          style: Theme.of(context)
              .textTheme
              .labelLarge
              ?.copyWith(color: Brand.slate),
        ),
      );
}

enum _OptionState { idle, chosenPending, correct, chosen, muted }

class _OptionButton extends StatelessWidget {
  const _OptionButton({
    required this.option,
    required this.state,
    required this.onTap,
    this.dense = false,
    this.tag,
    this.sharePct,
    this.own = false,
    super.key,
  });

  final QuestionOption option;
  final _OptionState state;
  final VoidCallback? onTap;

  /// Smaller, to leave room for the decision reveal under the options.
  final bool dense;

  /// "Strongest choice" or "Your choice" on a decision reveal.
  final String? tag;

  /// This option's share of colleagues' answers; null hides the bar.
  final int? sharePct;

  /// The person's own option: its share is written out in full.
  final bool own;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final (bg, border, fg) = switch (state) {
      _OptionState.idle => (Brand.white, Brand.border, Brand.ink),
      _OptionState.chosenPending => (Brand.white, Brand.ink, Brand.ink),
      _OptionState.correct => (Brand.mint, Brand.mint, Brand.night),
      _OptionState.chosen => (Brand.white, Brand.ink, Brand.ink),
      _OptionState.muted => (Brand.white, Brand.border, Brand.slate),
    };
    final pct = sharePct;
    return Semantics(
      button: true,
      selected: state == _OptionState.correct,
      child: Material(
        color: bg,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(Brand.radius),
          side: BorderSide(color: border, width: 1.5),
        ),
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(Brand.radius),
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: dense ? 44 : 60),
            child: Padding(
              padding: EdgeInsets.symmetric(
                horizontal: dense ? 12 : 18,
                vertical: dense ? 8 : 16,
              ),
              child: Row(
                children: [
                  Container(
                    width: dense ? 24 : 28,
                    height: dense ? 24 : 28,
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      border: Border.all(color: fg),
                    ),
                    child: state == _OptionState.correct
                        ? Icon(Icons.check, size: dense ? 16 : 18, color: fg)
                        : Text(
                            option.key,
                            style: text.labelLarge?.copyWith(color: fg),
                          ),
                  ),
                  SizedBox(width: dense ? 10 : 14),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          option.text,
                          style: (dense ? text.bodyMedium : text.titleMedium)
                              ?.copyWith(color: fg),
                        ),
                        if (tag != null)
                          Text(
                            tag!,
                            style: text.labelSmall?.copyWith(color: fg),
                          ),
                        if (pct != null) ...[
                          const SizedBox(height: 6),
                          Row(
                            children: [
                              Expanded(
                                child: ClipRRect(
                                  borderRadius: BorderRadius.circular(2),
                                  child: LinearProgressIndicator(
                                    key: Key('share-bar-${option.key}'),
                                    value: (pct / 100).clamp(0, 1).toDouble(),
                                    minHeight: 4,
                                    color: fg,
                                    backgroundColor:
                                        state == _OptionState.correct
                                            ? Brand.white.withValues(alpha: 0.5)
                                            : Brand.border,
                                  ),
                                ),
                              ),
                              if (!own) ...[
                                const SizedBox(width: 8),
                                Text(
                                  l.sharePct(pct),
                                  style: text.labelSmall?.copyWith(color: fg),
                                ),
                              ],
                            ],
                          ),
                          if (own) ...[
                            const SizedBox(height: 4),
                            Text(
                              l.colleaguesChoseThis(pct),
                              key: const Key('share-own'),
                              style: text.bodySmall?.copyWith(color: fg),
                            ),
                          ],
                        ],
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The line about a choice. Never a verdict on the person.
String gradeLine(AppLocalizations l, DecisionGrade grade) => switch (grade) {
      DecisionGrade.best => l.gradeBest,
      DecisionGrade.acceptable => l.gradeAcceptable,
      DecisionGrade.poor => l.gradePoor,
    };

/// After a decision: what happens next, then what policy says, then the clip.
class _DecisionReveal extends StatelessWidget {
  const _DecisionReveal({
    required this.outcome,
    required this.showPolicy,
    required this.onShowPolicy,
    required this.onPlayClip,
  });

  final AnswerOutcome outcome;
  final bool showPolicy;
  final VoidCallback onShowPolicy;

  /// Null when the reel has no clip of the strongest option.
  final VoidCallback? onPlayClip;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final grade = outcome.shownGrade;
    final best = grade == DecisionGrade.best;
    final accent = best ? Brand.mint : Brand.amber;
    final policy = outcome.explanation;
    // With no policy text there is no second step to wait for.
    final onPolicy = showPolicy && policy != null;
    final lastStep = onPolicy || policy == null;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Container(
          key: const Key('decision-panel'),
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(
            color: Brand.white,
            borderRadius: BorderRadius.circular(Brand.radius),
            border: Border.all(color: onPolicy ? Brand.border : accent),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: onPolicy
                ? [
                    Text(
                      l.whatPolicySays,
                      key: const Key('decision-policy-title'),
                      style: text.labelLarge?.copyWith(color: Brand.slate),
                    ),
                    const SizedBox(height: 6),
                    Text(policy, style: text.bodyLarge),
                    if (outcome.nextDueOn.isNotEmpty) ...[
                      const SizedBox(height: 6),
                      _ReturnDay(outcome: outcome, strong: !best),
                    ],
                  ]
                : [
                    Text(
                      l.whatHappensNext,
                      key: const Key('decision-consequence-title'),
                      style: text.labelLarge?.copyWith(color: Brand.slate),
                    ),
                    if (outcome.consequence != null) ...[
                      const SizedBox(height: 6),
                      Text(outcome.consequence!, style: text.bodyLarge),
                    ],
                    const SizedBox(height: 10),
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Icon(
                          best
                              ? Icons.check_circle_outline
                              : Icons.lightbulb_outline,
                          size: 20,
                          color: accent,
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                            gradeLine(l, grade),
                            key: const Key('decision-grade'),
                            style: text.titleSmall?.copyWith(
                              fontWeight: FontWeight.w600,
                              color: Brand.ink,
                            ),
                          ),
                        ),
                      ],
                    ),
                    // No policy step follows, so the day is said here.
                    if (policy == null && outcome.nextDueOn.isNotEmpty) ...[
                      const SizedBox(height: 6),
                      _ReturnDay(outcome: outcome, strong: !best),
                    ],
                  ],
          ),
        ),
        const SizedBox(height: 12),
        if (!lastStep)
          OutlinedButton(
            key: const Key('decision-show-policy'),
            onPressed: onShowPolicy,
            child: Text(l.whatPolicySays),
          )
        else if (onPlayClip != null)
          OutlinedButton.icon(
            key: const Key('decision-outcome'),
            onPressed: onPlayClip,
            icon: const Icon(Icons.play_circle_outline),
            label: Text(l.seeItDoneWell),
          ),
      ],
    );
  }
}

/// How close to its end a clip counts as finished.
const _clipEndSlackMs = 300;

/// The "see it done well" clip, over the whole card. Returns to the card when
/// it ends or when the person closes it.
class _OutcomeClip extends StatelessWidget {
  const _OutcomeClip({
    required this.url,
    required this.durationMs,
    required this.language,
    required this.onClose,
    this.mediaBuilder,
  });

  final String url;
  final int durationMs;
  final String language;
  final VoidCallback onClose;
  final ReelMediaBuilder? mediaBuilder;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    final media = (mediaBuilder ?? placeholderReelMedia)(
      context,
      ReelMediaRequest(
        // The video widget plays a reel; the clip is one with only a picture.
        reel: ReelPlayable(
          id: 'outcome:$url',
          title: l.seeItDoneWell,
          topicName: '',
          language: language,
          durationMs: durationMs,
          videoUrl: url,
          captionsOnByDefault: false,
        ),
        isActive: true,
        captionsOn: false,
        listenOnly: false,
        onProgress: (positionMs, totalMs) {
          if (totalMs > 0 && positionMs >= totalMs - _clipEndSlackMs) {
            onClose();
          }
        },
      ),
    );
    return ColoredBox(
      key: const Key('outcome-clip'),
      color: Brand.night,
      child: Stack(
        fit: StackFit.expand,
        children: [
          media,
          SafeArea(
            child: Padding(
              padding: const EdgeInsets.fromLTRB(20, 64, 20, 24),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    l.seeItDoneWell,
                    style: text.titleMedium?.copyWith(
                      color: Brand.white,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const Spacer(),
                  Center(
                    child: TextButton.icon(
                      key: const Key('outcome-close'),
                      onPressed: onClose,
                      style: TextButton.styleFrom(foregroundColor: Brand.white),
                      icon: const Icon(Icons.keyboard_arrow_down),
                      label: Text(l.backToYourChoice),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Feedback extends StatelessWidget {
  const _Feedback({required this.answer, required this.l});
  final StackAnswer answer;
  final AppLocalizations l;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final outcome = answer.outcome;

    if (outcome == null) {
      return Container(
        key: const Key('feedback-box'),
        width: double.infinity,
        padding: const EdgeInsets.all(16),
        decoration: BoxDecoration(
          color: Brand.white,
          borderRadius: BorderRadius.circular(Brand.radius),
          border: Border.all(color: Brand.border),
        ),
        child: Text(
          answer.pendingOffline ? l.answerSavedOffline : '',
          style: text.bodyMedium?.copyWith(color: Brand.slate),
        ),
      );
    }

    return Container(
      key: const Key('feedback-box'),
      width: double.infinity,
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Brand.white,
        borderRadius: BorderRadius.circular(Brand.radius),
        border:
            Border.all(color: outcome.isCorrect ? Brand.mint : Brand.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            outcome.isCorrect ? l.remembered : l.notQuite,
            style: text.titleMedium?.copyWith(
              fontWeight: FontWeight.w600,
              color: outcome.isCorrect ? Brand.mint : Brand.ink,
            ),
          ),
          if (outcome.explanation != null) ...[
            const SizedBox(height: 6),
            Text(outcome.explanation!, style: text.bodyMedium),
          ],
          const SizedBox(height: 6),
          _ReturnDay(outcome: outcome, strong: !outcome.isCorrect),
        ],
      ),
    );
  }
}

/// The day the question returns. After a miss it is part of the answer, so it
/// is set in ink at body size; after a hit it stays a quiet footnote.
class _ReturnDay extends StatelessWidget {
  const _ReturnDay({required this.outcome, required this.strong});

  final AnswerOutcome outcome;
  final bool strong;

  @override
  Widget build(BuildContext context) {
    final l = AppLocalizations.of(context);
    final text = Theme.of(context).textTheme;
    return Text(
      returnDayLine(context, l, outcome.nextDueOn),
      key: const Key('return-day'),
      style: strong
          ? text.bodyMedium
              ?.copyWith(color: Brand.ink, fontWeight: FontWeight.w600)
          : text.bodySmall?.copyWith(color: Brand.slate),
    );
  }
}
