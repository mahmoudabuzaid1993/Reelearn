import 'package:flutter/material.dart';
import 'package:video_player/video_player.dart';

import '../../../app/theme.dart';
import 'reel_card_view.dart';

/// What the player does with its video when the app changes lifecycle state.
enum LifecyclePlayback { pause, play, keep }

/// The rule for backgrounding. Normally leaving the foreground pauses and
/// coming back continues the active card. In Listen only the person has put
/// the phone away on purpose (pocket, locked screen), so the sound keeps going
/// and nothing pauses it.
LifecyclePlayback playbackOnLifecycle(
  AppLifecycleState state, {
  required bool listenOnly,
  required bool isActive,
}) {
  switch (state) {
    case AppLifecycleState.resumed:
      return isActive ? LifecyclePlayback.play : LifecyclePlayback.keep;
    case AppLifecycleState.inactive:
    case AppLifecycleState.paused:
    case AppLifecycleState.hidden:
      return listenOnly && isActive
          ? LifecyclePlayback.keep
          : LifecyclePlayback.pause;
    case AppLifecycleState.detached:
      return LifecyclePlayback.keep;
  }
}

/// Every reel's player is created able to play in the background, because
/// Listen only is switched on after the player exists and the option cannot be
/// changed later. Whether it actually keeps playing is decided by
/// [playbackOnLifecycle]: without Listen only this widget pauses it itself.
/// `mixWithOthers` stays at its default (false), which keeps the iOS audio
/// session in the plain playback category: the one iOS lets continue with the
/// screen locked, given the `audio` background mode in Info.plist.
final reelPlayerOptions = VideoPlayerOptions(allowBackgroundPlayback: true);

/// Real media for a reel card. Plays while active, pauses when not, reports
/// progress for the 90 % event, and hides the picture in listen-only mode.
Widget videoReelMedia(BuildContext context, ReelMediaRequest req) =>
    _VideoReelMedia(req: req);

class _VideoReelMedia extends StatefulWidget {
  const _VideoReelMedia({required this.req});
  final ReelMediaRequest req;

  @override
  State<_VideoReelMedia> createState() => _VideoReelMediaState();
}

class _VideoReelMediaState extends State<_VideoReelMedia>
    with WidgetsBindingObserver {
  VideoPlayerController? _controller;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _init();
  }

  Future<void> _init() async {
    final url = Uri.tryParse(widget.req.reel.videoUrl);
    if (url == null) {
      setState(() => _failed = true);
      return;
    }
    final c = VideoPlayerController.networkUrl(
      url,
      videoPlayerOptions: reelPlayerOptions,
    );
    _controller = c;
    try {
      await c.initialize();
      c.addListener(_tick);
      if (!mounted) return;
      setState(() {});
      if (widget.req.isActive) await c.play();
    } on Object {
      if (mounted) setState(() => _failed = true);
    }
  }

  void _tick() {
    final c = _controller;
    if (c == null || !c.value.isInitialized) return;
    widget.req.onProgress(
      c.value.position.inMilliseconds,
      c.value.duration.inMilliseconds,
    );
  }

  @override
  void didUpdateWidget(covariant _VideoReelMedia old) {
    super.didUpdateWidget(old);
    final c = _controller;
    if (c == null || !c.value.isInitialized) return;
    if (widget.req.isActive && !old.req.isActive) {
      c.play();
    } else if (!widget.req.isActive && old.req.isActive) {
      c.pause();
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final c = _controller;
    if (c == null || !c.value.isInitialized) return;
    // Backgrounded: pause, unless the person is listening with the phone put
    // away. Resumed: continue the same card where it was.
    final listening = widget.req.listenOnly && widget.req.isActive;
    switch (playbackOnLifecycle(
      state,
      listenOnly: widget.req.listenOnly,
      isActive: widget.req.isActive,
    )) {
      case LifecyclePlayback.pause:
        c.pause();
      case LifecyclePlayback.play:
        c.play();
      case LifecyclePlayback.keep:
        if (listening && state == AppLifecycleState.paused) _keepListening();
    }
  }

  /// iOS can pause a player that has a picture when the app leaves the screen,
  /// even with background audio allowed. If that happened while the person is
  /// listening, start the sound again. A reel that already ended stays ended.
  void _keepListening() {
    Future<void>.delayed(const Duration(milliseconds: 400), () {
      final c = _controller;
      if (!mounted || c == null || !c.value.isInitialized) return;
      if (!widget.req.listenOnly || !widget.req.isActive) return;
      final v = c.value;
      if (v.isPlaying || v.isCompleted || v.position >= v.duration) return;
      c.play();
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _controller?.removeListener(_tick);
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final c = _controller;
    if (_failed || c == null || !c.value.isInitialized) {
      return placeholderReelMedia(context, widget.req);
    }
    if (widget.req.listenOnly) {
      return placeholderReelMedia(context, widget.req);
    }
    return ColoredBox(
      color: Brand.night,
      child: Center(
        child: AspectRatio(
          aspectRatio: c.value.aspectRatio,
          child: VideoPlayer(c),
        ),
      ),
    );
  }
}
